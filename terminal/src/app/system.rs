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
                crate::requests::Outcome::Open(request) => self.open_request(event_loop, request),
                crate::requests::Outcome::Rejected => crate::secure::beep(),
                crate::requests::Outcome::Ignored => {}
            }
        }
    }

    pub(super) fn open_request(&mut self, event_loop: &ActiveEventLoop, request: crate::requests::OpenRequest) {
        #[cfg(target_os = "macos")]
        crate::macos::activate();
        let Some(command) = request.command.clone().filter(|_| !request.trusted) else {
            self.perform_request(event_loop, request);
            return;
        };
        if self.confirming.contains(&command) {
            return;
        }
        if self.key_window().is_none() {
            self.open_window(event_loop, None, None);
        }
        let Some(id) = self.key_window() else { return };
        self.confirming.push(command.clone());
        let spanish = self.spanish();
        let pick = |es: &str, en: &str| if spanish { es.to_string() } else { en.to_string() };
        let dialog = Dialog {
            title: pick("¿Ejecutar este comando?", "Run this command?"),
            message: vec![pick("Un enlace abierto fuera de Brisa quiere ejecutar:", "A link opened outside Brisa wants to run:"), String::new(), command],
            preview: Vec::new(),
            buttons: vec![pick("Cancelar", "Cancel"), pick("Ejecutar", "Run")],
            default: 0,
            cancel: 0,
        };
        if let Some(window) = self.windows.get(&id) {
            window.window.focus_window();
        }
        self.show_dialog(id, dialog, DialogPurpose::RunRequest(request));
    }

    pub(super) fn perform_request(&mut self, event_loop: &ActiveEventLoop, request: crate::requests::OpenRequest) {
        let target = self.windows.iter().find(|(_, window)| window.focused && !window.quick).or_else(|| self.windows.iter().find(|(_, window)| !window.quick)).map(|(id, _)| *id);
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
                title: window.tab_label(index),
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
                let text = session::screen_text(&pane.session.term.lock()).map(|text| crate::access::last_lines(&text, lines)).unwrap_or_default();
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
            spanish: self.spanish(),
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
