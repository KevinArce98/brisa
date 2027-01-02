use super::*;

impl App {
    pub(super) fn handle_opens(&mut self, event_loop: &ActiveEventLoop, items: Vec<String>) {
        let requests = session::data_directory().map(|directory| directory.join("requests")).unwrap_or_default();
        for item in items {
            if let Some(activation) = quick::toggle_request(&item) {
                self.activation = activation.filter(|_| self.wayland);
                self.toggle_quick_terminal(event_loop);
                self.activation = None;
                continue;
            }
            let outcome = if item.contains("://") {
                crate::requests::from_url(&item, &requests)
            } else {
                crate::requests::from_path(std::path::Path::new(&item))
            };
            match outcome {
                crate::requests::Outcome::Open(request) if !request.trusted && !crate::requests::allow_external_request() => {}
                crate::requests::Outcome::Open(request) => self.open_request(event_loop, request),
                crate::requests::Outcome::Rejected => crate::secure::beep(),
                crate::requests::Outcome::Ignored => {}
            }
        }
    }

    pub(super) fn open_request(&mut self, event_loop: &ActiveEventLoop, request: crate::requests::OpenRequest) {
        #[cfg(target_os = "macos")]
        crate::macos::activate();
        if request.trusted || request.command.is_none() {
            self.perform_request(event_loop, request);
            return;
        }
        self.confirm_run(event_loop, None, request, "A link opened outside Brisa wants to run:");
    }

    pub(super) fn confirm_run(
        &mut self,
        event_loop: &ActiveEventLoop,
        window: Option<WindowId>,
        request: crate::requests::OpenRequest,
        intro: &'static str,
    ) {
        let Some(command) = request.command.clone() else { return };
        let already_asking = self.windows.values().any(|window| {
            matches!(&window.dialog, Some((_, DialogPurpose::RunRequest(pending, _))) if pending.command.as_ref() == Some(&command))
        });
        if already_asking {
            return;
        }
        if crate::requests::has_hidden_characters(&command) {
            crate::secure::beep();
            return;
        }
        if window.is_none() && self.key_window().is_none() && !self.reopen_closed_session(event_loop) {
            self.open_window(event_loop, None, None);
        }
        let Some(id) = window.filter(|id| self.windows.contains_key(id)).or_else(|| self.key_window()) else { return };
        let language = self.language();
        let tr = |english: &'static str| language.tr(english).to_string();
        if let Some(window) = self.windows.get(&id) {
            window.window.focus_window();
        }
        let Some(lines) = self.dialog_text_lines(id, &command, 2) else {
            self.refuse_hidden_text(id, "Run this command?", "This command is too long to show in full, so Brisa will not run it.");
            return;
        };
        let mut message = vec![tr(intro), String::new()];
        message.extend(lines);
        let dialog = Dialog {
            title: tr("Run this command?"),
            message,
            preview: Vec::new(),
            buttons: vec![tr("Cancel"), tr("Run")],
            default: 0,
            cancel: 0,
        };
        self.show_dialog(id, dialog, DialogPurpose::RunRequest(request, window));
    }

    pub(super) fn refuse_hidden_text(&mut self, id: WindowId, title: &'static str, reason: &'static str) {
        let language = self.language();
        self.notice(id, language.tr(title).to_string(), vec![language.tr(reason).to_string()]);
    }

    pub(super) fn dialog_text_lines(&self, id: WindowId, text: &str, reserved: usize) -> Option<Vec<String>> {
        const MOST_DIALOG_LINES: usize = 24;
        let window = self.windows.get(&id)?;
        let scale = window.scale();
        let cell = window.cell;
        let size = window.window.inner_size();
        let inset = (16.0 * scale).round();
        let gap = (8.0 * scale).round();
        let width = (520.0 * scale).min(size.width as f32 - inset * 2.0);
        if width < cell.width * 24.0 {
            return None;
        }
        let columns = ((width - inset * 2.0) / cell.width).floor() - 1.0;
        let lines = crate::requests::wrap_columns(text, columns.max(8.0));
        let chrome = inset * 4.0 + cell.height * 2.0 + gap * 2.0 + 12.0 * scale;
        let room = ((size.height as f32 - window.titlebar - chrome) / cell.height).floor().max(0.0) as usize;
        (lines.len() + reserved <= room.min(MOST_DIALOG_LINES)).then_some(lines)
    }

    pub(super) fn rewrap_dialog(&mut self, id: WindowId) {
        let (text, reserved) = match self.windows.get(&id).and_then(|window| window.dialog.as_ref()) {
            Some((_, DialogPurpose::OpenLink(url))) => (url.clone(), 0),
            Some((_, DialogPurpose::RunRequest(request, _))) => (request.command.clone().unwrap_or_default(), 2),
            _ => return,
        };
        let Some(lines) = self.dialog_text_lines(id, &text, reserved) else { return };
        let Some(window) = self.windows.get_mut(&id) else { return };
        let Some((dialog, _)) = window.dialog.as_mut() else { return };
        if dialog.message.get(reserved..) == Some(&lines[..]) {
            return;
        }
        dialog.message.truncate(reserved);
        dialog.message.extend(lines);
        window.access_dirty = true;
        window.window.request_redraw();
    }

    pub(super) fn perform_request(&mut self, event_loop: &ActiveEventLoop, request: crate::requests::OpenRequest) {
        if self.windows.values().all(|window| window.quick) {
            self.reopen_closed_session(event_loop);
        }
        let target = self
            .windows
            .iter()
            .find(|(_, window)| window.focused && !window.quick)
            .or_else(|| self.windows.iter().find(|(_, window)| !window.quick))
            .map(|(id, _)| *id);
        let crate::requests::OpenRequest { action, directory, command, .. } = request;
        if let Some(window) = target.and_then(|id| self.windows.get(&id)) {
            window.window.focus_window();
        }
        match (action.as_str(), target) {
            ("split-right", Some(id)) => self.split(id, Axis::Horizontal, directory, command),
            ("split-down", Some(id)) => self.split(id, Axis::Vertical, directory, command),
            ("new-window", _) | (_, None) => self.open_window(event_loop, directory, command),
            (_, Some(id)) => {
                self.new_tab(id, directory, command);
            }
        }
    }

    pub(super) fn update_dock_progress(&mut self) {
        let found = self
            .windows
            .iter()
            .find_map(|(id, window)| window.panes.values().find_map(|pane| pane.progress.map(|(progress, _)| (*id, progress))));
        let progress = found.map(|(_, progress)| progress);
        let owner = found.map(|(id, _)| id);
        if progress == self.dock_shown && owner == self.dock_owner {
            return;
        }
        self.dock_shown = progress;
        self.dock_owner = owner;
        #[cfg(target_os = "macos")]
        crate::macos::dock_progress(progress);
        #[cfg(windows)]
        for (id, window) in &self.windows {
            crate::progress::taskbar(&window.window, if Some(*id) == owner { progress } else { None });
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        crate::progress::launcher(progress);
    }

    pub(super) fn access_snapshot(&self, id: WindowId) -> Option<crate::access::Snapshot> {
        let window = self.windows.get(&id)?;
        let bar = window.tab_bar();
        let tabs = (0..window.tabs.len())
            .map(|index| crate::access::TabEntry {
                title: match window.tab_status(index).and_then(|record| record.describe(self.language())) {
                    Some(status) => format!("{}, {status}", window.tab_label(index)),
                    None => window.tab_label(index),
                },
                selected: index == window.active,
                area: bar.as_ref().and_then(|bar| bar.tabs.get(index)).map(|slot| slot.rect).filter(|rect| rect.x >= 0.0 && rect.y >= 0.0),
            })
            .collect();
        let focused = window.focused_id();
        let panes = window
            .placements()
            .into_iter()
            .filter_map(|(pane_id, area)| {
                let pane = window.panes.get(&pane_id)?;
                let lines = if Some(pane_id) == focused { 2000 } else { 200 };
                let text =
                    session::screen_text(&pane.session.term.lock()).map(|text| crate::access::last_lines(&text, lines)).unwrap_or_default();
                Some(crate::access::PaneEntry { id: pane_id, area, text, focused: Some(pane_id) == focused })
            })
            .collect();
        let dialog = window.dialog.as_ref().map(|(dialog, _)| crate::access::DialogEntry {
            title: dialog.title.clone(),
            message: dialog.message.iter().chain(&dialog.preview).cloned().collect::<Vec<_>>().join("\n"),
            buttons: dialog
                .buttons
                .iter()
                .enumerate()
                .map(|(index, label)| {
                    let area = window.dialog_buttons.iter().find(|(_, button)| *button == index).map(|(area, _)| *area);
                    (label.clone(), area)
                })
                .collect(),
            default: dialog.default,
        });
        Some(crate::access::Snapshot {
            title: window.title(),
            language: self.language(),
            tabs,
            panes,
            announcement: window.announcement.clone(),
            dialog,
        })
    }

    pub(super) fn push_access(&mut self, id: WindowId) {
        let Some(mut access) = self.windows.get_mut(&id).and_then(|window| window.access.take()) else { return };
        access.update_if_active(|| {
            self.access_snapshot(id).map(|snapshot| crate::access::tree(&snapshot)).unwrap_or_else(|| accesskit::TreeUpdate {
                nodes: vec![(crate::access::ROOT, accesskit::Node::new(accesskit::Role::Window))],
                tree: Some(accesskit::TreeInfo::new(crate::access::ROOT)),
                tree_id: accesskit::TreeId::ROOT,
                focus: crate::access::ROOT,
            })
        });
        if let Some(window) = self.windows.get_mut(&id) {
            window.access = Some(access);
            window.access_dirty = false;
        }
    }
}
