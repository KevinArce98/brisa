use super::*;

impl App {
    pub(super) fn register_hotkey(&mut self) {
        use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
        if self.wayland {
            self.ask_portal();
            return;
        }
        let wanted = self.config.quick_terminal.then(|| self.config.quick_terminal_hotkey.clone());
        if self.registered.as_ref().map(|(_, text)| text) == wanted.as_ref() {
            return;
        }
        if let (Some(manager), Some((hotkey, _))) = (self.hotkeys.as_ref(), self.registered.take()) {
            let _ = manager.unregister(hotkey);
        }
        let Some(text) = wanted else { return };
        if self.hotkeys.is_none() {
            self.hotkeys = GlobalHotKeyManager::new().ok();
            let proxy = std::sync::Mutex::new(self.proxy.clone());
            GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
                if event.state == HotKeyState::Pressed {
                    if let Ok(proxy) = proxy.lock() {
                        let _ = proxy.send_event(UserEvent::Hotkey(event.id));
                    }
                }
            }));
        }
        let Some(manager) = self.hotkeys.as_ref() else { return };
        match quick::hotkey(&text).map(|hotkey| manager.register(hotkey).map(|_| hotkey)) {
            Some(Ok(hotkey)) => {
                self.registered = Some((hotkey, text));
                self.hotkey_warned = None;
            }
            _ if self.hotkey_warned.as_deref() == Some(text.as_str()) => {}
            // The default shortcut is often taken by another app (Ctrl+Alt+Space is on
            // many Windows machines); the user never chose it, so don't greet every
            // launch with a dialog about it. A shortcut the user picked still warns.
            _ if text == Config::default().quick_terminal_hotkey => {
                self.hotkey_warned = Some(text.clone());
                eprintln!("brisa: the quick terminal shortcut {} is taken by another app", quick::symbols(&text));
            }
            _ => {
                self.hotkey_warned = Some(text.clone());
                let text = quick::symbols(&text);
                let spanish = self.spanish();
                let title = if spanish { "Atajo global no disponible" } else { "Global shortcut unavailable" }.to_string();
                let message = if spanish {
                    vec![
                        format!("No se pudo registrar {text} para la terminal rápida."),
                        "Otra app lo usa o la combinación no es válida.".to_string(),
                        "Cámbialo en Ajustes o en quick_terminal_hotkey.".to_string(),
                    ]
                } else {
                    vec![
                        format!("Could not register {text} for the quick terminal."),
                        "Another app uses it or the combination is not valid.".to_string(),
                        "Change it in Settings or in quick_terminal_hotkey.".to_string(),
                    ]
                };
                match self.windows.iter().find(|(_, window)| !window.quick).map(|(id, _)| *id) {
                    Some(id) => self.notice(id, title, message),
                    None => eprintln!("brisa: {title}: {text}"),
                }
            }
        }
    }

    pub(super) fn ask_portal(&mut self) {
        #[cfg(all(unix, not(target_os = "macos")))]
        if self.config.quick_terminal && self.binding == quick::Binding::App {
            self.binding = quick::Binding::Asking;
            let description = if self.spanish() { "Mostrar u ocultar la terminal rápida" } else { "Show or hide the quick terminal" };
            crate::portal::start(self.proxy.clone(), quick::portal_trigger(&self.config.quick_terminal_hotkey), description.to_string());
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    pub(super) fn portal_event(&mut self, event_loop: &ActiveEventLoop, event: crate::portal::PortalEvent) {
        use crate::portal::PortalEvent;
        match event {
            PortalEvent::Activated(activation) => {
                if self.config.quick_terminal {
                    self.activation = activation;
                    self.toggle_quick_terminal(event_loop);
                    self.activation = None;
                }
                return;
            }
            PortalEvent::Bound(trigger) => self.binding = quick::Binding::Desktop(trigger),
            PortalEvent::Unavailable => self.binding = quick::Binding::Command(crate::instance::toggle_command()),
        }
        if let Some(settings) = self.settings.as_ref() {
            settings.window.request_redraw();
        }
    }

    pub(super) fn quick_frames(&self, event_loop: &ActiveEventLoop) -> (quick::Frame, quick::Frame) {
        let area = titlebar::work_area(self.config.quick_terminal_screen == "mouse")
            .map(|(x, y, width, height)| quick::Frame { x, y, width, height })
            .or_else(|| {
                let monitor = (self.config.quick_terminal_screen == "mouse")
                    .then(titlebar::pointer_position)
                    .flatten()
                    .and_then(|(x, y)| {
                        event_loop.available_monitors().find(|monitor| {
                            let (position, size) = (monitor.position(), monitor.size());
                            let (left, top) = (position.x as f64, position.y as f64);
                            x >= left && x < left + size.width as f64 && y >= top && y < top + size.height as f64
                        })
                    })
                    .or_else(|| event_loop.primary_monitor())
                    .or_else(|| event_loop.available_monitors().next())?;
                let scale = monitor.scale_factor();
                let position = monitor.position().to_logical::<f64>(scale);
                let size = monitor.size().to_logical::<f64>(scale);
                Some(quick::Frame { x: position.x, y: position.y, width: size.width, height: size.height })
            })
            .unwrap_or(quick::Frame { x: 0.0, y: 0.0, width: 1200.0, height: 800.0 });
        quick::frames(area, self.config.quick_terminal_position, self.config.quick_terminal_size)
    }

    pub(super) fn place(window: &Window, frame: quick::Frame) {
        window.set_outer_position(LogicalPosition::new(frame.x, frame.y));
    }

    pub(super) fn quick_animates(&self) -> bool {
        if self.wayland {
            return false;
        }
        #[cfg(target_os = "macos")]
        if crate::macos::reduce_motion() {
            return false;
        }
        self.config.quick_terminal_animates
    }

    pub(super) fn remember_previous_app(&mut self) {
        #[cfg(target_os = "macos")]
        {
            self.previous_app = crate::macos::frontmost_other_app();
        }
    }

    pub(super) fn toggle_quick_terminal(&mut self, event_loop: &ActiveEventLoop) {
        if self.motion.is_some() {
            return;
        }
        if let Some(id) = self.quick {
            if let Some(window) = self.windows.get(&id) {
                if window.window.is_visible().unwrap_or(true) && window.focused {
                    self.hide_quick(id);
                    #[cfg(target_os = "macos")]
                    if let Some(pid) = self.previous_app.take() {
                        crate::macos::activate_app(pid);
                    }
                } else if self.wayland {
                    self.reopen_quick(event_loop, id);
                } else {
                    self.remember_previous_app();
                    self.show_quick(event_loop, id);
                }
                return;
            }
            self.quick = None;
        }
        self.remember_previous_app();
        let (shown, _) = self.quick_frames(event_loop);
        let geometry = (LogicalSize::new(shown.width, shown.height), Some(LogicalPosition::new(shown.x, shown.y)));
        let Some(id) = self.create_window(event_loop, Some(geometry), self.config.font_size) else { return };
        if let Some(window) = self.windows.get_mut(&id) {
            window.quick = true;
            window.window.set_window_level(WindowLevel::AlwaysOnTop);
            #[cfg(target_os = "macos")]
            crate::macos::configure_quick(&window.window);
            #[cfg(windows)]
            window.window.set_decorations(false);
        }
        if self.new_tab(id, dirs::home_dir(), None).is_none() {
            self.windows.remove(&id);
            return;
        }
        self.quick = Some(id);
        self.show_quick(event_loop, id);
    }

    pub(super) fn show_quick(&mut self, event_loop: &ActiveEventLoop, id: WindowId) {
        let (shown, hidden) = self.quick_frames(event_loop);
        let animates = self.quick_animates();
        let Some(window) = self.windows.get(&id) else { return };
        #[cfg(target_os = "macos")]
        crate::macos::set_alpha(&window.window, if animates { 0.0 } else { 1.0 });
        let _ = window.window.request_inner_size(LogicalSize::new(shown.width, shown.height));
        Self::place(&window.window, if animates { hidden } else { shown });
        window.window.set_visible(true);
        window.window.focus_window();
        window.window.request_redraw();
        if animates {
            self.motion = Some(Motion { window: id, from: hidden, to: shown, start: Instant::now(), duration: quick::ANIMATION_IN, entering: true });
        }
    }

    pub(super) fn reopen_quick(&mut self, event_loop: &ActiveEventLoop, old: WindowId) {
        let (shown, _) = self.quick_frames(event_loop);
        let font_size = self.windows.get(&old).map_or(self.config.font_size, |window| window.font_size);
        let Some(id) = self.create_window(event_loop, Some((LogicalSize::new(shown.width, shown.height), None)), font_size) else { return };
        let Some(mut previous) = self.windows.remove(&old) else { return };
        let Some(window) = self.windows.get_mut(&id) else { return };
        window.quick = true;
        window.panes = std::mem::take(&mut previous.panes);
        window.tabs = std::mem::take(&mut previous.tabs);
        window.active = previous.active;
        window.refresh_titlebar();
        window.relayout();
        for pane in window.panes.keys() {
            self.owners.insert(*pane, id);
        }
        if self.dock_owner == Some(old) {
            self.dock_owner = Some(id);
        }
        self.quick = Some(id);
    }

    pub(super) fn hide_quick(&mut self, id: WindowId) {
        let animates = self.quick_animates();
        let Some(window) = self.windows.get(&id) else { return };
        if self.wayland {
            window.window.set_minimized(true);
            return;
        }
        if !animates {
            window.window.set_visible(false);
            return;
        }
        let scale = window.window.scale_factor();
        let position = window.window.outer_position().map(|position| position.to_logical::<f64>(scale)).unwrap_or_default();
        let size = window.window.outer_size().to_logical::<f64>(scale);
        let from = quick::Frame { x: position.x, y: position.y, width: size.width, height: size.height };
        let to = match self.config.quick_terminal_position {
            QuickPosition::Top => quick::Frame { y: from.y - from.height, ..from },
            QuickPosition::Bottom => quick::Frame { y: from.y + from.height, ..from },
            QuickPosition::Left => quick::Frame { x: from.x - from.width, ..from },
            QuickPosition::Right => quick::Frame { x: from.x + from.width, ..from },
        };
        self.motion = Some(Motion { window: id, from, to, start: Instant::now(), duration: quick::ANIMATION_OUT, entering: false });
    }

    pub(super) fn advance_motion(&mut self, now: Instant) -> Option<Instant> {
        let motion = self.motion.as_ref()?;
        let Some(window) = self.windows.get(&motion.window) else {
            self.motion = None;
            return None;
        };
        let progress = now.duration_since(motion.start).as_secs_f32() / motion.duration;
        let eased = quick::ease(progress, motion.entering);
        let frame = quick::Frame {
            x: motion.from.x + (motion.to.x - motion.from.x) * eased,
            y: motion.from.y + (motion.to.y - motion.from.y) * eased,
            ..motion.to
        };
        Self::place(&window.window, frame);
        #[cfg(target_os = "macos")]
        crate::macos::set_alpha(&window.window, if motion.entering { eased } else { 1.0 - eased });
        if progress < 1.0 {
            return Some(now + Duration::from_millis(8));
        }
        if !motion.entering {
            window.window.set_visible(false);
            #[cfg(target_os = "macos")]
            crate::macos::set_alpha(&window.window, 1.0);
        }
        self.motion = None;
        None
    }
}
