use super::*;

impl App {
    pub(super) fn open_window(&mut self, event_loop: &ActiveEventLoop, directory: Option<PathBuf>, command: Option<String>) {
        let size = LogicalSize::new(920.0, 580.0);
        let centered = event_loop.primary_monitor().map(|monitor| {
            let scale = monitor.scale_factor();
            let origin = monitor.position().to_logical::<f64>(scale);
            let area = monitor.size().to_logical::<f64>(scale);
            LogicalPosition::new(
                origin.x + ((area.width - size.width) / 2.0).max(0.0),
                origin.y + ((area.height - size.height) / 2.0).max(0.0),
            )
        });
        let Some(id) = self.create_window(event_loop, Some((size, centered)), self.config.font_size) else { return };
        if self.new_tab(id, directory, command).is_none() {
            self.windows.remove(&id);
            if self.windows.is_empty() {
                event_loop.exit();
            }
        }
    }

    pub(super) fn create_window(&mut self, event_loop: &ActiveEventLoop, geometry: Option<Geometry>, font_size: f32) -> Option<WindowId> {
        let transparent = self.config.background_opacity < 1.0;
        let (size, position) = geometry.unwrap_or((LogicalSize::new(920.0, 580.0), None));
        let mut attributes = Window::default_attributes()
            .with_title("Brisa")
            .with_inner_size(size)
            .with_min_inner_size(LogicalSize::new(320.0, 200.0))
            .with_transparent(transparent)
            .with_blur(transparent && !cfg!(windows));
        if let Some(position) = position {
            attributes = attributes.with_position(position);
        }
        let attributes = titlebar::activation(titlebar::configure(attributes.with_visible(false)), self.activation.take());
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                eprintln!("brisa: cannot open a window: {error}");
                crate::crash::record(&format!("cannot open a window: {error}"));
                return None;
            }
        };
        #[cfg(target_os = "macos")]
        if transparent {
            crate::macos::fit_blur_to_rounded_corners(&window);
        }
        window.set_ime_allowed(true);
        window.set_cursor(CursorIcon::Text);
        let access = accesskit_winit::Adapter::with_event_loop_proxy(event_loop, &window, self.proxy.clone());
        window.set_visible(true);

        let surface = if let Some(gpu) = self.gpu.as_ref() {
            gpu.instance.create_surface(window.clone())
        } else {
            #[allow(unused_mut)]
            let mut descriptor = wgpu::InstanceDescriptor::new_with_display_handle(Box::new(event_loop.owned_display_handle()));
            // A see-through window on Windows has no GDI redirection surface (see
            // titlebar::configure), so it must present through DirectComposition,
            // which only DX12 offers. WGPU_BACKEND still overrides this.
            #[cfg(windows)]
            if transparent {
                descriptor.backends = wgpu::Backends::DX12;
                descriptor.backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
            }
            let instance = wgpu::Instance::new(descriptor.with_env());
            let surface = instance.create_surface(window.clone());
            if let Ok(surface) = surface.as_ref() {
                match pollster::block_on(Gpu::new(instance, surface)) {
                    Ok(gpu) => self.gpu = Some(gpu),
                    Err(error) => {
                        eprintln!("brisa: {error}");
                        crate::crash::record(&error);
                        event_loop.exit();
                        return None;
                    }
                }
            }
            surface
        };
        let surface = match surface {
            Ok(surface) => surface,
            Err(error) => {
                eprintln!("brisa: cannot draw in the window: {error}");
                crate::crash::record(&format!("cannot draw in the window: {error}"));
                if self.windows.is_empty() {
                    event_loop.exit();
                }
                return None;
            }
        };
        let gpu = self.gpu.as_ref().expect("gpu");
        let renderer = WindowRenderer::new(gpu, window.clone(), surface, self.config.background_opacity);
        let font_size = font_size.clamp(6.0, 72.0);
        let family = self.fonts.resolved(&self.config.font_family);
        self.fonts.family = family.clone();
        let cell = self.fonts.measure(font_size * window.scale_factor() as f32);
        let dark = window.theme().is_none_or(|theme| theme == WindowTheme::Dark);
        let id = window.id();
        self.windows.insert(
            id,
            BrisaWindow {
                renderer,
                panes: HashMap::new(),
                tabs: Vec::new(),
                active: 0,
                window,
                modifiers: Modifiers::default(),
                font_size,
                font_family: family,
                cell,
                theme: self.config.theme_for_appearance(dark),
                focused: true,
                blink_visible: true,
                blink_since: Instant::now(),
                ime_composing: false,
                cursor: PhysicalPosition::new(0.0, 0.0),
                dragging: None,
                captured: None,
                scrolling: None,
                menu_geometry: None,
                logical_padding: self.config.padding,
                always_show_tab_bar: self.config.always_show_tab_bar,
                titlebar: 0.0,
                palette: None,
                palette_geometry: None,
                language: self.language(),
                banner_geometry: None,
                popup: None,
                popup_geometry: None,
                dialog: None,
                dialog_buttons: Vec::new(),
                renaming: None,
                link: None,
                quick: false,
                tabs_on_side: self.config.tabs_on_side(),
                sidebar_points: self.config.tab_sidebar_width,
                resizing_sidebar: false,
                tab_click: None,
                link_press: None,
                tab_drag: None,
                badge_due: None,
                badges: Vec::new(),
                animation_phase: 0.0,
                next_animation_frame: None,
                applied_appearance: None,
                tab_first: 0,
                access: Some(access),
                access_dirty: false,
                announcement: String::new(),
            },
        );
        if let Some(window) = self.windows.get_mut(&id) {
            window.refresh_titlebar();
        }
        Some(id)
    }

    pub(super) fn spawn_pane(&mut self, window_id: WindowId, directory: Option<PathBuf>, command: Option<String>) -> Option<PaneId> {
        self.spawn_pane_with(window_id, directory, command, None, None)
    }

    pub(super) fn spawn_pane_with(
        &mut self,
        window_id: WindowId,
        directory: Option<PathBuf>,
        command: Option<String>,
        replay: Option<crate::saved_screen::Replay>,
        font_override: Option<f32>,
    ) -> Option<PaneId> {
        self.session_changed();
        let (family, scale) = self.windows.get(&window_id).map(|window| (window.font_family.clone(), window.scale()))?;
        let font_size = font_override.unwrap_or(self.config.font_size);
        self.fonts.family = family;
        let cell = self.fonts.measure(font_size * scale);
        let window = self.windows.get_mut(&window_id)?;
        let id = self.next_pane;
        self.next_pane += 1;
        let size = pane::grid_size(window.content(), cell, window.padding());
        let directory = directory.filter(|directory| directory.is_dir());
        match Session::spawn(
            &self.config,
            size,
            window.scale(),
            self.proxy.clone(),
            id,
            directory.clone(),
            &random_text(32),
            replay.as_ref(),
        ) {
            Ok(session) => {
                let pending = command.map(|command| (command, Instant::now() + PROMPT_WAIT));
                session.term.lock().set_color_scheme(window.theme.is_dark());
                let mut pane = Pane::new(id, session, directory, pending, cell, font_size, font_override);
                if let Some(replay) = replay {
                    pane.shell.blocks = replay.blocks;
                }
                window.panes.insert(id, pane);
                self.owners.insert(id, window_id);
                Some(id)
            }
            Err(error) => {
                eprintln!("brisa: cannot start the shell: {error}");
                None
            }
        }
    }

    pub(super) fn new_tab(&mut self, window_id: WindowId, directory: Option<PathBuf>, command: Option<String>) -> Option<PaneId> {
        let id = self.spawn_pane(window_id, directory, command)?;
        let window = self.windows.get_mut(&window_id)?;
        let position = if window.tabs.is_empty() { 0 } else { (window.active + 1).min(window.tabs.len()) };
        window.tabs.insert(position, Tab::new(id));
        window.active = position;
        window.reveal_tab(position);
        window.relayout();
        window.update_title();
        self.refresh_tab_look(window_id);
        Some(id)
    }

    pub(super) fn refresh_tab_look(&mut self, id: WindowId) {
        let Some(window) = self.windows.get(&id) else { return };
        let dark = window.window.theme().is_none_or(|theme| theme == WindowTheme::Dark);
        let tab = window.active_tab();
        let profile = tab.and_then(|tab| tab.profile.as_deref()).and_then(|name| self.config.profile(name));
        let theme = profile
            .and_then(|profile| profile.theme.as_deref())
            .and_then(|name| self.config.theme_named(name))
            .unwrap_or_else(|| self.config.theme_for_appearance(dark));
        let family = self.fonts.resolved(profile.and_then(|profile| profile.font_family.as_deref()).unwrap_or(&self.config.font_family));
        let follows = self.config.follow_system_appearance && profile.and_then(|profile| profile.theme.as_ref()).is_none();
        let appearance = if follows {
            None
        } else if theme.is_dark() {
            Some(WindowTheme::Dark)
        } else {
            Some(WindowTheme::Light)
        };
        let Some(window) = self.windows.get_mut(&id) else { return };
        if window.applied_appearance != Some(appearance) {
            window.applied_appearance = Some(appearance);
            window.window.set_theme(appearance);
        }
        titlebar::style(&window.window, &theme, self.config.background_opacity < 1.0);
        let dark = theme.is_dark();
        for pane in window.panes.values() {
            pane.session.term.lock().set_color_scheme(dark);
        }
        window.theme = theme;
        window.window.request_redraw();
        if family != window.font_family {
            window.font_family = family;
            window.renderer.clear_text();
        }
        self.apply_fonts(id);
    }

    pub(super) fn set_tab_profile(&mut self, id: WindowId, index: usize, profile: Option<String>, manual: bool) {
        let font_size = profile.as_deref().and_then(|name| self.config.profile(name)).and_then(|profile| profile.font_size);
        let Some(window) = self.windows.get_mut(&id) else { return };
        let active = window.active == index;
        let Some(tab) = window.tabs.get_mut(index) else { return };
        tab.profile_manual = manual && profile.is_some();
        tab.profile = profile;
        tab.font_size = font_size;
        if active {
            self.refresh_tab_look(id);
        }
        self.session_changed();
    }

    pub(super) fn new_tab_with_profile(&mut self, id: WindowId, name: Option<String>) {
        let profile = name.as_deref().and_then(|name| self.config.profile(name)).cloned();
        let current = self.windows.get(&id).and_then(|window| window.focused_pane()?.directory.clone());
        let home = dirs::home_dir();
        let directory = profile
            .as_ref()
            .and_then(|profile| profile.directory.as_deref())
            .map(|directory| PathBuf::from(crate::config::expand_home(directory, home.as_deref())))
            .filter(|directory| directory.is_dir())
            .or(current);
        let command = profile.as_ref().and_then(|profile| profile.command.clone());
        if self.new_tab(id, directory, command).is_none() {
            return;
        }
        let Some(index) = self.windows.get(&id).map(|window| window.active) else { return };
        if let Some(profile) = profile {
            let color = profile.tab_color.clone().filter(|color| window::TAB_COLORS.iter().any(|(known, ..)| known == color));
            if let Some(tab) = self.windows.get_mut(&id).and_then(|window| window.tabs.get_mut(index)) {
                tab.color = color;
            }
            self.set_tab_profile(id, index, Some(profile.name), true);
        }
    }

    pub(super) fn auto_profile_tab(&mut self, window_id: WindowId, index: usize) {
        let focused = self.windows.get(&window_id).and_then(|window| window.tabs.get(index)).map(|tab| tab.focused);
        if let Some(pane_id) = focused {
            self.auto_profile(window_id, pane_id);
        }
    }

    pub(super) fn auto_profile(&mut self, window_id: WindowId, pane_id: PaneId) {
        let Some(window) = self.windows.get(&window_id) else { return };
        if window.quick {
            return;
        }
        let Some(index) = window.tabs.iter().position(|tab| tab.root.panes().contains(&pane_id)) else { return };
        let tab = &window.tabs[index];
        if tab.profile_manual || tab.focused != pane_id {
            return;
        }
        let Some(directory) = window.panes.get(&pane_id).and_then(|pane| pane.directory.clone()) else { return };
        let matched = self.config.matching_profile(&directory).map(|profile| profile.name.clone());
        if matched != tab.profile {
            self.set_tab_profile(window_id, index, matched, false);
        }
    }

    pub(super) fn split(&mut self, window_id: WindowId, axis: Axis, directory: Option<PathBuf>, command: Option<String>) {
        let Some(focused) = self.windows.get(&window_id).and_then(BrisaWindow::focused_id) else { return };
        let directory = directory.or_else(|| self.windows.get(&window_id)?.panes.get(&focused)?.directory.clone());
        let inherited = self.windows.get(&window_id).and_then(|window| window.panes.get(&focused)?.font_override);
        let Some(id) = self.spawn_pane_with(window_id, directory, command, None, inherited) else { return };
        let Some(window) = self.windows.get_mut(&window_id) else { return };
        if let Some(tab) = window.active_tab_mut() {
            tab.root.split(focused, id, axis);
            tab.root.equalize_around(id, axis);
            tab.focused = id;
            tab.zoomed = false;
        }
        window.relayout();
        window.update_title();
        self.report_pane_focus(window_id, Some(focused));
    }

    fn report_pane_focus(&mut self, window_id: WindowId, previous: Option<PaneId>) {
        let Some(window) = self.windows.get_mut(&window_id) else { return };
        let current = window.focused_id();
        if !window.focused || previous == current {
            return;
        }
        for (pane_id, report) in [(previous, &b"\x1b[O"[..]), (current, &b"\x1b[I"[..])] {
            let Some(pane) = pane_id.and_then(|pane_id| window.panes.get_mut(&pane_id)) else { continue };
            if pane.session.term.lock().mode().focus_reports {
                pane.session.write(report);
            }
        }
    }

    pub(super) fn close_pane(&mut self, event_loop: &ActiveEventLoop, pane_id: PaneId) {
        let window_id = self.owners.get(&pane_id).copied();
        let alone = window_id.and_then(|id| self.windows.get(&id)?.tabs.iter().position(|tab| tab.root.panes() == [pane_id]));
        if let (Some(window_id), Some(index)) = (window_id, alone) {
            self.remember_closed_tab(window_id, index);
        }
        self.remove_pane(event_loop, pane_id);
    }

    fn remove_pane(&mut self, event_loop: &ActiveEventLoop, pane_id: PaneId) {
        self.session_changed();
        let Some(window_id) = self.owners.remove(&pane_id) else { return };
        let Some(window) = self.windows.get_mut(&window_id) else { return };
        let previous = window.focused_id();
        let mut active_tab_closed = false;
        window.panes.remove(&pane_id);
        if window.captured == Some(pane_id) {
            window.captured = None;
        }
        if let Some(index) = window.tabs.iter().position(|tab| tab.root.panes().contains(&pane_id)) {
            let tab = &mut window.tabs[index];
            let position = tab.root.panes().iter().position(|pane| *pane == pane_id).unwrap_or(0);
            match tab.root.clone().remove(pane_id) {
                Some(root) => {
                    tab.root = root;
                    if tab.focused == pane_id {
                        let panes = tab.root.panes();
                        tab.focused = panes[position.min(panes.len() - 1)];
                        tab.zoomed = false;
                    }
                }
                None => {
                    active_tab_closed = index == window.active;
                    window.tabs.remove(index);
                    if window.active >= window.tabs.len() || index < window.active {
                        window.active = window.active.saturating_sub(1);
                    }
                }
            }
        }
        if window.tabs.is_empty() {
            self.close_window(event_loop, window_id);
            return;
        }
        if active_tab_closed {
            let active = window.active;
            self.select_tab(window_id, active);
        } else {
            window.relayout();
            window.update_title();
        }
        self.report_pane_focus(window_id, previous.filter(|previous| *previous != pane_id));
    }

    pub(super) fn close_tab(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId, index: usize) {
        let panes = self.windows.get(&window_id).and_then(|window| window.tabs.get(index)).map(|tab| tab.root.panes()).unwrap_or_default();
        self.remember_closed_tab(window_id, index);
        for pane in panes {
            self.remove_pane(event_loop, pane);
        }
    }

    pub(super) fn close_window(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId) {
        self.session_changed();
        self.keep_session_before_closing(window_id);
        if let Some(window) = self.windows.remove(&window_id) {
            for id in window.panes.keys() {
                self.owners.remove(id);
            }
        }
        if self.quick == Some(window_id) {
            self.quick = None;
            self.motion = None;
        }
        if self.windows.values().all(|window| window.quick) {
            let stays = cfg!(target_os = "macos") && self.registered.is_some();
            if !stays {
                event_loop.exit();
            }
        }
    }

    pub(super) fn select_tab(&mut self, window_id: WindowId, index: usize) {
        self.session_changed();
        let Some(window) = self.windows.get_mut(&window_id) else { return };
        if index >= window.tabs.len() {
            return;
        }
        let previous = window.focused_id().filter(|pane_id| window.panes.contains_key(pane_id));
        window.active = index;
        window.renaming = None;
        window.reveal_tab(index);
        for id in window.tabs[index].root.panes() {
            if let Some(pane) = window.panes.get_mut(&id) {
                pane.bell = false;
                pane.failed_unseen = false;
                pane.status_unseen = false;
            }
        }
        window.relayout();
        window.update_title();
        self.refresh_tab_look(window_id);
        self.report_pane_focus(window_id, previous);
    }

    pub(super) fn focus_pane(&mut self, window_id: WindowId, pane_id: PaneId) {
        let Some(window) = self.windows.get_mut(&window_id) else { return };
        let Some(tab) = window.active_tab_mut() else { return };
        if !tab.root.panes().contains(&pane_id) || tab.focused == pane_id {
            return;
        }
        let previous = tab.focused;
        tab.focused = pane_id;
        if tab.zoomed {
            window.relayout();
        }
        if let Some(pane) = window.panes.get_mut(&pane_id) {
            pane.bell = false;
        }
        window.wake_cursor();
        window.update_title();
        window.window.request_redraw();
        self.report_pane_focus(window_id, Some(previous));
    }

    pub(super) fn move_tab(&mut self, id: WindowId, index: usize, delta: isize) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        let target = index as isize + delta;
        if target < 0 || target as usize >= window.tabs.len() || index >= window.tabs.len() {
            return;
        }
        let target = target as usize;
        window.tabs.swap(index, target);
        if window.active == index {
            window.active = target;
        } else if window.active == target {
            window.active = index;
        }
        window.window.request_redraw();
        self.session_changed();
    }

    pub(super) fn start_rename(&mut self, id: WindowId) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        if window.quick || window.tabs.is_empty() {
            return;
        }
        if window.tab_bar().is_none() {
            window.always_show_tab_bar = true;
            window.relayout();
        }
        let index = window.active;
        let current = window.tabs.get(index).and_then(|tab| tab.name.clone()).unwrap_or_default();
        window.renaming = Some(window::Rename { index, selected: !current.is_empty(), text: current });
        window.window.request_redraw();
    }

    pub(super) fn finish_rename(&mut self, id: WindowId, save: bool) {
        let always = self.config.always_show_tab_bar;
        let Some(window) = self.windows.get_mut(&id) else { return };
        let Some(window::Rename { index, text, .. }) = window.renaming.take() else { return };
        if save && let Some(tab) = window.tabs.get_mut(index) {
            let name = text.trim_matches([' ', '\t']).to_string();
            tab.name = (!name.is_empty()).then_some(name);
        }
        if window.always_show_tab_bar != always {
            window.always_show_tab_bar = always;
            window.relayout();
        }
        window.update_title();
        window.window.request_redraw();
        if save {
            self.session_changed();
        }
    }

    pub(super) fn pane_visible(window: &BrisaWindow, pane: PaneId) -> bool {
        window.active_tab().is_some_and(|tab| if tab.zoomed { tab.focused == pane } else { tab.root.panes().contains(&pane) })
    }

    pub(super) fn pane(&self, pane_id: PaneId) -> Option<&Pane> {
        self.windows.get(self.owners.get(&pane_id)?)?.panes.get(&pane_id)
    }

    pub(super) fn reveal_pane(&mut self, pane_id: PaneId) {
        #[cfg(target_os = "macos")]
        crate::macos::activate();
        let Some(window_id) = self.owners.get(&pane_id).copied() else { return };
        let index = self.windows.get(&window_id).and_then(|window| window.tabs.iter().position(|tab| tab.root.panes().contains(&pane_id)));
        if let Some(index) = index {
            self.select_tab(window_id, index);
            self.focus_pane(window_id, pane_id);
        }
        if let Some(window) = self.windows.get(&window_id) {
            window.window.set_visible(true);
            window.window.focus_window();
        }
    }
}
