use super::*;

impl App {
    pub(super) fn store_config(&mut self, update: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>)) -> std::io::Result<()> {
        let result = Config::save(update);
        self.config_stamp = Config::modified();
        if let Err(error) = &result {
            self.report_save_failure(error);
        }
        result
    }

    fn report_save_failure(&mut self, error: &std::io::Error) {
        let language = self.language();
        let mut message = Vec::new();
        if error.kind() == std::io::ErrorKind::InvalidData {
            message.push(language.tr("config.json has an error, so the change was not saved. Fix the file and try again.").to_string());
        }
        message.push(error.to_string());
        if let Some(path) = crate::config::config_path() {
            message.push(path.to_string_lossy().into_owned());
        }
        if let Some(id) = self.notice_window() {
            self.notice(id, language.tr("Could not save the settings").to_string(), message);
        }
    }

    fn notice_window(&self) -> Option<WindowId> {
        self.windows
            .iter()
            .find(|(_, window)| window.focused && !window.quick)
            .or_else(|| self.windows.iter().find(|(_, window)| !window.quick))
            .map(|(id, _)| *id)
    }

    pub(super) fn update_secure_input(&mut self) {
        let active = self.windows.values().any(|window| window.focused)
            || self.settings.as_ref().is_some_and(|settings| settings.window.has_focus());
        self.secure_input.set(self.config.secure_keyboard_entry && active);
    }

    pub(super) fn apply_theme(&mut self, theme: crate::config::Theme) {
        if self.config.follow_system_appearance {
            if theme.is_dark() {
                self.config.dark_theme = theme.name.clone();
            } else {
                self.config.light_theme = theme.name.clone();
            }
        }
        self.config.theme = theme.clone();
        let (follow, light, dark) = (self.config.follow_system_appearance, self.config.light_theme.clone(), self.config.dark_theme.clone());
        if let Err(error) = self.store_config(|root| {
            root.insert("theme".to_string(), theme.json());
            if follow {
                root.insert("light_theme".to_string(), light.into());
                root.insert("dark_theme".to_string(), dark.into());
            }
        }) {
            eprintln!("brisa: cannot save the theme: {error}");
        }
        self.refresh_themes();
        if let Some(settings) = self.settings.as_ref() {
            settings.window.request_redraw();
        }
    }

    pub(super) fn import_theme(&mut self, id: WindowId) {
        let title = self.language().tr("Choose iTerm2 (.itermcolors), Ghostty, base16 (.yaml) or Brisa (.json) themes.");
        let mut dialog = rfd::AsyncFileDialog::new().set_title(title);
        if let Some(settings) = self.settings.as_ref().filter(|settings| settings.window.has_focus()) {
            dialog = dialog.set_parent(&*settings.window);
        } else if let Some(window) = self.windows.get(&id) {
            dialog = dialog.set_parent(&*window.window);
        }
        let picked = dialog.pick_files();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let paths =
                pollster::block_on(picked).map(|files| files.iter().map(|file| file.path().to_path_buf()).collect()).unwrap_or_default();
            let _ = proxy.send_event(UserEvent::ThemeFiles(paths));
        });
    }

    pub(super) fn imported_themes(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let mut last = None;
        let mut failures = Vec::new();
        for path in paths {
            match crate::themes::import(&path) {
                Ok(theme) => last = Some(theme),
                Err(error) => failures
                    .push(format!("{}: {error}", path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default())),
            }
        }
        self.config.themes = crate::themes::all_themes();
        if let Some(theme) = last {
            self.apply_theme(theme);
        }
        if !failures.is_empty() {
            let language = self.language();
            let title = language.tr("Could not import the theme").to_string();
            let mut message =
                vec![language.tr("The file does not have a background, a foreground and 16 ANSI colors in a known format.").to_string()];
            message.extend(failures.into_iter().take(4));
            if let Some(id) = self.windows.iter().find(|(_, window)| !window.quick).map(|(id, _)| *id) {
                self.notice(id, title, message);
            }
        }
    }

    pub(super) fn reload_config(&mut self, event_loop: &ActiveEventLoop, manual: bool) {
        self.config_stamp = Config::modified();
        let language = self.language();
        let loaded = match Config::read() {
            Ok(config) => config,
            Err(_) => {
                self.show_config_problems(Vec::new(), manual);
                return;
            }
        };
        let (keymap, problems) = Keymap::from_json(loaded.keys.as_ref());
        let font_changed = loaded.font_family != self.config.font_family
            || loaded.font_size != self.config.font_size
            || loaded.font_ligatures != self.config.font_ligatures
            || loaded.font_features != self.config.font_features;
        let terminal_changed = loaded.scrollback != self.config.scrollback
            || loaded.cursor_shape != self.config.cursor_shape
            || loaded.cursor_blinks != self.config.cursor_blinks
            || loaded.clipboard_read != self.config.clipboard_read
            || loaded.grapheme_clustering != self.config.grapheme_clustering
            || loaded.sticky_command_header != self.config.sticky_command_header;
        let opacity_changed = loaded.background_opacity != self.config.background_opacity;
        self.config = loaded;
        self.keymap = keymap;
        if font_changed {
            self.fonts.set_features(self.config.font_ligatures, &self.config.font_features);
            let ids: Vec<WindowId> = self.windows.keys().copied().collect();
            for id in ids {
                if let Some(window) = self.windows.get_mut(&id) {
                    window.renderer.clear_text();
                }
                self.apply_fonts(id);
            }
        }
        if terminal_changed {
            let options = crate::terminal::settings(&self.config);
            for window in self.windows.values() {
                for pane in window.panes.values() {
                    pane.session.term.lock().configure(&options);
                }
            }
        }
        if opacity_changed {
            for window in self.windows.values_mut() {
                window.renderer.set_opacity(self.config.background_opacity);
            }
        }
        self.refresh_themes();
        self.register_hotkey();
        self.update_secure_input();
        self.rebuild_menu();
        if let Some(settings) = self.settings.as_ref() {
            settings.window.request_redraw();
        }
        self.show_config_problems(problems.iter().map(|problem| problem.message(language)).collect(), manual);
        let _ = event_loop;
    }

    pub(super) fn report_config_problems(&mut self, problems: Vec<String>) {
        self.show_config_problems(problems, true);
    }

    fn show_config_problems(&mut self, mut problems: Vec<String>, even_if_unchanged: bool) {
        let language = self.language();
        problems.splice(0..0, Config::read_problems(language));
        let family = &self.config.font_family;
        if !family.is_empty() && !self.fonts.has_family(family) {
            problems.push(language.tr_with("Font not found: {family}", &[("family", family)]));
        }
        if !even_if_unchanged && problems == self.reported_config_problems {
            return;
        }
        self.reported_config_problems = problems.clone();
        if problems.is_empty() {
            return;
        }
        let Some(id) = self.notice_window() else {
            return;
        };
        let path = crate::config::config_path().map(|path| path.to_string_lossy().into_owned()).unwrap_or_default();
        problems.push(String::new());
        problems.push(language.tr("Defaults are used where applicable.").to_string());
        problems.push(path);
        let title = language.tr("Problem in config.json");
        self.notice(id, title.to_string(), problems);
    }

    pub(super) fn watch_config(&self) {
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let mut last = Config::modified();
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let now = Config::modified();
                if now != last {
                    last = now;
                    if proxy.send_event(UserEvent::ConfigChanged).is_err() {
                        return;
                    }
                }
            }
        });
    }
}
