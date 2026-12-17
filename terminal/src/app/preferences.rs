use super::*;

impl App {
    pub(super) fn open_settings(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(settings) = self.settings.as_ref() {
            settings.window.set_visible(true);
            settings.window.focus_window();
            return;
        }
        let Some(gpu) = self.gpu.as_ref() else { return };
        settings::forget_installed_shells();
        let title = self.language().tr("Settings");
        let attributes = titlebar::configure(
            Window::default_attributes()
                .with_title(title)
                .with_inner_size(LogicalSize::new(600.0, 620.0))
                .with_resizable(false)
                .with_enabled_buttons(winit::window::WindowButtons::CLOSE | winit::window::WindowButtons::MINIMIZE),
        );
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                eprintln!("brisa: cannot open the settings: {error}");
                return;
            }
        };
        let surface = match gpu.instance.create_surface(window.clone()) {
            Ok(surface) => surface,
            Err(error) => {
                eprintln!("brisa: cannot draw the settings: {error}");
                return;
            }
        };
        window.set_ime_allowed(true);
        let renderer = WindowRenderer::new(gpu, window.clone(), surface, 1.0);
        self.fonts.family = self.fonts.resolved(&self.config.font_family);
        let cell = self.fonts.measure(13.0 * window.scale_factor() as f32);
        let titlebar = titlebar::height(&window);
        self.settings = Some(SettingsWindow {
            window,
            renderer,
            cell,
            styled: None,
            page: 0,
            scroll: 0.0,
            content_height: 0.0,
            editing: None,
            popup: None,
            popup_geometry: None,
            hits: Vec::new(),
            cursor: (0.0, 0.0),
            titlebar,
            modifiers_primary: false,
            modifiers_ctrl: false,
            modifiers_alt: false,
            modifiers_shift: false,
            recording: None,
        });
    }

    pub(super) fn settings_theme(&self) -> crate::config::Theme {
        let dark = self.settings.as_ref().and_then(|settings| settings.window.theme()).is_none_or(|theme| theme == WindowTheme::Dark);
        self.config.theme_for_appearance(dark)
    }

    pub(super) fn settings_pages(&self) -> Vec<form::Page<settings::Key>> {
        let recording = self.settings.as_ref().and_then(|settings| settings.recording.as_deref());
        settings::pages(&self.config, self.language(), &self.fonts.families(), &self.keymap, recording, &self.binding)
    }

    pub(super) fn save_keys(&mut self) {
        self.rebuild_menu();
        let overrides = self.keymap.overrides();
        self.config.keys = Some(serde_json::Value::Object(overrides.clone()));
        if let Err(error) = self.store_config(|root| {
            if overrides.is_empty() {
                root.remove("keys");
            } else {
                root.insert("keys".to_string(), serde_json::Value::Object(overrides));
            }
        }) {
            eprintln!("brisa: cannot save the shortcuts: {error}");
        }
    }

    pub(super) fn redraw_settings(&mut self) {
        let theme = self.settings_theme();
        let pages = self.settings_pages();
        let language = self.language();
        let Some(gpu) = self.gpu.as_ref() else { return };
        let Some(settings) = self.settings.as_mut() else { return };
        if settings.styled.as_ref() != Some(&theme.background) {
            titlebar::style(&settings.window, &theme, false);
            settings.styled = Some(theme.background);
        }
        let size = settings.window.inner_size();
        let scale = settings.window.scale_factor() as f32;
        let cell = settings.cell;
        let style =
            form::Style { theme: &theme, cell, scale, top: settings.titlebar, width: size.width as f32, height: size.height as f32 };
        let mut chrome = Layer::default();
        let mut body = Layer::default();
        let editing = settings.editing.as_ref().map(|(key, text)| (key, text.as_str()));
        let page = settings.page.min(pages.len().saturating_sub(1));
        let drawn = form::draw(&style, &pages, page, settings.scroll, editing, settings.cursor, &mut chrome, &mut body);
        settings.hits = drawn.hits;
        settings.content_height = drawn.content_height;
        if settings.titlebar > 0.0 {
            let title = language.tr("Settings");
            let width = crate::frame::text_width(title, cell);
            chrome.rects.insert(
                0,
                frame::Rect {
                    x: 0.0,
                    y: 0.0,
                    width: size.width as f32,
                    height: settings.titlebar,
                    color: theme.background,
                    alpha: 1.0,
                    radius: 0.0,
                },
            );
            chrome.labels.push(crate::render::Label {
                x: ((size.width as f32 - width) / 2.0).round(),
                y: ((settings.titlebar - cell.height) / 2.0).round(),
                width: width + cell.width,
                text: title.to_string(),
                color: theme.foreground.mix(theme.background, 0.45),
                bold: false,
            });
        }
        let mut overlay = Layer::default();
        let bounds = crate::layout::Rect::new(0.0, 0.0, size.width as f32, size.height as f32);
        settings.popup_geometry =
            settings.popup.as_ref().map(|popup| window::popup_overlay(&theme, cell, scale, bounds, popup, settings.cursor, &mut overlay));
        let scene = Scene { background: theme.background, panes: Vec::new(), chrome, body, overlay };
        self.fonts.family = self.fonts.resolved(&self.config.font_family);
        settings.renderer.render(gpu, &mut self.fonts, &scene, cell);
    }

    pub(super) fn apply_setting(&mut self, event_loop: &ActiveEventLoop, key: settings::Key, change: form::Change) {
        let families = self.fonts.families();
        let (effect, updates) = settings::apply(&mut self.config, &key, change, &families);
        if !updates.is_empty()
            && let Err(error) = self.store_config(|root| {
                for (key, value) in updates {
                    root.insert(key, value);
                }
            })
        {
            eprintln!("brisa: cannot save the settings: {error}");
        }
        match effect {
            settings::Effect::Rejected | settings::Effect::Saved => {}
            settings::Effect::Theme => {
                for window in self.windows.values_mut() {
                    window.renderer.set_opacity(self.config.background_opacity);
                }
                if let Some(settings) = self.settings.as_ref() {
                    let title = self.language().tr("Settings");
                    settings.window.set_title(title);
                }
                self.refresh_themes();
                self.rebuild_menu();
            }
            settings::Effect::Font => {
                self.fonts.set_features(self.config.font_ligatures, &self.config.font_features);
                let ids: Vec<WindowId> = self.windows.keys().copied().collect();
                for id in ids {
                    if let Some(window) = self.windows.get_mut(&id) {
                        window.renderer.clear_text();
                    }
                    self.apply_fonts(id);
                    self.refresh_tab_look(id);
                }
                if let Some(settings) = self.settings.as_mut() {
                    settings.renderer.clear_text();
                    self.fonts.family = self.fonts.resolved(&self.config.font_family);
                    settings.cell = self.fonts.measure(13.0 * settings.window.scale_factor() as f32);
                }
            }
            settings::Effect::Terminal => {
                let options = crate::terminal::settings(&self.config);
                for window in self.windows.values() {
                    for pane in window.panes.values() {
                        pane.session.term.lock().configure(&options);
                    }
                    window.window.request_redraw();
                }
            }
            settings::Effect::Hotkey => {
                self.register_hotkey();
                if let Some(id) = self.quick {
                    let visible = self.windows.get(&id).is_some_and(|window| window.window.is_visible().unwrap_or(false));
                    if visible && self.motion.is_none() {
                        let (shown, _) = self.quick_frames(event_loop);
                        if let Some(window) = self.windows.get(&id) {
                            let _ = window.window.request_inner_size(LogicalSize::new(shown.width, shown.height));
                            Self::place(&window.window, shown);
                        }
                    }
                }
            }
            settings::Effect::Secure => {
                self.update_secure_input();
                self.refresh_menu_checks();
            }
            settings::Effect::ImportTheme => {
                if let Some(id) = self.windows.keys().next().copied() {
                    self.import_theme(id);
                }
            }
            settings::Effect::OpenConfig => {
                if crate::config::config_path().is_some_and(|path| !path.exists()) {
                    let _ = self.store_config(|_| {});
                }
                if let Some(path) = crate::config::config_path() {
                    opener::open_url(&path.to_string_lossy());
                }
            }
        }
        if let Some(settings) = self.settings.as_ref() {
            settings.window.request_redraw();
        }
    }

    pub(super) fn settings_click(&mut self, event_loop: &ActiveEventLoop) {
        let pages = self.settings_pages();
        let Some(settings) = self.settings.as_mut() else { return };
        let (x, y) = settings.cursor;
        settings.window.request_redraw();
        if settings.popup.is_some() {
            let hit = settings
                .popup_geometry
                .as_ref()
                .map(|geometry| (window::popup_contains(geometry, x, y), window::popup_hit(geometry, x, y)));
            match hit {
                Some((_, Some((depth, index, swatch)))) => {
                    let outcome = settings.popup.as_mut().map(|popup| popup.press(depth, index, swatch));
                    if let Some(PopupOutcome::Run((key, option))) = outcome {
                        settings.popup = None;
                        self.apply_setting(event_loop, key, form::Change::Index(option));
                    }
                }
                Some((true, None)) => {}
                _ => settings.popup = None,
            }
            return;
        }
        let hit = form::hit(&settings.hits, x, y);
        if let Some((key, text)) = settings.editing.take() {
            if !matches!(&hit, Some(form::Hit::Text(clicked)) if *clicked == key) {
                self.apply_setting(event_loop, key, form::Change::Text(text));
            } else {
                settings.editing = Some((key, text));
                return;
            }
        }
        let Some(settings) = self.settings.as_mut() else { return };
        match hit {
            Some(form::Hit::Page(page)) => {
                settings.page = page;
                settings.scroll = 0.0;
            }
            Some(form::Hit::Toggle(key, value)) => self.apply_setting(event_loop, key, form::Change::Flag(value)),
            Some(form::Hit::Step(key, value)) => self.apply_setting(event_loop, key, form::Change::Number(value)),
            Some(form::Hit::Button(settings::Key::Shortcut(name))) => {
                settings.recording = if settings.recording.as_deref() == Some(name.as_str()) { None } else { Some(name) };
            }
            Some(form::Hit::Button(settings::Key::ResetShortcuts)) => {
                settings.recording = None;
                self.keymap = Keymap::new(&[]).0;
                self.save_keys();
            }
            Some(form::Hit::Button(settings::Key::QuickCommand)) => {
                if let quick::Binding::Command(command) = &self.binding {
                    let command = command.clone();
                    self.copy_text(Some(command));
                }
            }
            Some(form::Hit::Button(key)) => self.apply_setting(event_loop, key, form::Change::Press),
            Some(form::Hit::Text(key)) => {
                let value = settings::text_value(&pages, &key);
                settings.editing = Some((key, value));
            }
            Some(form::Hit::Choice(key, area)) => {
                let selected = pages.iter().flat_map(|page| page.lines.iter()).find_map(|line| match line {
                    form::Line::Row { key: row_key, field: form::Field::Choice { selected, .. }, .. } if *row_key == key => Some(*selected),
                    _ => None,
                });
                let entries = settings::choice_options(&pages, &key)
                    .into_iter()
                    .enumerate()
                    .map(|(index, option)| {
                        let mark = if Some(index) == selected { "✓" } else { "" };
                        Entry::item(option, mark, (key.clone(), index))
                    })
                    .collect();
                let mut popup = Popup::new(entries, area.x, area.bottom() + 2.0);
                popup.hovered = selected;
                settings.popup = Some(popup);
            }
            None => {}
        }
    }

    pub(super) fn settings_key(&mut self, event_loop: &ActiveEventLoop, event: KeyEvent) {
        if event.state != ElementState::Pressed {
            return;
        }
        let Some(settings) = self.settings.as_mut() else { return };
        settings.window.request_redraw();
        if let Some(name) = settings.recording.clone() {
            if matches!(event.logical_key, Key::Named(NamedKey::Escape)) {
                settings.recording = None;
                return;
            }
            let chord = Chord {
                primary: settings.modifiers_primary,
                ctrl: settings.modifiers_ctrl,
                alt: settings.modifiers_alt,
                shift: settings.modifiers_shift,
            };
            if !(chord.primary || chord.ctrl || chord.alt) {
                return;
            }
            let Some(combination) = input::key_name(&event).and_then(|key| keymap::chord_of(&key, chord)) else { return };
            settings.recording = None;
            if self.keymap.assign(&combination, &name) {
                self.save_keys();
            }
            return;
        }
        if let Some(popup) = settings.popup.as_mut() {
            let key = match &event.logical_key {
                Key::Named(NamedKey::ArrowUp) => Some(PopupKey::Up),
                Key::Named(NamedKey::ArrowDown) => Some(PopupKey::Down),
                Key::Named(NamedKey::Enter | NamedKey::Space) => Some(PopupKey::Enter),
                Key::Named(NamedKey::Escape) => Some(PopupKey::Escape),
                _ => None,
            };
            match key.map(|key| popup.handle(key)) {
                Some(PopupOutcome::Close) => settings.popup = None,
                Some(PopupOutcome::Run((key, option))) => {
                    settings.popup = None;
                    self.apply_setting(event_loop, key, form::Change::Index(option));
                }
                _ => {}
            }
            return;
        }
        if let Some((_, text)) = settings.editing.as_mut() {
            match &event.logical_key {
                Key::Named(NamedKey::Enter) => {
                    if let Some((key, text)) = settings.editing.take() {
                        self.apply_setting(event_loop, key, form::Change::Text(text));
                    }
                }
                Key::Named(NamedKey::Escape) => settings.editing = None,
                Key::Named(NamedKey::Backspace) => {
                    text.pop();
                }
                Key::Named(NamedKey::Space) => text.push(' '),
                Key::Named(_) => {}
                _ => {
                    if let Some(typed) = input::text_of(&event) {
                        text.push_str(&typed);
                    }
                }
            }
            return;
        }
        let primary = if cfg!(target_os = "macos") { settings.modifiers_primary } else { settings.modifiers_ctrl };
        let close = matches!(&event.logical_key, Key::Named(NamedKey::Escape))
            || (primary && input::key_name(&event) == Some(input::KeyName::Char("w".to_string())));
        if close {
            self.settings = None;
        }
    }

    pub(super) fn settings_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.settings = None,
            WindowEvent::RedrawRequested => self.redraw_settings(),
            WindowEvent::Resized(size) => {
                let Some(gpu) = self.gpu.as_ref() else { return };
                if let Some(settings) = self.settings.as_mut() {
                    settings.renderer.resize(gpu, size.width, size.height);
                    settings.titlebar = titlebar::height(&settings.window);
                    settings.window.request_redraw();
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.fonts.family = self.fonts.resolved(&self.config.font_family);
                let cell = self.fonts.measure(13.0 * scale_factor as f32);
                if let Some(settings) = self.settings.as_mut() {
                    settings.cell = cell;
                    settings.window.request_redraw();
                }
            }
            WindowEvent::ThemeChanged(_) | WindowEvent::Focused(_) | WindowEvent::Occluded(false) => {
                if let Some(settings) = self.settings.as_ref() {
                    settings.window.request_redraw();
                }
                self.update_secure_input();
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(settings) = self.settings.as_mut() {
                    settings.cursor = (position.x as f32, position.y as f32);
                    let (x, y) = settings.cursor;
                    let on_text_field = settings.popup.is_none() && matches!(form::hit(&settings.hits, x, y), Some(form::Hit::Text(_)));
                    settings.window.set_cursor(if on_text_field { CursorIcon::Text } else { CursorIcon::Default });
                    settings.window.request_redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some(settings) = self.settings.as_mut() {
                    let pixels = match delta {
                        MouseScrollDelta::LineDelta(_, lines) => lines * settings.cell.height * 3.0,
                        MouseScrollDelta::PixelDelta(position) => position.y as f32,
                    };
                    let visible = settings.window.inner_size().height as f32 - settings.titlebar - settings.cell.height * 4.0;
                    let limit = (settings.content_height - visible).max(0.0);
                    settings.scroll = (settings.scroll - pixels).clamp(0.0, limit);
                    settings.popup = None;
                    settings.window.request_redraw();
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: WinitButton::Left, .. } => self.settings_click(event_loop),
            WindowEvent::ModifiersChanged(modifiers) => {
                if let Some(settings) = self.settings.as_mut() {
                    settings.modifiers_primary = modifiers.state().super_key();
                    settings.modifiers_ctrl = modifiers.state().control_key();
                    settings.modifiers_alt = modifiers.state().alt_key();
                    settings.modifiers_shift = modifiers.state().shift_key();
                }
            }
            WindowEvent::KeyboardInput { event, .. } => self.settings_key(event_loop, event),
            WindowEvent::Ime(Ime::Commit(text)) => {
                if let Some((_, editing)) = self.settings.as_mut().and_then(|settings| settings.editing.as_mut()) {
                    editing.push_str(&text);
                }
                if let Some(settings) = self.settings.as_ref() {
                    settings.window.request_redraw();
                }
            }
            _ => {}
        }
    }
}
