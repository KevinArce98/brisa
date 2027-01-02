mod closed_tabs;
mod commands;
mod configuration;
mod dialogs;
mod drawing;
mod menu_bar;
mod persistence;
mod pointer;
mod preferences;
mod quick_terminal;
mod system;
mod tabs;
mod terminal_events;
mod typing;
mod updating;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition};
use winit::event::{ElementState, Ime, KeyEvent, Modifiers, MouseButton as WinitButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::window::{CursorIcon, Theme as WindowTheme, UserAttentionType, Window, WindowId, WindowLevel};

use self::persistence::TextToSave;
use crate::blocks;
use crate::config::{Config, QuickPosition};
use crate::emulator::{self, Event as TermEvent, Mode, Point, Scroll, SelectionKind, Side};
use crate::form;
use crate::frame::{self, CellMetrics, FrameInput};
use crate::i18n::Language;
use crate::input::{self, Action, Chord, MouseButton};
use crate::keymap::{self, KeyAction, Keymap};
use crate::layout::{Axis, PaneId};
use crate::links::{self, Target};
use crate::menu::{self, Menu, MenuOutcome};
use crate::menus;
use crate::notify;
use crate::opener;
use crate::palette::{self, Command, Item, Outcome as PaletteOutcome, Palette, Toggle};
use crate::pane::{self, Pane};
use crate::popup::{Entry, Popup, PopupKey, PopupOutcome};
use crate::quick;
use crate::render::{Fonts, Gpu, Layer, PaneDraw, Scene, WindowRenderer};
use crate::search::{self, Search};
use crate::session::{self, LayoutNode, Restored, SessionWindow};
use crate::settings::{self, SettingsWindow};
use crate::shell::EditorRequest;
use crate::shell_stream::{Request, ShellEvent, is_failure};
use crate::sources;
use crate::tabbar::{self, TabHit};
use crate::terminal::{Session, UpdateEvent, UserEvent};
use crate::titlebar;
use crate::update::{self, Release, Staged};
use crate::window::{self, Banner, BannerButton, BrisaWindow, Closing, Dialog, DialogPurpose, LinkHover, PopupCommand, Tab};

const BLINK_INTERVAL: Duration = Duration::from_millis(530);
const BLINK_TIMEOUT: Duration = Duration::from_secs(15);
const MULTI_CLICK: Duration = Duration::from_millis(400);
const PROMPT_WAIT: Duration = Duration::from_secs(3);
const RESIZE_STEP: f32 = 0.05;
const SESSION_DELAY: Duration = Duration::from_secs(2);
const TEXT_DELAY: Duration = Duration::from_secs(60);
const PROGRESS_TIMEOUT: Duration = Duration::from_secs(15);
const ACTIVITY_FRAME: Duration = Duration::from_millis(120);
const ANIMATION_FRAME_MINIMUM: Duration = Duration::from_millis(10);
const BELL_FLASH: Duration = Duration::from_millis(150);
const ACCESS_INTERVAL: Duration = Duration::from_millis(500);

fn hex_id() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        static FALLBACK_COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_nanos() as u64);
        let count = FALLBACK_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        return format!("{nanos:016x}{:08x}{count:08x}", std::process::id());
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

struct Motion {
    window: WindowId,
    from: quick::Frame,
    to: quick::Frame,
    start: Instant,
    duration: f32,
    entering: bool,
}

enum UpdateStatus {
    Idle,
    Checking,
    Available(Release),
    Downloading(Release, f32),
    Ready(Release, Staged),
    Notice(String),
}

type Geometry = (LogicalSize<f64>, Option<LogicalPosition<f64>>);

fn random_text(length: usize) -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut bytes = vec![0u8; length];
    if getrandom::fill(&mut bytes).is_err() {
        return String::new();
    }
    bytes.iter().map(|byte| ALPHABET[*byte as usize % ALPHABET.len()] as char).collect()
}

fn shell_escape(path: &str, kind: crate::shell::ShellKind) -> Option<String> {
    use crate::shell::ShellKind;
    let plain = |allowed: &str| path.chars().all(|character| character.is_ascii_alphanumeric() || allowed.contains(character));
    match kind {
        ShellKind::PowerShell if plain("/\\._-:") => Some(path.to_string()),
        ShellKind::PowerShell => {
            let mut quoted = String::from("'");
            for character in path.chars() {
                if matches!(character, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
                    quoted.push(character);
                }
                quoted.push(character);
            }
            quoted.push('\'');
            Some(quoted)
        }
        ShellKind::Cmd | ShellKind::Other if cfg!(windows) || kind == ShellKind::Cmd => {
            if path.contains(['%', '"']) {
                None
            } else if plain("/\\._-:") {
                Some(path.to_string())
            } else {
                Some(format!("\"{path}\""))
            }
        }
        _ if plain("/._-+,:@%") => Some(path.to_string()),
        ShellKind::Fish => Some(format!("'{}'", path.replace('\\', "\\\\").replace('\'', "\\'"))),
        _ => Some(format!("'{}'", path.replace('\'', "'\\''"))),
    }
}

fn report_without_button(report: &[u8], mode: Mode) -> Vec<u8> {
    if mode.sgr_mouse {
        let text = String::from_utf8_lossy(report);
        if let Some(rest) = text.strip_prefix("\x1b[<")
            && let Some((_, tail)) = rest.split_once(';')
        {
            return format!("\x1b[<35;{tail}").into_bytes();
        }
        report.to_vec()
    } else {
        let mut bytes = report.to_vec();
        if bytes.len() >= 6 && bytes.starts_with(b"\x1b[M") {
            bytes[3] = 32 + 35;
        }
        bytes
    }
}

pub struct App {
    config: Config,
    proxy: EventLoopProxy<UserEvent>,
    gpu: Option<Gpu>,
    fonts: Fonts,
    windows: HashMap<WindowId, BrisaWindow>,
    owners: HashMap<PaneId, WindowId>,
    clipboard: Option<arboard::Clipboard>,
    next_blink: Instant,
    next_pane: PaneId,
    notifications_ready: bool,
    last_notifications: HashMap<Option<PaneId>, Instant>,
    update: UpdateStatus,
    banner_hidden: bool,
    next_update_look: Option<Instant>,
    ime_preedit: Option<(WindowId, String)>,
    ime_area: Option<(WindowId, [i32; 4])>,
    reported_config_problems: Vec<String>,
    relaunch: bool,
    memory: update::Memory,
    session_due: Option<Instant>,
    text_due: Option<Instant>,
    session_writer: Option<std::thread::JoinHandle<std::io::Result<session::WrittenTexts>>>,
    session_memory: crate::session::SessionMemory,
    closed_tabs: Vec<closed_tabs::ClosedTab>,
    held_keys: HashMap<(WindowId, winit::keyboard::PhysicalKey), Vec<PaneId>>,
    search_options: crate::search::Options,
    suggestion_history: Option<(Option<PathBuf>, Vec<String>)>,
    keymap: Keymap,
    started: Instant,
    access_due: Instant,
    secure_input: crate::secure::SecureInput,
    config_stamp: Option<std::time::SystemTime>,
    hotkeys: Option<global_hotkey::GlobalHotKeyManager>,
    registered: Option<(global_hotkey::hotkey::HotKey, String)>,
    hotkey_warned: Option<String>,
    wayland: bool,
    binding: quick::Binding,
    activation: Option<String>,
    quick: Option<WindowId>,
    motion: Option<Motion>,
    settings: Option<SettingsWindow>,
    #[cfg(target_os = "macos")]
    menubar: Option<crate::menubar::MenuBar>,
    launched: bool,
    #[cfg(target_os = "macos")]
    previous_app: Option<i32>,
    pending_opens: Vec<String>,
    dock_shown: Option<crate::shell_stream::Progress>,
    dock_owner: Option<WindowId>,
}

impl App {
    pub fn new(config: Config, proxy: EventLoopProxy<UserEvent>) -> Self {
        let mut fonts = Fonts::new(&config.font_family);
        fonts.set_features(config.font_ligatures, &config.font_features);
        let config_keys = config.keys.clone();
        Self {
            config,
            proxy,
            gpu: None,
            fonts,
            windows: HashMap::new(),
            owners: HashMap::new(),
            clipboard: arboard::Clipboard::new().ok(),
            next_blink: Instant::now() + BLINK_INTERVAL,
            next_pane: 1,
            notifications_ready: false,
            last_notifications: HashMap::new(),
            update: UpdateStatus::Idle,
            banner_hidden: false,
            next_update_look: None,
            ime_preedit: None,
            ime_area: None,
            reported_config_problems: Vec::new(),
            relaunch: false,
            memory: update::Memory::load(),
            session_due: None,
            text_due: None,
            session_writer: None,
            session_memory: crate::session::SessionMemory::default(),
            closed_tabs: Vec::new(),
            held_keys: HashMap::new(),
            search_options: crate::search::Options::default(),
            suggestion_history: None,
            keymap: Keymap::from_json(config_keys.as_ref()).0,
            secure_input: crate::secure::SecureInput::default(),
            started: Instant::now(),
            access_due: Instant::now(),
            config_stamp: Config::modified(),
            hotkeys: None,
            registered: None,
            hotkey_warned: None,
            wayland: false,
            binding: quick::Binding::App,
            activation: None,
            quick: None,
            motion: None,
            settings: None,
            #[cfg(target_os = "macos")]
            menubar: None,
            launched: false,
            #[cfg(target_os = "macos")]
            previous_app: None,
            pending_opens: Vec::new(),
            dock_shown: None,
            dock_owner: None,
        }
    }

    fn language(&self) -> Language {
        self.config.resolved_language()
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if !self.windows.is_empty() {
            return;
        }
        update::clean_stale_staging();
        crate::output_file::remove_old();
        match Config::write_default_file(self.keymap.all()) {
            Ok(true) => self.config_stamp = Config::modified(),
            Ok(false) => {}
            Err(error) => eprintln!("brisa: cannot write the default config.json: {error}"),
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use winit::platform::wayland::ActiveEventLoopExtWayland;
            self.wayland = event_loop.is_wayland();
        }
        let argument = std::env::args().nth(1).filter(|argument| !argument.starts_with("-psn"));
        let deferred = |argument: &String| argument.contains("://") || quick::toggle_request(argument).is_some();
        let directory = argument.as_ref().filter(|argument| !deferred(argument)).map(PathBuf::from);
        if let Some(item) = argument.filter(deferred) {
            self.pending_opens.push(item);
        }
        let restored = self.config.restore_session && self.restore_session(event_loop);
        if !restored {
            self.open_window(event_loop, directory, None);
        } else if let Some(directory) = directory {
            let directory = std::env::current_dir().unwrap_or_default().join(directory);
            self.pending_opens.push(directory.to_string_lossy().into_owned());
        }
        self.check_for_updates_when_due();
        self.register_hotkey();
        self.update_secure_input();
        self.watch_config();
        let language = self.language();
        let problems = Keymap::from_json(self.config.keys.as_ref()).1.iter().map(|problem| problem.message(language)).collect();
        self.report_config_problems(problems);
        #[cfg(target_os = "macos")]
        {
            let proxy = std::sync::Mutex::new(self.proxy.clone());
            muda::MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: muda::MenuEvent| {
                if let Ok(proxy) = proxy.lock() {
                    let _ = proxy.send_event(UserEvent::Menu(event.id.0.clone()));
                }
            })));
        }
        self.rebuild_menu();
        #[cfg(not(target_os = "macos"))]
        if crate::instance::owner() {
            crate::instance::listen(self.proxy.clone());
            crate::instance::register(self.language());
        }
        self.launched = true;
        let pending = std::mem::take(&mut self.pending_opens);
        if !pending.is_empty() {
            self.handle_opens(event_loop, pending);
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        #[cfg(not(target_os = "macos"))]
        crate::instance::forget();
        self.save_session(TextToSave::All);
        if let UpdateStatus::Ready(_, staged) = &self.update {
            update::install_on_exit(staged, self.relaunch);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Terminal(pane, event) => self.terminal_event(event_loop, pane, event),
            UserEvent::Shell(pane, events) => self.shell_events(event_loop, pane, events),
            UserEvent::Update(event) => self.update_event(event),
            UserEvent::ThemeFiles(paths) => self.imported_themes(paths),
            #[cfg(target_os = "macos")]
            UserEvent::Menu(id) => self.menu_command(event_loop, &id),
            UserEvent::Open(items) => {
                if self.launched {
                    self.handle_opens(event_loop, items);
                } else {
                    self.pending_opens.extend(items);
                }
            }
            UserEvent::FocusPane(pane) => self.reveal_pane(pane),
            UserEvent::Access(event) => match event.window_event {
                accesskit_winit::WindowEvent::InitialTreeRequested => self.push_access(event.window_id),
                accesskit_winit::WindowEvent::ActionRequested(request) => {
                    let id = event.window_id;
                    if let Some(choice) = crate::access::button_of(request.target_node) {
                        if request.action == accesskit::Action::Click {
                            self.dialog_choice(event_loop, id, choice);
                        }
                    } else if let Some(index) = crate::access::tab_of(request.target_node) {
                        self.select_tab(id, index);
                    } else if let Some(pane) = crate::access::pane_of(request.target_node) {
                        self.focus_pane(id, pane);
                    }
                    self.push_access(id);
                }
                accesskit_winit::WindowEvent::AccessibilityDeactivated => {}
            },
            #[cfg(target_os = "macos")]
            UserEvent::Reopen => {
                let shows_a_window = self.windows.values().any(|window| !window.quick && window.window.is_visible().unwrap_or(true));
                if !shows_a_window && !self.reopen_closed_session(event_loop) {
                    self.open_window(event_loop, None, None);
                }
            }
            UserEvent::ConfigChanged => {
                if Config::modified() != self.config_stamp {
                    self.reload_config(event_loop, false);
                }
            }
            UserEvent::Hotkey(hotkey) => {
                if self.registered.as_ref().is_some_and(|(registered, _)| registered.id() == hotkey) {
                    self.toggle_quick_terminal(event_loop);
                }
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            UserEvent::Portal(event) => self.portal_event(event_loop, event),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self.settings.as_ref().is_some_and(|settings| settings.window.id() == id) {
            self.settings_event(event_loop, event);
            return;
        }
        if let Some(window) = self.windows.get_mut(&id) {
            let handle = window.window.clone();
            if let Some(access) = window.access.as_mut() {
                access.process_event(&handle, &event);
            }
        }
        match event {
            WindowEvent::CloseRequested => self.request_close(event_loop, id, Closing::Window),
            WindowEvent::RedrawRequested => self.redraw(id),
            WindowEvent::Occluded(false) => {
                if let Some(window) = self.windows.get(&id) {
                    window.window.request_redraw();
                }
            }
            WindowEvent::Moved(_) => self.session_changed(),
            WindowEvent::Resized(size) if size.width == 0 || size.height == 0 => {}
            WindowEvent::Resized(size) => {
                self.session_changed();
                let Some(gpu) = self.gpu.as_ref() else { return };
                let Some(window) = self.windows.get_mut(&id) else { return };
                window.renderer.resize(gpu, size.width, size.height);
                window.refresh_titlebar();
                window.relayout();
                self.rewrap_dialog(id);
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.apply_fonts(id);
            }
            WindowEvent::ThemeChanged(_) => self.refresh_tab_look(id),
            WindowEvent::Focused(focused) => {
                let busy = self
                    .windows
                    .get(&id)
                    .is_some_and(|window| window.palette.is_some() || window.dialog.is_some() || window.popup.is_some());
                if !focused && self.quick == Some(id) && self.config.quick_terminal_autohide && self.motion.is_none() && !busy {
                    self.hide_quick(id);
                }
                let Some(window) = self.windows.get_mut(&id) else { return };
                window.focused = focused;
                window.wake_cursor();
                let handle = window.window.clone();
                if focused {
                    let active = window.active_tab().map(|tab| tab.root.panes()).unwrap_or_default();
                    for pane_id in active {
                        if let Some(pane) = window.panes.get_mut(&pane_id) {
                            pane.bell = false;
                            pane.failed_unseen = false;
                            pane.status_unseen = false;
                        }
                    }
                }
                if !focused && !window.badges.is_empty() {
                    window.badges.clear();
                }
                window.badge_due = None;
                if let Some(pane) = window.focused_pane_mut() {
                    let report = {
                        let mut term = pane.session.term.lock();
                        term.set_focused(focused);
                        term.mode().focus_reports
                    };
                    if report {
                        pane.session.write(if focused { &b"\x1b[I"[..] } else { &b"\x1b[O"[..] });
                    }
                }
                handle.request_redraw();
                self.update_secure_input();
                if focused {
                    self.refresh_menu_checks();
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                let tab_modifiers = self.keymap.chords_for("tab_1").first().map(|chord| keymap::modifiers_of(chord).to_string());
                if let Some(window) = self.windows.get_mut(&id) {
                    window.modifiers = modifiers;
                    let held = keymap::held_modifiers(Chord::from_modifiers(&window.modifiers));
                    let wanted = !held.is_empty() && tab_modifiers.as_deref() == Some(held.as_str()) && window.tab_bar().is_some();
                    window.badge_due = wanted.then(|| Instant::now() + Duration::from_secs(1));
                    if !window.badges.is_empty() {
                        window.badges.clear();
                        window.window.request_redraw();
                    }
                }
                self.update_link_hover(id);
            }
            WindowEvent::KeyboardInput { is_synthetic: true, .. } => {}
            WindowEvent::KeyboardInput { event, .. } => self.keyboard(event_loop, id, event),
            WindowEvent::Ime(ime) => {
                let text = {
                    let Some(window) = self.windows.get_mut(&id) else { return };
                    window.wake_cursor();
                    window.window.request_redraw();
                    match &ime {
                        Ime::Preedit(text, _) if !text.is_empty() => self.ime_preedit = Some((id, text.clone())),
                        _ if self.ime_preedit.as_ref().is_some_and(|(owner, _)| *owner == id) => self.ime_preedit = None,
                        _ => {}
                    }
                    match ime {
                        Ime::Preedit(text, _) => {
                            window.ime_composing = !text.is_empty();
                            None
                        }
                        Ime::Commit(text) => {
                            window.ime_composing = false;
                            Some(text)
                        }
                        Ime::Enabled | Ime::Disabled => {
                            window.ime_composing = false;
                            None
                        }
                    }
                };
                if let Some(text) = text {
                    self.type_text(id, text);
                }
            }
            WindowEvent::CursorMoved { position, .. } => self.mouse_moved(id, position),
            WindowEvent::MouseInput { state, button, .. } => {
                if state == ElementState::Pressed
                    && let Some(window) = self.windows.get_mut(&id)
                {
                    window.wake_cursor();
                }
                self.mouse_button(event_loop, id, state, button);
            }
            WindowEvent::MouseWheel { delta, .. } => self.mouse_wheel(id, delta),
            WindowEvent::DroppedFile(path) => {
                let target = self.windows.get(&id).and_then(|window| window.pane_at(window.cursor.x as f32, window.cursor.y as f32));
                if let Some(pane) = target {
                    self.focus_pane(id, pane);
                }
                let kind = self
                    .windows
                    .get(&id)
                    .and_then(BrisaWindow::focused_pane)
                    .map_or(crate::shell::ShellKind::Other, |pane| pane.session.kind);
                match shell_escape(&path.to_string_lossy(), kind) {
                    Some(escaped) => self.paste(id, Some(format!("{escaped} "))),
                    None => crate::secure::beep(),
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let mut wake: Option<Instant> = self.advance_motion(now);
        match self.session_due {
            Some(_) if self.windows.is_empty() => self.session_due = None,
            Some(due) if due <= now => self.save_session(TextToSave::None),
            Some(due) => wake = Some(due),
            None => {}
        }
        match self.text_due {
            Some(_) if self.windows.is_empty() => self.text_due = None,
            Some(due) if due <= now => self.save_session(TextToSave::Changed),
            due => wake = wake.into_iter().chain(due).min(),
        }
        if self.next_update_look.is_some_and(|due| due <= now) {
            self.check_for_updates_when_due();
        }
        wake = wake.into_iter().chain(self.next_update_look).min();
        let mut progress_expired = false;
        let mut badge_labels: Option<Vec<String>> = None;
        for window in self.windows.values_mut() {
            match window.badge_due {
                Some(due) if due <= now => {
                    window.badge_due = None;
                    let badge_labels = badge_labels.get_or_insert_with(|| {
                        (1..=9)
                            .map(|number| {
                                self.keymap
                                    .chords_for(&format!("tab_{number}"))
                                    .first()
                                    .map(|chord| keymap::label(chord))
                                    .unwrap_or_default()
                            })
                            .collect()
                    });
                    let count = window.tabs.len();
                    window.badges = (0..count)
                        .map(|index| match index {
                            _ if count > 0 && index == count - 1 && count > 8 => badge_labels[8].clone(),
                            0..=7 => badge_labels[index].clone(),
                            _ => String::new(),
                        })
                        .collect();
                    window.window.request_redraw();
                }
                Some(due) => wake = Some(wake.map_or(due, |soonest| soonest.min(due))),
                None => {}
            }
        }
        for window in self.windows.values_mut() {
            for pane in window.panes.values_mut() {
                if pane.progress.is_some_and(|(_, expiry)| expiry <= now) {
                    pane.progress = None;
                    window.window.request_redraw();
                    progress_expired = true;
                }
                if let Some((_, expiry)) = pane.progress {
                    wake = Some(wake.map_or(expiry, |soonest| soonest.min(expiry)));
                }
            }
            for (pane_id, pane) in &window.panes {
                if !Self::pane_visible(window, *pane_id) {
                    continue;
                }
                let Ok(mut images) = pane.session.images.try_lock() else { continue };
                if images.next_frame(now).is_some_and(|due| due <= now) && images.animate(now) {
                    window.window.request_redraw();
                }
                if let Some(due) = images.next_frame(now) {
                    let next = due.max(now + ANIMATION_FRAME_MINIMUM);
                    wake = Some(wake.map_or(next, |soonest| soonest.min(next)));
                }
            }
            let mut deadline_passed = false;
            for pane in window.panes.values_mut() {
                deadline_passed |= pane::elapsed(&mut pane.flash_until, now);
                deadline_passed |= pane::elapsed(&mut pane.marks.due, now);
                deadline_passed |= pane.synchronized.gives_up(now);
                let deadlines = [pane.flash_until, pane.marks.due, pane.synchronized.deadline()];
                wake = wake.into_iter().chain(deadlines.into_iter().flatten()).min();
            }
            if deadline_passed {
                window.window.request_redraw();
            }
            if window.animating() {
                if pane::takes_turn(&mut window.next_animation_frame, now, ACTIVITY_FRAME) {
                    window.animation_phase = (self.started.elapsed().as_secs_f32() / 1.2).fract();
                    window.window.request_redraw();
                }
                wake = wake.into_iter().chain(window.next_animation_frame).min();
            }
        }
        for window in self.windows.values_mut() {
            let padding = window.padding();
            let Some(pane) = window.captured.and_then(|pane| window.panes.get_mut(&pane)) else { continue };
            let scheduled = pane.mouse.next_scroll;
            let next = pane.scroll_selection(window.cursor.x, window.cursor.y, padding, now);
            if next.is_some() && next != scheduled {
                window.window.request_redraw();
            }
            wake = wake.into_iter().chain(next).min();
        }
        if progress_expired {
            self.update_dock_progress();
        }
        if now >= self.access_due {
            let dirty: Vec<WindowId> = self.windows.iter().filter(|(_, window)| window.access_dirty).map(|(id, _)| *id).collect();
            if !dirty.is_empty() {
                for id in dirty {
                    self.push_access(id);
                }
                self.access_due = now + ACCESS_INTERVAL;
            }
        } else if self.windows.values().any(|window| window.access_dirty) {
            wake = Some(wake.map_or(self.access_due, |soonest| soonest.min(self.access_due)));
        }
        let mut blinking = false;
        let stale = now.saturating_duration_since(self.next_blink) > BLINK_INTERVAL;
        let blink_due = now >= self.next_blink && !stale;
        for window in self.windows.values_mut() {
            for pane in window.panes.values_mut() {
                match pane.pending_command.as_ref().map(|(_, deadline)| *deadline) {
                    Some(deadline) if deadline <= now => pane.send_pending_command(),
                    Some(deadline) => wake = Some(wake.map_or(deadline, |soonest| soonest.min(deadline))),
                    None => {}
                }
            }
            if window.focused && window.focused_pane().is_some_and(|pane| pane.cursor_blinks) {
                if now.saturating_duration_since(window.blink_since) < BLINK_TIMEOUT {
                    blinking = true;
                    if blink_due {
                        window.blink_visible = !window.blink_visible;
                        window.window.request_redraw();
                    }
                } else if !window.blink_visible {
                    window.blink_visible = true;
                    window.window.request_redraw();
                }
            }
        }
        if blinking {
            if blink_due || stale {
                self.next_blink = now + BLINK_INTERVAL;
            }
            wake = Some(wake.map_or(self.next_blink, |soonest| soonest.min(self.next_blink)));
        }
        event_loop.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_dropped_paths() {
        use crate::shell::ShellKind;
        assert_eq!(shell_escape("/tmp/file.txt", ShellKind::Zsh).as_deref(), Some("/tmp/file.txt"));
        assert_eq!(shell_escape("/tmp/my file", ShellKind::Bash).as_deref(), Some("'/tmp/my file'"));
        assert_eq!(shell_escape("/tmp/it's", ShellKind::Zsh).as_deref(), Some("'/tmp/it'\\''s'"));
        assert_eq!(shell_escape("/tmp/it's a\\", ShellKind::Fish).as_deref(), Some("'/tmp/it\\'s a\\\\'"));
        assert_eq!(
            shell_escape(r"C:\Users\me\$(calc) it's.txt", ShellKind::PowerShell).as_deref(),
            Some(r"'C:\Users\me\$(calc) it''s.txt'")
        );
        assert_eq!(shell_escape("C:\\x\u{2019}y", ShellKind::PowerShell).as_deref(), Some("'C:\\x\u{2019}\u{2019}y'"));
        assert_eq!(shell_escape(r"C:\Users\me\notes.txt", ShellKind::PowerShell).as_deref(), Some(r"C:\Users\me\notes.txt"));
        assert_eq!(shell_escape(r"C:\My Files\a&b.txt", ShellKind::Cmd).as_deref(), Some(r#""C:\My Files\a&b.txt""#));
        assert_eq!(shell_escape(r"C:\%PATH%\a.txt", ShellKind::Cmd), None);
    }

    #[test]
    fn utf8_mouse_motion_without_a_button_is_reported_as_no_button() {
        let mode = Mode::default();
        let short = report_without_button(b"\x1b[M@!!", mode);
        assert_eq!(short, b"\x1b[MC!!");
        let wide = report_without_button("\x1b[M@\u{84}!".as_bytes(), mode);
        assert_eq!(wide[3], b'C');
        assert_eq!(&wide[4..], "\u{84}!".as_bytes());
    }

    #[test]
    fn random_tokens_use_the_menu_alphabet() {
        let token = random_text(8);
        assert_eq!(token.len(), 8);
        assert!(token.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()));
    }
}
