use super::*;

impl App {
    pub(super) fn rebuild_menu(&mut self) {
        #[cfg(target_os = "macos")]
        {
            let broadcast = self.key_window().and_then(|id| self.windows.get(&id)?.active_tab().map(|tab| tab.broadcast)).unwrap_or(false);
            self.menubar =
                Some(crate::menubar::MenuBar::build(&self.keymap, self.language(), self.config.secure_keyboard_entry, broadcast));
        }
    }

    pub(super) fn refresh_menu_checks(&self) {
        #[cfg(target_os = "macos")]
        if let Some(menubar) = self.menubar.as_ref() {
            let broadcast = self.key_window().and_then(|id| self.windows.get(&id)?.active_tab().map(|tab| tab.broadcast)).unwrap_or(false);
            menubar.set_broadcast(broadcast);
            menubar.set_secure(self.config.secure_keyboard_entry);
        }
    }

    pub(super) fn key_window(&self) -> Option<WindowId> {
        self.windows
            .iter()
            .find(|(_, window)| window.focused)
            .or_else(|| self.windows.iter().find(|(_, window)| !window.quick))
            .map(|(id, _)| *id)
    }

    #[cfg(target_os = "macos")]
    pub(super) fn menu_command(&mut self, event_loop: &ActiveEventLoop, id: &str) {
        #[cfg(target_os = "macos")]
        {
            let Some(command) = crate::menubar::command(id) else { return };
            let settings_focused = self.settings.as_ref().is_some_and(|settings| settings.window.has_focus());
            let target = self.key_window();
            match command {
                crate::menubar::MenuCommand::TabColor(color) => {
                    if let Some(target) = target.filter(|_| !settings_focused) {
                        let index = self.windows.get(&target).map_or(0, |window| window.active);
                        self.run_popup_command(event_loop, target, PopupCommand::TabColor(index, color));
                    }
                }
                crate::menubar::MenuCommand::Action(name) => {
                    let Some(action) = keymap::action_named(&name) else { return };
                    let app_level = matches!(
                        action,
                        Action::Settings
                            | Action::ReloadConfig
                            | Action::CheckForUpdates
                            | Action::ToggleSecureInput
                            | Action::Quit
                            | Action::NewWindow
                            | Action::NewTab
                            | Action::ToggleQuickTerminal
                            | Action::ImportTheme
                    );
                    if settings_focused {
                        if matches!(action, Action::ClosePane | Action::CloseTab) {
                            self.settings = None;
                            return;
                        }
                        if !app_level {
                            return;
                        }
                    }
                    match target {
                        Some(target) => self.window_action(event_loop, target, action),
                        None => match action {
                            Action::NewWindow | Action::NewTab => self.open_window(event_loop, None, None),
                            Action::Settings => self.open_settings(event_loop),
                            Action::ToggleQuickTerminal => self.toggle_quick_terminal(event_loop),
                            Action::CheckForUpdates => self.start_update_check(true),
                            Action::ReloadConfig => self.reload_config(event_loop, true),
                            Action::Quit => event_loop.exit(),
                            _ => {}
                        },
                    }
                }
            }
        }
        let _ = (event_loop, id);
    }

    #[cfg(target_os = "macos")]
    pub(super) fn window_action(&mut self, event_loop: &ActiveEventLoop, id: WindowId, action: Action) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        if window.dialog.is_some() && action != Action::Quit {
            return;
        }
        window.popup = None;
        if window.renaming.is_some() {
            match action {
                Action::Paste => {
                    let pasted = self.clipboard.as_mut().and_then(|clipboard| clipboard.get_text().ok()).unwrap_or_default();
                    if let Some(rename) = self.windows.get_mut(&id).and_then(|window| window.renaming.as_mut()) {
                        rename.type_text(&pasted);
                    }
                    return;
                }
                Action::SelectAll => {
                    if let Some(rename) = window.renaming.as_mut() {
                        rename.selected = true;
                    }
                    window.window.request_redraw();
                    return;
                }
                _ => self.finish_rename(id, true),
            }
        }
        let Some(window) = self.windows.get_mut(&id) else { return };
        if window.palette.is_some() {
            if action == Action::Paste {
                let pasted = self.clipboard.as_mut().and_then(|clipboard| clipboard.get_text().ok()).unwrap_or_default();
                let line: String = pasted.lines().next().unwrap_or_default().to_string();
                if let Some(palette) = self.windows.get_mut(&id).and_then(|window| window.palette.as_mut()) {
                    palette.handle(palette::Key::Text(line));
                }
                return;
            }
            window.palette = None;
            if action == Action::CommandPalette {
                window.window.request_redraw();
                return;
            }
        }
        if action == Action::Paste {
            let editing = window.focused_pane().and_then(|pane| pane.search.as_ref()).is_some_and(|search| search.editing);
            if editing {
                let pasted = self.clipboard.as_mut().and_then(|clipboard| clipboard.get_text().ok()).unwrap_or_default();
                let line: String = pasted.lines().next().unwrap_or_default().to_string();
                self.type_text(id, line);
                return;
            }
        }
        self.perform(event_loop, id, action);
        self.refresh_menu_checks();
    }
}
