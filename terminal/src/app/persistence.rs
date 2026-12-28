use super::*;

use crate::i18n::Language;
use crate::session::{RestoreLimits, SessionMemory};

impl App {
    pub(super) fn keep_session_before_closing(&mut self, window_id: WindowId) {
        let Some(closing) = self.windows.get(&window_id) else { return };
        if closing.quick {
            return;
        }
        let last = self.windows.iter().all(|(id, window)| *id == window_id || window.quick);
        if !last {
            return;
        }
        let closed_by_hand = !closing.tabs.is_empty();
        if closed_by_hand {
            self.save_session(true);
        }
        self.session_memory.last_window_closing(closed_by_hand);
    }

    pub(super) fn session_changed(&mut self) {
        if self.session_due.is_none() {
            self.session_due = Some(Instant::now() + SESSION_DELAY);
        }
    }

    fn session_window(window: &BrisaWindow, with_text: bool, memory: &mut SessionMemory) -> SessionWindow {
        let scale = window.window.scale_factor();
        let size = window.window.inner_size().to_logical::<f64>(scale);
        let position = window.window.outer_position().map(|position| position.to_logical::<f64>(scale)).unwrap_or_default();
        let screen_height = window
            .window
            .primary_monitor()
            .map(|monitor| monitor.size().to_logical::<f64>(monitor.scale_factor()).height)
            .unwrap_or(size.height + position.y);
        let frame = session::Frame { x: position.x, y: screen_height - position.y - size.height, width: size.width, height: size.height };
        let frame = memory.frame_to_save(window.window.id().into(), frame);
        let tabs: Vec<LayoutNode> = window
            .tabs
            .iter()
            .map(|tab| {
                session::save_node(&tab.root, &mut |id| {
                    let pane = window.panes.get(&id);
                    if with_text {
                        let screen = pane.and_then(|pane| crate::saved_screen::capture(&pane.session.term.lock(), &pane.shell.blocks));
                        match screen {
                            Some(screen) => {
                                let file = hex_id();
                                if session::write_scrollback(&file, &screen) {
                                    memory.scrollback.insert(id, file);
                                }
                            }
                            None => {
                                memory.scrollback.remove(&id);
                            }
                        }
                    }
                    let scrollback = pane.and_then(|_| memory.scrollback.get(&id).cloned());
                    LayoutNode::Pane {
                        directory: pane.and_then(|pane| pane.directory.as_ref()).map(|directory| directory.to_string_lossy().into_owned()),
                        font_size: pane.map(|pane| pane.font_size as f64),
                        scrollback,
                    }
                })
            })
            .collect();
        let count = tabs.len();
        SessionWindow {
            frame: session::format_frame(frame),
            tabs,
            selected_tab: window.active.min(count.saturating_sub(1)),
            tab_names: Some(window.tabs.iter().map(|tab| tab.name.clone()).collect()),
            tab_colors: Some(window.tabs.iter().map(|tab| tab.color.clone()).collect()),
            tab_profiles: Some(window.tabs.iter().map(|tab| tab.profile.clone()).collect()),
        }
    }

    pub(super) fn save_session(&mut self, with_text: bool) {
        self.session_due = None;
        if !self.config.restore_session {
            return;
        }
        let with_text = with_text && self.config.restore_scrollback;
        let memory = &mut self.session_memory;
        if !self.config.restore_scrollback {
            memory.scrollback.clear();
        }
        let saved: Vec<&BrisaWindow> = self.windows.values().filter(|window| !window.tabs.is_empty() && !window.quick).collect();
        if !memory.should_store(saved.len()) {
            return;
        }
        let windows = saved.into_iter().map(|window| Self::session_window(window, with_text, memory)).collect();
        let stored = session::Session { windows };
        if let Err(error) = session::store(&stored) {
            eprintln!("brisa: cannot save the session: {error}");
            return;
        }
        let referenced = session::referenced_scrollback(&stored);
        memory.scrollback.retain(|_, file| referenced.contains(file));
        session::remove_unreferenced_scrollback(&referenced);
    }

    pub(super) fn restore_tree(&mut self, window_id: WindowId, tree: Restored, language: Language) -> Option<crate::layout::Node> {
        match tree {
            Restored::Pane { directory, text, scrollback, font_size } => {
                let replay = text.filter(|_| self.config.restore_scrollback).map(|text| text.replay(language));
                let font_override = font_size.filter(|size| *size != self.config.font_size);
                let pane = self.spawn_pane_with(window_id, directory, None, replay, font_override)?;
                if let Some(file) = scrollback.filter(|_| self.config.restore_scrollback) {
                    self.session_memory.scrollback.insert(pane, file);
                }
                Some(crate::layout::Node::Leaf(pane))
            }
            Restored::Split { axis, ratio, first, second } => {
                let first = self.restore_tree(window_id, *first, language);
                let second = self.restore_tree(window_id, *second, language);
                match (first, second) {
                    (Some(first), Some(second)) => {
                        Some(crate::layout::Node::Split { axis, ratio, first: Box::new(first), second: Box::new(second) })
                    }
                    (Some(only), None) | (None, Some(only)) => Some(only),
                    (None, None) => None,
                }
            }
        }
    }

    pub(super) fn reopen_closed_session(&mut self, event_loop: &ActiveEventLoop) -> bool {
        self.config.restore_session && self.session_memory.waits_to_be_reopened() && self.restore_session(event_loop)
    }

    pub(super) fn restore_session(&mut self, event_loop: &ActiveEventLoop) -> bool {
        let Some(saved) = session::load() else { return false };
        let language = self.language();
        let monitors: Vec<(f64, f64, f64, f64)> = event_loop
            .available_monitors()
            .map(|monitor| {
                let scale = monitor.scale_factor();
                let position = monitor.position().to_logical::<f64>(scale);
                let size = monitor.size().to_logical::<f64>(scale);
                (position.x, position.y, size.width, size.height)
            })
            .collect();
        let screen_height = event_loop.primary_monitor().map(|monitor| monitor.size().to_logical::<f64>(monitor.scale_factor()).height);
        let mut restored = false;
        let mut panes_left = session::RESTORED_PANE_LIMIT;
        for saved_window in saved.windows.iter().filter(|window| !window.tabs.is_empty()).take(session::RESTORED_WINDOW_LIMIT) {
            if panes_left == 0 {
                break;
            }
            let geometry = session::parse_frame(&saved_window.frame).map(|frame| {
                let size = LogicalSize::new(frame.width.max(320.0), frame.height.max(200.0));
                let position =
                    screen_height.map(|height| LogicalPosition::new(frame.x, height - frame.y - frame.height)).filter(|position| {
                        monitors.iter().any(|(x, y, width, height)| {
                            position.x + 80.0 > *x
                                && position.x < x + width - 80.0
                                && position.y >= *y - 40.0
                                && position.y < y + height - 80.0
                        })
                    });
                (size, position)
            });
            let font_size =
                saved_window.tabs.iter().find_map(session::first_font_size).map(|size| size as f32).unwrap_or(self.config.font_size);
            let Some(id) = self.create_window(event_loop, geometry, font_size) else { continue };
            let pick = |list: &Option<Vec<Option<String>>>, index: usize| {
                list.as_ref().and_then(|list| list.get(index).cloned().flatten()).filter(|value| !value.is_empty())
            };
            let mut limits = RestoreLimits { panes: session::WINDOW_PANE_LIMIT.min(panes_left), read_text: self.config.restore_scrollback };
            let window_budget = limits.panes;
            for (index, node) in saved_window.tabs.iter().enumerate() {
                if limits.panes == 0 {
                    break;
                }
                let Some(tree) = session::restore_node(node, &mut limits) else { continue };
                if let Some(root) = self.restore_tree(id, tree, language) {
                    let focused = root.panes()[0];
                    if let Some(window) = self.windows.get_mut(&id) {
                        let mut tab = Tab::with_root(root, focused);
                        tab.name = pick(&saved_window.tab_names, index);
                        tab.color = pick(&saved_window.tab_colors, index);
                        tab.profile = pick(&saved_window.tab_profiles, index);
                        window.tabs.push(tab);
                    }
                }
            }
            panes_left -= window_budget - limits.panes;
            match self.windows.get(&id).map(|window| window.tabs.len()) {
                Some(0) | None => {
                    self.windows.remove(&id);
                }
                Some(count) => {
                    self.select_tab(id, saved_window.selected_tab.min(count - 1));
                    restored = true;
                }
            }
        }
        restored
    }
}
