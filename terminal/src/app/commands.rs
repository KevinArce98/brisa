use super::*;

impl App {
    pub(super) fn palette_items(&self, id: WindowId) -> Vec<Item> {
        let spanish = self.spanish();
        let pick = |es: &str, en: &str| if spanish { es.to_string() } else { en.to_string() };
        let mut items: Vec<Item> = palette::actions(spanish)
            .into_iter()
            .map(|(action, title)| Item { title: title.to_string(), detail: self.keymap.label_for(&action), command: Command::Action(action) })
            .collect();
        let side = self.config.tabs_on_side();
        items.push(Item {
            title: if side { pick("Mover las pestañas arriba", "Move tabs to the top") } else { pick("Mover las pestañas a un lado", "Move tabs to the side") },
            detail: String::new(),
            command: Command::Action(Action::ToggleTabPosition),
        });
        let current_tab = self.windows.get(&id).and_then(BrisaWindow::active_tab);
        for profile in &self.config.profiles {
            items.push(Item {
                title: format!("{}: {}", pick("Nueva pestaña con perfil", "New tab with profile"), profile.name),
                detail: profile.command.clone().unwrap_or_default(),
                command: Command::NewTabWithProfile(profile.name.clone()),
            });
            items.push(Item {
                title: format!("{}: {}", pick("Perfil de esta pestaña", "Profile for this tab"), profile.name),
                detail: String::new(),
                command: Command::TabProfile(Some(profile.name.clone())),
            });
        }
        if current_tab.is_some_and(|tab| tab.profile.is_some()) {
            items.push(Item {
                title: format!("{}: {}", pick("Perfil de esta pestaña", "Profile for this tab"), pick("ninguno", "none")),
                detail: String::new(),
                command: Command::TabProfile(None),
            });
        }
        for (name, ..) in window::TAB_COLORS {
            items.push(Item {
                title: format!("{}: {}", pick("Color de pestaña", "Tab color"), window::tab_color_name(name, spanish, false)),
                detail: String::new(),
                command: Command::TabColor(Some(name.to_string())),
            });
        }
        items.push(Item {
            title: format!("{}: {}", pick("Color de pestaña", "Tab color"), pick("ninguno", "none")),
            detail: String::new(),
            command: Command::TabColor(None),
        });
        for snippet in &self.config.snippets {
            items.push(Item {
                title: format!("Snippet: {}", snippet.name),
                detail: snippet.command.clone(),
                command: Command::Snippet { command: snippet.command.clone(), run: snippet.run },
            });
        }
        for theme in &self.config.themes {
            items.push(Item { title: format!("{}: {}", pick("Tema", "Theme"), theme.name), detail: String::new(), command: Command::Theme(theme.name.clone()) });
        }
        for toggle in Toggle::ALL.into_iter().filter(|toggle| !(crate::menus::IN_WINDOW && *toggle == Toggle::AlwaysShowTabBar)) {
            let on = self.toggle_value(toggle);
            items.push(Item {
                title: format!("{}: {}", pick("Alternar", "Toggle"), toggle.label(spanish)),
                detail: if on { pick("activado", "on") } else { pick("desactivado", "off") },
                command: Command::Toggle(toggle),
            });
        }
        let mut windows: Vec<(&WindowId, &BrisaWindow)> = self.windows.iter().filter(|(_, window)| !window.quick).collect();
        windows.sort_by_key(|(window_id, _)| **window_id != id);
        for (window_id, window) in windows {
            for index in 0..window.tabs.len() {
                let detail = window
                    .tabs
                    .get(index)
                    .and_then(|tab| window.panes.get(&tab.focused)?.directory.clone())
                    .map(|directory| directory.to_string_lossy().into_owned())
                    .unwrap_or_default();
                items.push(Item {
                    title: format!("{}: {}", pick("Ir a pestaña", "Go to tab"), window.tab_label(index)),
                    detail,
                    command: Command::Tab { window: u64::from(*window_id), index },
                });
            }
        }
        for directory in sources::recent_folders() {
            let name = directory.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            items.push(Item {
                title: format!("{}: {name}", pick("Ir a carpeta", "Go to folder")),
                detail: directory.to_string_lossy().into_owned(),
                command: Command::Folder(directory),
            });
        }
        for host in sources::ssh_hosts() {
            items.push(Item { title: format!("SSH: {host}"), detail: "~/.ssh/config".to_string(), command: Command::Ssh(host) });
        }
        for command in sources::history() {
            items.push(Item { title: command.clone(), detail: pick("historial", "history"), command: Command::History(command) });
        }
        items
    }

    pub(super) fn toggle_value(&self, toggle: Toggle) -> bool {
        match toggle {
            Toggle::FollowSystemAppearance => self.config.follow_system_appearance,
            Toggle::CopyOnSelect => self.config.copy_on_select,
            Toggle::ClipboardRead => self.config.clipboard_read,
            Toggle::ProgramNotifications => self.config.program_notifications,
            Toggle::ClickMovesCursor => self.config.click_moves_cursor,
            Toggle::CompletionMenu => self.config.completion_menu,
            Toggle::AlwaysShowTabBar => self.config.always_show_tab_bar,
            Toggle::QuickTerminalAutohide => self.config.quick_terminal_autohide,
            Toggle::BetaUpdates => self.config.wants_beta(),
        }
    }

    pub(super) fn refresh_themes(&mut self) {
        let ids: Vec<WindowId> = self.windows.keys().copied().collect();
        let names: Vec<String> = self.config.profiles.iter().map(|profile| profile.name.clone()).collect();
        for id in ids {
            let Some(window) = self.windows.get_mut(&id) else { continue };
            window.always_show_tab_bar = self.config.always_show_tab_bar;
            window.tabs_on_side = self.config.tabs_on_side();
            window.sidebar_points = self.config.tab_sidebar_width;
            window.logical_padding = self.config.padding;
            window.spanish = self.config.resolved_language() == "es";
            for tab in &mut window.tabs {
                if tab.profile.as_ref().is_some_and(|name| !names.contains(name)) {
                    tab.profile = None;
                    tab.profile_manual = false;
                    tab.font_size = None;
                }
            }
            window.relayout();
            self.refresh_tab_look(id);
        }
    }

    pub(super) fn run_palette_command(&mut self, event_loop: &ActiveEventLoop, id: WindowId, command: Command) {
        match command {
            Command::Action(action) => self.perform(event_loop, id, action),
            Command::Theme(name) => {
                if let Some(theme) = self.config.themes.iter().find(|theme| theme.name == name).cloned() {
                    self.apply_theme(theme);
                }
            }
            Command::Toggle(toggle) => {
                let value = !self.toggle_value(toggle);
                match toggle {
                    Toggle::FollowSystemAppearance => self.config.follow_system_appearance = value,
                    Toggle::CopyOnSelect => self.config.copy_on_select = value,
                    Toggle::ClipboardRead => self.config.clipboard_read = value,
                    Toggle::ProgramNotifications => self.config.program_notifications = value,
                    Toggle::ClickMovesCursor => self.config.click_moves_cursor = value,
                    Toggle::CompletionMenu => self.config.completion_menu = value,
                    Toggle::AlwaysShowTabBar => self.config.always_show_tab_bar = value,
                    Toggle::QuickTerminalAutohide => self.config.quick_terminal_autohide = value,
                    Toggle::BetaUpdates => self.config.beta_updates = Some(value),
                }
                if let Err(error) = self.store_config(|root| {
                    root.insert(toggle.key().to_string(), value.into());
                }) {
                    eprintln!("brisa: cannot save {}: {error}", toggle.key());
                }
                if toggle == Toggle::ClipboardRead {
                    let options = crate::terminal::settings(&self.config);
                    for window in self.windows.values() {
                        for pane in window.panes.values() {
                            pane.session.term.lock().configure(&options);
                        }
                    }
                }
                self.refresh_themes();
            }
            Command::Snippet { command, run } => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane) {
                    if run {
                        pane.run_command(&command);
                    } else {
                        pane.insert_text(&command);
                    }
                }
            }
            Command::Tab { window, index } => {
                let target = WindowId::from(window);
                if let Some(window) = self.windows.get(&target) {
                    window.window.focus_window();
                }
                self.select_tab(target, index);
            }
            Command::Folder(directory) => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane) {
                    pane.run_command(&format!("cd {}", sources::shell_quote(&directory.to_string_lossy(), pane.session.kind)));
                }
            }
            Command::Ssh(host) => {
                let directory = self.windows.get(&id).and_then(|window| window.focused_pane()?.directory.clone());
                self.new_tab(id, directory, Some(format!("ssh {}", sources::shell_quote(&host, crate::shell::kind(&self.config)))));
            }
            Command::History(command) => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane) {
                    pane.insert_text(&command);
                }
            }
            Command::TabColor(color) => {
                if let Some(index) = self.windows.get(&id).map(|window| window.active) {
                    self.run_popup_command(event_loop, id, PopupCommand::TabColor(index, color));
                }
            }
            Command::NewTabWithProfile(name) => self.new_tab_with_profile(id, Some(name)),
            Command::TabProfile(name) => {
                if let Some(index) = self.windows.get(&id).map(|window| window.active) {
                    let clearing = name.is_none();
                    self.set_tab_profile(id, index, name, true);
                    if clearing {
                        self.auto_profile_tab(id, index);
                    }
                }
            }
        }
        if let Some(window) = self.windows.get(&id) {
            window.window.request_redraw();
        }
    }
}
