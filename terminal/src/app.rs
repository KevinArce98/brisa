use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alacritty_terminal::event::Event as TermEvent;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::vte::ansi::{ClearMode, Handler};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition};
use winit::event::{ElementState, Ime, KeyEvent, Modifiers, MouseButton as WinitButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::window::{CursorIcon, Theme as WindowTheme, UserAttentionType, Window, WindowId, WindowLevel};

use crate::blocks;
use crate::config::{Config, QuickPosition};
use crate::frame::{self, CellMetrics, FrameInput};
use crate::input::{self, Action, Chord, MouseButton};
use crate::layout::{Axis, PaneId};
use crate::menu::{self, Menu, MenuOutcome};
use crate::menus;
use crate::notify;
use crate::palette::{self, Command, Item, Outcome as PaletteOutcome, Palette, Toggle};
use crate::pane::{self, Pane};
use crate::render::{Fonts, Gpu, Layer, PaneDraw, Scene, WindowRenderer};
use crate::search::Search;
use crate::session::{self, LayoutNode, Restored, SessionWindow};
use crate::settings::{self, SettingsWindow};
use crate::form;
use crate::shell::EditorRequest;
use crate::shell_stream::{Request, ShellEvent, is_failure};
use crate::sources;
use crate::tabbar::{self, TabHit};
use crate::terminal::{Session, UpdateEvent, UserEvent};
use crate::update::{self, Release, Staged};
use crate::titlebar;
use crate::keymap::{self, KeyAction, Keymap};
use crate::links::{self, Target};
use crate::opener;
use crate::popup::{Entry, Popup, PopupKey, PopupOutcome};
use crate::quick;
use crate::window::{self, Banner, BannerButton, BrisaWindow, Closing, Dialog, DialogPurpose, LinkHover, PopupCommand, Tab};

const BLINK_INTERVAL: Duration = Duration::from_millis(530);
const BLINK_TIMEOUT: Duration = Duration::from_secs(15);
const MULTI_CLICK: Duration = Duration::from_millis(400);
const PROMPT_WAIT: Duration = Duration::from_secs(3);
const RESIZE_STEP: f32 = 0.05;
const SESSION_DELAY: Duration = Duration::from_secs(2);
const PROGRESS_TIMEOUT: Duration = Duration::from_secs(15);
const ACTIVITY_FRAME: Duration = Duration::from_millis(120);
const BELL_FLASH: Duration = Duration::from_millis(150);
const ACCESS_INTERVAL: Duration = Duration::from_millis(500);

fn hex_id() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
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

fn shell_escape(path: &str) -> String {
    if path.chars().all(|character| character.is_ascii_alphanumeric() || "/._-+,:@%".contains(character)) {
        return path.to_string();
    }
    if cfg!(windows) {
        return format!("\"{path}\"");
    }
    format!("'{}'", path.replace('\'', "'\\''"))
}

fn report_without_button(report: &[u8], mode: TermMode) -> Vec<u8> {
    if mode.contains(TermMode::SGR_MOUSE) {
        let text = String::from_utf8_lossy(report);
        if let Some(rest) = text.strip_prefix("\x1b[<") {
            if let Some((_, tail)) = rest.split_once(';') {
                return format!("\x1b[<35;{tail}").into_bytes();
            }
        }
        report.to_vec()
    } else {
        let mut bytes = report.to_vec();
        if bytes.len() == 6 {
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
    token: String,
    next_pane: PaneId,
    notifications_ready: bool,
    last_notification: Option<Instant>,
    update: UpdateStatus,
    banner_hidden: bool,
    relaunch: bool,
    memory: update::Memory,
    session_due: Option<Instant>,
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
    confirming: Vec<String>,
    dock_shown: Option<crate::shell_stream::Progress>,
    dock_owner: Option<WindowId>,
}

impl App {
    pub fn new(config: Config, proxy: EventLoopProxy<UserEvent>) -> Self {
        let fonts = Fonts::new(&config.font_family);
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
            token: random_text(32),
            next_pane: 1,
            notifications_ready: false,
            last_notification: None,
            update: UpdateStatus::Idle,
            banner_hidden: false,
            relaunch: false,
            memory: update::Memory::load(),
            session_due: None,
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
            confirming: Vec::new(),
            dock_shown: None,
            dock_owner: None,
        }
    }

    fn spanish(&self) -> bool {
        self.config.resolved_language() == "es"
    }

    fn open_window(&mut self, event_loop: &ActiveEventLoop, directory: Option<PathBuf>, command: Option<String>) {
        let size = LogicalSize::new(920.0, 580.0);
        let centered = event_loop.primary_monitor().map(|monitor| {
            let scale = monitor.scale_factor();
            let origin = monitor.position().to_logical::<f64>(scale);
            let area = monitor.size().to_logical::<f64>(scale);
            LogicalPosition::new(origin.x + ((area.width - size.width) / 2.0).max(0.0), origin.y + ((area.height - size.height) / 2.0).max(0.0))
        });
        let Some(id) = self.create_window(event_loop, Some((size, centered)), self.config.font_size) else { return };
        if self.new_tab(id, directory, command).is_none() {
            self.windows.remove(&id);
            if self.windows.is_empty() {
                event_loop.exit();
            }
        }
    }

    fn create_window(&mut self, event_loop: &ActiveEventLoop, geometry: Option<Geometry>, font_size: f32) -> Option<WindowId> {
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
                return None;
            }
        };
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
                menu_geometry: None,
                logical_padding: self.config.padding,
                always_show_tab_bar: self.config.always_show_tab_bar,
                titlebar: 0.0,
                palette: None,
                palette_geometry: None,
                spanish: self.spanish(),
                banner_buttons: Vec::new(),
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

    fn spawn_pane(&mut self, window_id: WindowId, directory: Option<PathBuf>, command: Option<String>) -> Option<PaneId> {
        self.spawn_pane_with(window_id, directory, command, None, None)
    }

    fn spawn_pane_with(
        &mut self,
        window_id: WindowId,
        directory: Option<PathBuf>,
        command: Option<String>,
        initial_text: Option<String>,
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
            &self.token,
            initial_text.as_deref(),
        ) {
            Ok(session) => {
                let pending = command.map(|command| (command, Instant::now() + PROMPT_WAIT));
                window.panes.insert(id, Pane::new(id, session, directory, pending, cell, font_size, font_override));
                self.owners.insert(id, window_id);
                Some(id)
            }
            Err(error) => {
                eprintln!("brisa: cannot start the shell: {error}");
                None
            }
        }
    }

    fn new_tab(&mut self, window_id: WindowId, directory: Option<PathBuf>, command: Option<String>) -> Option<PaneId> {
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

    fn refresh_tab_look(&mut self, id: WindowId) {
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
        window.theme = theme;
        window.window.request_redraw();
        if family != window.font_family {
            window.font_family = family;
            window.renderer.clear_text();
        }
        self.apply_fonts(id);
    }

    fn set_tab_profile(&mut self, id: WindowId, index: usize, profile: Option<String>, manual: bool) {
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

    fn new_tab_with_profile(&mut self, id: WindowId, name: Option<String>) {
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

    fn auto_profile_tab(&mut self, window_id: WindowId, index: usize) {
        let focused = self.windows.get(&window_id).and_then(|window| window.tabs.get(index)).map(|tab| tab.focused);
        if let Some(pane_id) = focused {
            self.auto_profile(window_id, pane_id);
        }
    }

    fn auto_profile(&mut self, window_id: WindowId, pane_id: PaneId) {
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

    fn split(&mut self, window_id: WindowId, axis: Axis, directory: Option<PathBuf>, command: Option<String>) {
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
    }

    fn session_changed(&mut self) {
        if self.session_due.is_none() {
            self.session_due = Some(Instant::now() + SESSION_DELAY);
        }
    }

    fn session_window(&self, window: &BrisaWindow, with_text: bool) -> SessionWindow {
        let scale = window.window.scale_factor();
        let size = window.window.inner_size().to_logical::<f64>(scale);
        let position = window.window.outer_position().map(|position| position.to_logical::<f64>(scale)).unwrap_or_default();
        let screen_height = window
            .window
            .primary_monitor()
            .map(|monitor| monitor.size().to_logical::<f64>(monitor.scale_factor()).height)
            .unwrap_or(size.height + position.y);
        let frame = session::Frame {
            x: position.x,
            y: screen_height - position.y - size.height,
            width: size.width,
            height: size.height,
        };
        let tabs: Vec<LayoutNode> = window
            .tabs
            .iter()
            .map(|tab| {
                session::save_node(&tab.root, &mut |id| {
                    let pane = window.panes.get(&id);
                    let scrollback = pane.filter(|_| with_text).and_then(|pane| {
                        let text = session::screen_text(&pane.session.term.lock())?;
                        let id = hex_id();
                        session::write_scrollback(&id, &text);
                        Some(id)
                    });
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

    fn save_session(&mut self, with_text: bool) {
        self.session_due = None;
        if !self.config.restore_session {
            return;
        }
        let with_text = with_text && self.config.restore_scrollback;
        if with_text {
            session::clear_scrollback();
        }
        let windows = self
            .windows
            .values()
            .filter(|window| !window.tabs.is_empty() && !window.quick)
            .map(|window| self.session_window(window, with_text))
            .collect();
        if let Err(error) = session::store(&session::Session { windows }) {
            eprintln!("brisa: cannot save the session: {error}");
        }
    }

    fn restore_tree(&mut self, window_id: WindowId, tree: Restored, spanish: bool) -> Option<crate::layout::Node> {
        match tree {
            Restored::Pane { directory, text, font_size } => {
                let text = text.filter(|_| self.config.restore_scrollback).map(|text| session::restored_text(&text, spanish));
                let font_override = font_size.filter(|size| *size != self.config.font_size);
                self.spawn_pane_with(window_id, directory, None, text, font_override).map(crate::layout::Node::Leaf)
            }
            Restored::Split { axis, ratio, first, second } => {
                let first = self.restore_tree(window_id, *first, spanish);
                let second = self.restore_tree(window_id, *second, spanish);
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

    fn restore_session(&mut self, event_loop: &ActiveEventLoop) -> bool {
        let Some(saved) = session::load() else { return false };
        let spanish = self.spanish();
        let monitors: Vec<(f64, f64, f64, f64)> = event_loop
            .available_monitors()
            .map(|monitor| {
                let scale = monitor.scale_factor();
                let position = monitor.position().to_logical::<f64>(scale);
                let size = monitor.size().to_logical::<f64>(scale);
                (position.x, position.y, size.width, size.height)
            })
            .collect();
        let screen_height = event_loop
            .primary_monitor()
            .map(|monitor| monitor.size().to_logical::<f64>(monitor.scale_factor()).height);
        let mut restored = false;
        for saved_window in saved.windows.iter().filter(|window| !window.tabs.is_empty()) {
            let geometry = session::parse_frame(&saved_window.frame).map(|frame| {
                let size = LogicalSize::new(frame.width.max(320.0), frame.height.max(200.0));
                let position = screen_height.map(|height| LogicalPosition::new(frame.x, height - frame.y - frame.height)).filter(
                    |position| {
                        monitors.iter().any(|(x, y, width, height)| {
                            position.x + 80.0 > *x && position.x < x + width - 80.0 && position.y >= *y - 40.0 && position.y < y + height - 80.0
                        })
                    },
                );
                (size, position)
            });
            let font_size = saved_window.tabs.iter().find_map(session::first_font_size).map(|size| size as f32).unwrap_or(self.config.font_size);
            let Some(id) = self.create_window(event_loop, geometry, font_size) else { continue };
            let pick = |list: &Option<Vec<Option<String>>>, index: usize| {
                list.as_ref().and_then(|list| list.get(index).cloned().flatten()).filter(|value| !value.is_empty())
            };
            for (index, node) in saved_window.tabs.iter().enumerate() {
                let Some(tree) = session::restore_node(node) else { continue };
                if let Some(root) = self.restore_tree(id, tree, spanish) {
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
        session::clear_scrollback();
        restored
    }

    fn start_update_check(&mut self, manual: bool) {
        if manual {
            self.update = UpdateStatus::Checking;
            self.banner_hidden = false;
        }
        let proxy = self.proxy.clone();
        let beta = self.config.wants_beta();
        std::thread::spawn(move || {
            let result = update::fetch_latest(beta);
            let _ = proxy.send_event(UserEvent::Update(UpdateEvent::Checked { result, manual }));
        });
        self.redraw_all();
    }

    fn start_install(&mut self, release: Release) {
        let Some(asset) = release.asset.clone() else { return };
        self.update = UpdateStatus::Downloading(release.clone(), 0.0);
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let work = std::env::temp_dir().join(format!("brisa-update-{}", hex_id()));
            let result = std::fs::create_dir_all(&work).map_err(|error| error.to_string()).and_then(|_| {
                let archive = work.join(update::asset_name(&release.version));
                let progress = proxy.clone();
                update::download(&asset, &archive, move |fraction| {
                    let _ = progress.send_event(UserEvent::Update(UpdateEvent::Progress(fraction)));
                })?;
                update::stage(&release, &archive, &work)
            });
            let _ = std::fs::remove_dir_all(&work);
            let _ = proxy.send_event(UserEvent::Update(UpdateEvent::Staged(result)));
        });
        self.redraw_all();
    }

    fn redraw_all(&self) {
        for window in self.windows.values() {
            window.window.request_redraw();
        }
    }

    fn update_event(&mut self, event: UpdateEvent) {
        let spanish = self.spanish();
        let pick = |es: String, en: String| if spanish { es } else { en };
        let current = update::current_version();
        match event {
            UpdateEvent::Checked { result, manual } => {
                if !manual {
                    self.memory.checked();
                    self.memory.store();
                }
                match result {
                    Ok(release) if update::is_newer(&release.version, current) => {
                        if manual || self.memory.skipped.as_deref() != Some(release.version.as_str()) {
                            self.update = UpdateStatus::Available(release);
                            self.banner_hidden = false;
                        }
                    }
                    Ok(_) if manual => {
                        self.update = UpdateStatus::Notice(pick(
                            format!("Brisa {current} es la última versión."),
                            format!("Brisa {current} is the latest version."),
                        ));
                    }
                    Err(_) if manual => {
                        self.update = UpdateStatus::Notice(pick(
                            "No se pudo consultar la última versión.".to_string(),
                            "Could not check the latest version.".to_string(),
                        ));
                    }
                    _ => {
                        if matches!(self.update, UpdateStatus::Checking) {
                            self.update = UpdateStatus::Idle;
                        }
                    }
                }
            }
            UpdateEvent::Progress(fraction) => {
                if let UpdateStatus::Downloading(_, progress) = &mut self.update {
                    *progress = fraction;
                }
            }
            UpdateEvent::Staged(result) => {
                let release = match &self.update {
                    UpdateStatus::Downloading(release, _) => release.clone(),
                    _ => return,
                };
                self.update = match result {
                    Ok(staged) => UpdateStatus::Ready(release, staged),
                    Err(error) => UpdateStatus::Notice(pick(
                        format!("No se pudo instalar Brisa {}: {error}", release.version),
                        format!("Could not install Brisa {}: {error}", release.version),
                    )),
                };
                self.banner_hidden = false;
            }
        }
        self.redraw_all();
    }

    fn banner(&self) -> Option<Banner> {
        if self.banner_hidden {
            return None;
        }
        let spanish = self.spanish();
        let pick = |es: &str, en: &str| if spanish { es.to_string() } else { en.to_string() };
        let close = (BannerButton::Close, "×".to_string());
        Some(match &self.update {
            UpdateStatus::Idle => return None,
            UpdateStatus::Checking => Banner { text: pick("Buscando actualizaciones…", "Checking for updates…"), buttons: vec![close] },
            UpdateStatus::Available(release) => {
                let install = release.asset.is_some() && update::can_install_in_place();
                let action = if install {
                    (BannerButton::Install, pick("Instalar", "Install"))
                } else {
                    (BannerButton::Download, pick("Descargar", "Download"))
                };
                let channel = if release.prerelease { " (beta)" } else { "" };
                Banner {
                    text: if spanish {
                        format!("Brisa {}{channel} está disponible", release.version)
                    } else {
                        format!("Brisa {}{channel} is available", release.version)
                    },
                    buttons: vec![action, (BannerButton::Skip, pick("Omitir", "Skip")), close],
                }
            }
            UpdateStatus::Downloading(release, fraction) => Banner {
                text: if spanish {
                    format!("Descargando Brisa {}… {:.0}%", release.version, fraction * 100.0)
                } else {
                    format!("Downloading Brisa {}… {:.0}%", release.version, fraction * 100.0)
                },
                buttons: vec![close],
            },
            UpdateStatus::Ready(release, _) => Banner {
                text: if spanish {
                    format!("Brisa {} está lista. Se instala al reiniciar.", release.version)
                } else {
                    format!("Brisa {} is ready. It installs when Brisa restarts.", release.version)
                },
                buttons: vec![(BannerButton::Restart, pick("Reiniciar ahora", "Restart Now")), close],
            },
            UpdateStatus::Notice(text) => Banner { text: text.clone(), buttons: vec![close] },
        })
    }

    fn banner_click(&mut self, event_loop: &ActiveEventLoop, button: BannerButton) {
        match button {
            BannerButton::Close => {
                self.banner_hidden = true;
                if matches!(self.update, UpdateStatus::Notice(_) | UpdateStatus::Checking) {
                    self.update = UpdateStatus::Idle;
                }
            }
            BannerButton::Skip => {
                if let UpdateStatus::Available(release) = &self.update {
                    self.memory.skipped = Some(release.version.clone());
                    self.memory.store();
                }
                self.update = UpdateStatus::Idle;
            }
            BannerButton::Download => {
                if let UpdateStatus::Available(release) = &self.update {
                    update::open_url(&release.page);
                }
                self.banner_hidden = true;
            }
            BannerButton::Install => {
                if let UpdateStatus::Available(release) = &self.update {
                    let release = release.clone();
                    self.start_install(release);
                }
            }
            BannerButton::Restart => {
                self.relaunch = true;
                event_loop.exit();
            }
        }
        self.redraw_all();
    }

    fn close_pane(&mut self, event_loop: &ActiveEventLoop, pane_id: PaneId) {
        self.session_changed();
        let Some(window_id) = self.owners.remove(&pane_id) else { return };
        let Some(window) = self.windows.get_mut(&window_id) else { return };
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
        window.relayout();
        window.update_title();
    }

    fn close_tab(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId, index: usize) {
        let panes = self
            .windows
            .get(&window_id)
            .and_then(|window| window.tabs.get(index))
            .map(|tab| tab.root.panes())
            .unwrap_or_default();
        for pane in panes {
            self.close_pane(event_loop, pane);
        }
    }

    fn close_window(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId) {
        self.session_changed();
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

    fn select_tab(&mut self, window_id: WindowId, index: usize) {
        self.session_changed();
        let Some(window) = self.windows.get_mut(&window_id) else { return };
        if index >= window.tabs.len() {
            return;
        }
        window.active = index;
        window.renaming = None;
        window.reveal_tab(index);
        for id in window.tabs[index].root.panes() {
            if let Some(pane) = window.panes.get_mut(&id) {
                pane.bell = false;
                pane.failed_unseen = false;
            }
        }
        window.relayout();
        window.update_title();
        self.refresh_tab_look(window_id);
    }

    fn focus_pane(&mut self, window_id: WindowId, pane_id: PaneId) {
        let Some(window) = self.windows.get_mut(&window_id) else { return };
        let Some(tab) = window.active_tab_mut() else { return };
        if !tab.root.panes().contains(&pane_id) || tab.focused == pane_id {
            return;
        }
        tab.focused = pane_id;
        if let Some(pane) = window.panes.get_mut(&pane_id) {
            pane.bell = false;
        }
        window.wake_cursor();
        window.update_title();
        window.window.request_redraw();
    }

    fn apply_fonts(&mut self, window_id: WindowId) {
        let Some(window) = self.windows.get(&window_id) else { return };
        let scale = window.scale();
        let family = window.font_family.clone();
        let sizes: Vec<(PaneId, f32)> = window
            .tabs
            .iter()
            .flat_map(|tab| {
                tab.root
                    .panes()
                    .into_iter()
                    .filter_map(|id| Some((id, window.panes.get(&id)?.font_override.or(tab.font_size).unwrap_or(self.config.font_size))))
                    .collect::<Vec<_>>()
            })
            .collect();
        self.fonts.family = family;
        let chrome = self.fonts.measure(self.config.font_size * scale);
        let cells: Vec<(PaneId, f32, CellMetrics)> = sizes.into_iter().map(|(id, size)| (id, size, self.fonts.measure(size * scale))).collect();
        let Some(window) = self.windows.get_mut(&window_id) else { return };
        window.refresh_titlebar();
        window.font_size = self.config.font_size;
        window.cell = chrome;
        for (id, size, cell) in cells {
            if let Some(pane) = window.panes.get_mut(&id) {
                pane.font_size = size;
                pane.cell = cell;
            }
        }
        window.relayout();
    }

    fn input_targets(window: &BrisaWindow) -> Vec<PaneId> {
        match window.active_tab() {
            Some(tab) if tab.broadcast => tab.root.panes(),
            Some(tab) => vec![tab.focused],
            None => Vec::new(),
        }
    }

    fn write_input(&mut self, window_id: WindowId, bytes: Vec<u8>) {
        let Some(window) = self.windows.get_mut(&window_id) else { return };
        for id in Self::input_targets(window) {
            if let Some(pane) = window.panes.get_mut(&id) {
                {
                    let mut term = pane.session.term.lock();
                    term.scroll_display(Scroll::Bottom);
                    term.selection = None;
                }
                pane.session.write(bytes.clone());
            }
        }
        window.window.request_redraw();
    }

    fn copy_text(&mut self, text: Option<String>) -> bool {
        match (text, self.clipboard.as_mut()) {
            (Some(text), Some(clipboard)) if !text.is_empty() => clipboard.set_text(text).is_ok(),
            _ => false,
        }
    }

    fn selection_text(&self, window_id: WindowId) -> Option<String> {
        let pane = self.windows.get(&window_id)?.focused_pane()?;
        pane.session.term.lock().selection_to_string()
    }

    fn paste(&mut self, window_id: WindowId, text: Option<String>) {
        let from_clipboard = text.is_none();
        let text = text.or_else(|| self.clipboard.as_mut().and_then(|clipboard| clipboard.get_text().ok()));
        let Some(text) = text.filter(|text| !text.is_empty()) else { return };
        let alternate = self
            .windows
            .get(&window_id)
            .and_then(BrisaWindow::focused_pane)
            .is_some_and(|pane| pane.session.term.lock().mode().contains(TermMode::ALT_SCREEN));
        if self.config.confirm_risky_paste && !alternate {
            let spanish = self.spanish();
            if let Some(risk) = crate::paste::assess(&text, spanish) {
                let pick = |es: &str, en: &str| if spanish { es.to_string() } else { en.to_string() };
                let dialog = Dialog {
                    title: pick("¿Pegar este texto?", "Paste this text?"),
                    message: risk.reasons,
                    preview: risk.preview,
                    buttons: vec![pick("Cancelar", "Cancel"), pick("Pegar", "Paste")],
                    default: 1,
                    cancel: 0,
                };
                self.show_dialog(window_id, dialog, DialogPurpose::Paste(text, from_clipboard));
                return;
            }
        }
        self.paste_now(window_id, text);
    }

    fn paste_now(&mut self, window_id: WindowId, text: String) {
        let Some(window) = self.windows.get_mut(&window_id) else { return };
        for id in Self::input_targets(window) {
            if let Some(pane) = window.panes.get_mut(&id) {
                let bracketed = {
                    let mut term = pane.session.term.lock();
                    term.selection = None;
                    term.scroll_display(Scroll::Bottom);
                    term.mode().contains(TermMode::BRACKETED_PASTE)
                };
                pane.session.write(input::paste_bytes(&text, bracketed));
            }
        }
    }

    fn perform(&mut self, event_loop: &ActiveEventLoop, id: WindowId, action: Action) {
        let directory = self.windows.get(&id).and_then(|window| window.focused_pane()?.directory.clone());
        match action {
            Action::Copy => {
                let text = self.selection_text(id);
                if !self.copy_text(text) {
                    if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane) {
                        pane.copy_editor_selection();
                    }
                }
            }
            Action::CopyOrInterrupt => {
                let text = self.selection_text(id);
                if self.copy_text(text) {
                    if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane) {
                        pane.session.term.lock().selection = None;
                    }
                } else {
                    self.write_input(id, b"\x03".to_vec());
                }
            }
            Action::Paste => self.paste(id, None),
            Action::SelectAll => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane) {
                    let mut term = pane.session.term.lock();
                    let grid = term.grid();
                    let start = Point::new(grid.topmost_line(), Column(0));
                    let end = Point::new(grid.bottommost_line(), grid.last_column());
                    let mut selection = Selection::new(SelectionType::Simple, start, Side::Left);
                    selection.update(end, Side::Right);
                    term.selection = Some(selection);
                }
            }
            Action::Clear => {
                if let Some(pane) = self.windows.get_mut(&id).and_then(BrisaWindow::focused_pane_mut) {
                    pane.shell.blocks.clear();
                    pane.shell.last_finished = None;
                    pane.failed_unseen = false;
                    let alternate = {
                        let mut term = pane.session.term.lock();
                        term.clear_screen(ClearMode::Saved);
                        term.selection = None;
                        term.mode().contains(TermMode::ALT_SCREEN)
                    };
                    if !alternate {
                        pane.session.write(&b"\x0c"[..]);
                    }
                }
            }
            Action::NewWindow => self.open_window(event_loop, directory, None),
            Action::NewTab => {
                let quick = self.windows.get(&id).is_some_and(|window| window.quick);
                let inherited = self
                    .windows
                    .get(&id)
                    .and_then(BrisaWindow::active_tab)
                    .filter(|tab| tab.profile_manual)
                    .and_then(|tab| tab.profile.clone());
                if quick {
                    self.open_window(event_loop, directory, None);
                } else if self.new_tab(id, directory, None).is_some() {
                    if let Some(index) = self.windows.get(&id).map(|window| window.active) {
                        if inherited.is_some() {
                            self.set_tab_profile(id, index, inherited, true);
                        } else {
                            self.auto_profile_tab(id, index);
                        }
                    }
                }
            }
            Action::SplitRight => self.split(id, Axis::Horizontal, None, None),
            Action::SplitDown => self.split(id, Axis::Vertical, None, None),
            Action::ClosePane => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_id) {
                    self.request_close(event_loop, id, Closing::Pane(pane));
                }
            }
            Action::CloseTab => {
                if let Some(active) = self.windows.get(&id).map(|window| window.active) {
                    self.request_close(event_loop, id, Closing::Tab(active));
                }
            }
            Action::NextPane | Action::PreviousPane => {
                let target = self.windows.get(&id).and_then(|window| {
                    let tab = window.active_tab()?;
                    let panes = tab.root.panes();
                    let index = panes.iter().position(|pane| *pane == tab.focused)?;
                    let step = if action == Action::NextPane { 1 } else { panes.len() - 1 };
                    Some(panes[(index + step) % panes.len()])
                });
                if let Some(target) = target {
                    self.focus_pane(id, target);
                }
            }
            Action::NextTab | Action::PreviousTab => {
                if let Some(count) = self.windows.get(&id).map(|window| window.tabs.len()).filter(|count| *count > 0) {
                    let active = self.windows.get(&id).map_or(0, |window| window.active);
                    let step = if action == Action::NextTab { 1 } else { count - 1 };
                    self.select_tab(id, (active + step) % count);
                }
            }
            Action::SelectTab(number) => {
                if let Some(count) = self.windows.get(&id).map(|window| window.tabs.len()).filter(|count| *count > 0) {
                    let index = if number == 9 { count - 1 } else { number - 1 };
                    self.select_tab(id, index);
                }
            }
            Action::FocusPane(direction) => {
                if let Some(target) = self.windows.get(&id).and_then(|window| window::neighbor(window, direction)) {
                    self.focus_pane(id, target);
                }
            }
            Action::ResizePane(direction) => {
                if let Some(window) = self.windows.get_mut(&id) {
                    if let Some(focused) = window.focused_id() {
                        if let Some(tab) = window.active_tab_mut() {
                            tab.root.resize(focused, direction, RESIZE_STEP);
                        }
                        window.relayout();
                    }
                }
            }
            Action::ZoomPane => {
                if let Some(window) = self.windows.get_mut(&id) {
                    if let Some(tab) = window.active_tab_mut() {
                        tab.zoomed = !tab.zoomed && tab.root.panes().len() > 1;
                    }
                    window.relayout();
                }
            }
            Action::ToggleBroadcast => {
                if let Some(window) = self.windows.get_mut(&id) {
                    if let Some(tab) = window.active_tab_mut() {
                        tab.broadcast = !tab.broadcast;
                    }
                    window.update_title();
                }
                self.refresh_menu_checks();
            }
            Action::CommandPalette => {
                let open = self.windows.get(&id).is_some_and(|window| window.palette.is_some());
                let items = if open { Vec::new() } else { self.palette_items(id) };
                if let Some(window) = self.windows.get_mut(&id) {
                    window.palette = if open { None } else { Some(Palette::new(items)) };
                }
            }
            Action::Find => {
                if let Some(pane) = self.windows.get_mut(&id).and_then(BrisaWindow::focused_pane_mut) {
                    match pane.search.as_mut() {
                        Some(search) => search.editing = true,
                        None => pane.search = Some(Search::new()),
                    }
                }
            }
            Action::FindNext | Action::FindPrevious => {
                if let Some(pane) = self.windows.get_mut(&id).and_then(BrisaWindow::focused_pane_mut) {
                    match pane.search.as_mut() {
                        Some(search) if search.has_regex() => {
                            let mut term = pane.session.term.lock();
                            search.step(&term, action == Action::FindPrevious);
                            if let Some(found) = search.current.clone() {
                                term.scroll_to_point(*found.start());
                            }
                        }
                        Some(search) => search.editing = true,
                        None => pane.search = Some(Search::new()),
                    }
                }
            }
            Action::CheckForUpdates => self.start_update_check(true),
            Action::Quit => {
                self.request_close(event_loop, id, Closing::Quit);
                return;
            }
            Action::FontBigger | Action::FontSmaller | Action::FontReset => {
                if let Some(pane) = self.windows.get_mut(&id).and_then(BrisaWindow::focused_pane_mut) {
                    let current = pane.font_size;
                    pane.font_override = match action {
                        Action::FontBigger => Some((current + 1.0).min(72.0)),
                        Action::FontSmaller => Some((current - 1.0).max(6.0)),
                        _ => None,
                    };
                }
                self.apply_fonts(id);
                self.session_changed();
            }
            Action::Settings => self.open_settings(event_loop),
            Action::ReloadConfig => self.reload_config(event_loop, true),
            Action::ToggleFullscreen => {
                if let Some(window) = self.windows.get(&id) {
                    let full = window.window.fullscreen().is_some();
                    window.window.set_fullscreen((!full).then_some(winit::window::Fullscreen::Borderless(None)));
                }
            }
            Action::ToggleSecureInput => {
                self.config.secure_keyboard_entry = !self.config.secure_keyboard_entry;
                let value = self.config.secure_keyboard_entry;
                if let Err(error) = self.store_config(|root| {
                    root.insert("secure_keyboard_entry".to_string(), value.into());
                }) {
                    eprintln!("brisa: cannot save secure_keyboard_entry: {error}");
                }
                self.update_secure_input();
                self.refresh_menu_checks();
            }
            Action::CopyLastCommand => {
                let text = self
                    .windows
                    .get(&id)
                    .and_then(BrisaWindow::focused_pane)
                    .and_then(|pane| pane.shell.last_command().map(str::to_string));
                self.copy_text(text);
            }
            Action::SelectLastOutput => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane) {
                    if let Some(block) = pane.shell.last_finished {
                        let pane_id = pane.id;
                        self.run_popup_command(event_loop, id, PopupCommand::SelectOutput(pane_id, block));
                    }
                }
            }
            Action::ImportTheme => self.import_theme(id),
            Action::About => {
                let spanish = self.spanish();
                let mut message: Vec<String> = vec![format!("{} {}", if spanish { "Versión" } else { "Version" }, update::current_version()), String::new()];
                message.extend(update::about_credits(spanish).lines().map(str::to_string));
                self.notice(id, if spanish { "Acerca de Brisa" } else { "About Brisa" }.to_string(), message);
            }
            Action::NewSshTab => {
                let hosts = sources::ssh_hosts();
                let spanish = self.spanish();
                if hosts.is_empty() {
                    let (title, detail) = if spanish {
                        ("No hay hosts en ~/.ssh/config", "Añade entradas Host a ~/.ssh/config para verlas aquí.")
                    } else {
                        ("No hosts in ~/.ssh/config", "Add Host entries to ~/.ssh/config to see them here.")
                    };
                    self.notice(id, title.to_string(), vec![detail.to_string()]);
                } else if let Some(window) = self.windows.get_mut(&id) {
                    let items = hosts
                        .into_iter()
                        .map(|host| Item { title: format!("SSH: {host}"), detail: "~/.ssh/config".to_string(), command: Command::Ssh(host) })
                        .collect();
                    window.popup = None;
                    window.palette = Some(Palette::new(items));
                }
            }
            Action::RenameTab => self.start_rename(id),
            Action::ToggleQuickTerminal => self.toggle_quick_terminal(event_loop),
            Action::ToggleTabPosition => {
                let side = !self.config.tabs_on_side();
                self.config.tab_position = if side { "side" } else { "top" }.to_string();
                let value = self.config.tab_position.clone();
                if let Err(error) = self.store_config(|root| {
                    root.insert("tab_position".to_string(), value.into());
                }) {
                    eprintln!("brisa: cannot save tab_position: {error}");
                }
                self.refresh_themes();
            }
            Action::ScrollPageUp | Action::ScrollPageDown | Action::ScrollTop | Action::ScrollBottom => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane) {
                    let scroll = match action {
                        Action::ScrollPageUp => Scroll::PageUp,
                        Action::ScrollPageDown => Scroll::PageDown,
                        Action::ScrollTop => Scroll::Top,
                        _ => Scroll::Bottom,
                    };
                    pane.session.term.lock().scroll_display(scroll);
                }
            }
            Action::PreviousPrompt | Action::NextPrompt => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane) {
                    let mut term = pane.session.term.lock();
                    match blocks::prompt_target(&term, action == Action::PreviousPrompt) {
                        Some(line) => {
                            let target = (-line.0).max(0);
                            let current = term.grid().display_offset() as i32;
                            term.scroll_display(Scroll::Delta(target - current));
                        }
                        None if action == Action::NextPrompt => term.scroll_display(Scroll::Bottom),
                        None => {}
                    }
                }
            }
            Action::CopyLastOutput => {
                let text = self.windows.get(&id).and_then(BrisaWindow::focused_pane).and_then(|pane| {
                    let block = pane.shell.last_finished?;
                    blocks::output_text(&pane.session.term.lock(), block)
                });
                if !self.copy_text(text) {
                    crate::secure::beep();
                }
            }
            Action::RerunLastCommand => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane) {
                    let clear = pane.session.kind.clear_line();
                    let fallback = match pane.session.kind {
                        crate::shell::ShellKind::Zsh => Some("fc -e -"),
                        crate::shell::ShellKind::Bash => Some("fc -s"),
                        _ => None,
                    };
                    match (pane.shell.at_prompt, pane.shell.last_command().or(fallback)) {
                        (true, Some(command)) => {
                            pane.session.term.lock().scroll_display(Scroll::Bottom);
                            pane.session.write(format!("{clear}{command}\r").into_bytes());
                        }
                        _ => crate::secure::beep(),
                    }
                }
            }
        }
        if let Some(window) = self.windows.get(&id) {
            window.window.request_redraw();
        }
    }

    fn keyboard(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: KeyEvent) {
        if event.state != ElementState::Pressed {
            return;
        }
        let Some(chord) = self.windows.get(&id).map(|window| Chord::from_modifiers(&window.modifiers)) else { return };
        let bound = input::key_name(&event)
            .and_then(|key| keymap::chord_of(&key, chord))
            .and_then(|name| self.keymap.lookup(&name).cloned());
        let Some(window) = self.windows.get_mut(&id) else { return };
        window.wake_cursor();
        let redraw = window.window.clone();

        if let Some((dialog, _)) = window.dialog.as_ref() {
            let choice = match &event.logical_key {
                Key::Named(NamedKey::Enter) => Some(dialog.default),
                Key::Named(NamedKey::Escape) => Some(dialog.cancel),
                _ => None,
            };
            if let Some(choice) = choice {
                self.dialog_choice(event_loop, id, choice);
            }
            return;
        }
        if window.popup.is_some() {
            let key = match &event.logical_key {
                Key::Named(NamedKey::ArrowUp) => Some(PopupKey::Up),
                Key::Named(NamedKey::ArrowDown) => Some(PopupKey::Down),
                Key::Named(NamedKey::ArrowLeft) => Some(PopupKey::Left),
                Key::Named(NamedKey::ArrowRight) => Some(PopupKey::Right),
                Key::Named(NamedKey::Enter | NamedKey::Space) => Some(PopupKey::Enter),
                Key::Named(NamedKey::Escape) => Some(PopupKey::Escape),
                _ => None,
            };
            let outcome = match (key, window.popup.as_mut()) {
                (Some(key), Some(popup)) => popup.handle(key),
                _ => PopupOutcome::Handled,
            };
            redraw.request_redraw();
            match outcome {
                PopupOutcome::Handled => {}
                PopupOutcome::Close => window.popup = None,
                PopupOutcome::Run(command) => {
                    window.popup = None;
                    self.run_popup_command(event_loop, id, command);
                }
            }
            return;
        }
        if let Some(rename) = window.renaming.as_mut() {
            redraw.request_redraw();
            match &event.logical_key {
                Key::Named(NamedKey::Enter) => self.finish_rename(id, true),
                Key::Named(NamedKey::Escape) => self.finish_rename(id, false),
                Key::Named(NamedKey::Backspace) => rename.backspace(),
                Key::Named(NamedKey::Space) => rename.type_text(" "),
                Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight | NamedKey::End | NamedKey::Home) => rename.selected = false,
                Key::Named(_) => {}
                _ if chord.primary || chord.ctrl => {
                    let action = match &bound {
                        Some(KeyAction::App(action)) => Some(action.clone()),
                        _ => None,
                    };
                    if action == Some(Action::Paste) {
                        let pasted = self.clipboard.as_mut().and_then(|clipboard| clipboard.get_text().ok()).unwrap_or_default();
                        if let Some(rename) = self.windows.get_mut(&id).and_then(|window| window.renaming.as_mut()) {
                            rename.type_text(&pasted);
                        }
                    } else if action == Some(Action::SelectAll) {
                        rename.selected = true;
                    }
                }
                _ => {
                    if let Some(typed) = input::text_of(&event) {
                        rename.type_text(&typed);
                    }
                }
            }
            return;
        }

        if window.palette.is_some() {
            redraw.request_redraw();
            if let Some(key) = input::palette_key(&event, chord) {
                let outcome = window.palette.as_mut().map_or(PaletteOutcome::Close, |palette| palette.handle(key));
                match outcome {
                    PaletteOutcome::Handled => {}
                    PaletteOutcome::Close => window.palette = None,
                    PaletteOutcome::Run(command) => {
                        window.palette = None;
                        self.run_palette_command(event_loop, id, command);
                    }
                }
                return;
            }
            if bound.is_none() {
                return;
            }
            window.palette = None;
            if bound == Some(KeyAction::App(Action::CommandPalette)) {
                return;
            }
        }

        if let Some(pane) = window.focused_pane_mut() {
            if let Some(search) = pane.search.as_mut().filter(|search| search.editing) {
                if !chord.primary && !(chord.ctrl && chord.shift) {
                    redraw.request_redraw();
                    let mut term = pane.session.term.lock();
                    match &event.logical_key {
                        Key::Named(NamedKey::Escape) => {
                            drop(term);
                            pane.search = None;
                            return;
                        }
                        Key::Named(NamedKey::Enter) => search.step(&term, !chord.shift),
                        Key::Named(NamedKey::Backspace) => {
                            let mut query = search.query.clone();
                            query.pop();
                            search.set_query(&term, query);
                        }
                        Key::Named(NamedKey::Space) => {
                            let query = format!("{} ", search.query);
                            search.set_query(&term, query);
                        }
                        Key::Named(_) => return,
                        _ => match input::text_of(&event).filter(|_| !chord.ctrl) {
                            Some(text) => {
                                let query = format!("{}{text}", search.query);
                                search.set_query(&term, query);
                            }
                            None => return,
                        },
                    }
                    if let Some(found) = search.current.clone() {
                        term.scroll_to_point(*found.start());
                    }
                    return;
                }
            }
            if pane.menu.is_some() {
                let Some(key) = input::menu_key(&event, chord) else { return };
                let outcome = pane.menu.as_mut().map_or(MenuOutcome::Cancel, |menu| menu.handle(key));
                redraw.request_redraw();
                match &outcome {
                    MenuOutcome::Handled => return,
                    MenuOutcome::Accept { drill, .. } => {
                        if let Some(answer) = outcome.answer() {
                            pane.answer_menu(&answer, *drill);
                        }
                        return;
                    }
                    MenuOutcome::Cancel => {
                        pane.answer_menu("x", false);
                        return;
                    }
                    MenuOutcome::CancelAndForward => pane.answer_menu("x", false),
                }
            }
        }

        if let Some(bound) = bound {
            self.run_key_action(event_loop, id, bound);
            return;
        }
        let completion_menu = self.config.completion_menu;
        let option_as_meta = self.config.option_as_meta;
        let Some(window) = self.windows.get_mut(&id) else { return };
        if window.ime_composing {
            return;
        }
        let broadcast = window.active_tab().is_some_and(|tab| tab.broadcast);
        let meta = input::alt_is_meta(&window.modifiers, option_as_meta);
        let Some(pane) = window.focused_pane_mut() else { return };
        let tab_key = matches!(event.logical_key, Key::Named(NamedKey::Tab)) && chord == Chord::default();
        if tab_key && completion_menu && !broadcast && pane.menu.is_none() && pane.request_menu(EditorRequest::CompletionMenu, random_text(8)) {
            return;
        }
        let history_key =
            input::key_name(&event) == Some(input::KeyName::Char("r".to_string())) && chord == Chord { ctrl: true, ..Chord::default() };
        if history_key && !broadcast && pane.menu.is_none() && pane.request_menu(EditorRequest::HistoryMenu, random_text(8)) {
            return;
        }
        let accept_key = matches!(event.logical_key, Key::Named(NamedKey::ArrowRight | NamedKey::End)) && chord == Chord::default();
        if accept_key && !broadcast {
            let history = self.suggestion_history.as_ref().filter(|(file, _)| *file == pane.shell.history_file);
            if let Some((_, _, rest)) = history.and_then(|(_, history)| pane.suggestion(history)) {
                pane.session.write(rest.into_bytes());
                return;
            }
        }
        let mode = *pane.session.term.lock().mode();
        if let Some(bytes) = input::encode_key(&event, chord, meta, mode) {
            self.write_input(id, bytes);
        }
    }

    fn tab_bar_click(&mut self, event_loop: &ActiveEventLoop, id: WindowId, button: WinitButton, hit: TabHit) {
        match (button, hit) {
            (WinitButton::Left, TabHit::Tab(index)) => {
                if let Some(window) = self.windows.get_mut(&id) {
                    let start = (window.cursor.x as f32, window.cursor.y as f32);
                    window.tab_drag = Some(window::TabDrag { index, start, moving: false });
                }
                let now = Instant::now();
                let repeated = self.windows.get(&id).and_then(|window| window.tab_click).is_some_and(|(time, last)| {
                    last == index && now.duration_since(time) < MULTI_CLICK
                });
                if let Some(window) = self.windows.get_mut(&id) {
                    window.tab_click = (!repeated).then_some((now, index));
                }
                self.select_tab(id, index);
                if repeated {
                    self.start_rename(id);
                }
            }
            (WinitButton::Left, TabHit::Empty) => {
                if let Some(window) = self.windows.get(&id) {
                    let _ = window.window.drag_window();
                }
            }
            (WinitButton::Right, TabHit::Tab(index) | TabHit::Close(index)) => {
                let entries = self.tab_menu(id, index);
                self.open_popup(id, entries);
            }
            (WinitButton::Left, TabHit::Close(index)) => self.request_close(event_loop, id, Closing::Tab(index)),
            (WinitButton::Middle, TabHit::Tab(index) | TabHit::Close(index)) => self.request_close(event_loop, id, Closing::Tab(index)),
            (WinitButton::Left, TabHit::NewTab) => self.perform(event_loop, id, Action::NewTab),
            (WinitButton::Left, TabHit::Menu) => self.open_window_menu(id),
            _ => {}
        }
    }

    fn menu_click(window: &mut BrisaWindow, x: f32, y: f32) -> bool {
        let Some(geometry) = window.menu_geometry.as_ref() else { return false };
        let inside = geometry.rect.contains(x, y);
        let row = ((y - geometry.first_row_y) / window.cell.height).floor();
        let row = (row >= 0.0 && (row as usize) < geometry.rows).then_some(row as usize);
        let pane_id = geometry.pane;
        let Some(pane) = window.panes.get_mut(&pane_id) else { return false };
        let outcome = match (inside, row) {
            (true, Some(row)) => pane.menu.as_mut().and_then(|menu| menu.select_visible_row(row)),
            (true, None) => None,
            (false, _) => Some(MenuOutcome::Cancel),
        };
        if let Some(answer) = outcome.as_ref().and_then(MenuOutcome::answer) {
            pane.answer_menu(&answer, false);
        }
        window.window.request_redraw();
        inside
    }

    fn mouse_button(&mut self, event_loop: &ActiveEventLoop, id: WindowId, state: ElementState, button: WinitButton) {
        let pressed = state == ElementState::Pressed;
        let Some(window) = self.windows.get_mut(&id) else { return };
        let (x, y) = (window.cursor.x as f32, window.cursor.y as f32);
        if window.dialog.is_some() {
            if pressed {
                let choice = window.dialog_buttons.iter().find(|(area, _)| area.contains(x, y)).map(|(_, index)| *index);
                if let Some(choice) = choice {
                    self.dialog_choice(event_loop, id, choice);
                }
            }
            return;
        }
        if window.popup.is_some() {
            if !pressed {
                return;
            }
            let hit = window.popup_geometry.as_ref().map(|geometry| (window::popup_contains(geometry, x, y), window::popup_hit(geometry, x, y)));
            window.window.request_redraw();
            match hit {
                Some((_, Some((depth, index, swatch)))) => {
                    let outcome = window.popup.as_mut().map(|popup| popup.press(depth, index, swatch));
                    if let Some(PopupOutcome::Run(command)) = outcome {
                        window.popup = None;
                        self.run_popup_command(event_loop, id, command);
                    }
                }
                Some((true, None)) => {}
                _ => window.popup = None,
            }
            return;
        }
        if pressed && window.renaming.is_some() {
            let editing_slot = window.renaming.as_ref().and_then(|rename| window.tab_bar()?.tabs.get(rename.index).map(|slot| slot.rect));
            if editing_slot.is_some_and(|slot| slot.contains(x, y)) {
                return;
            }
            self.finish_rename(id, true);
        }
        let Some(window) = self.windows.get_mut(&id) else { return };
        if !pressed && window.tab_drag.take().is_some_and(|drag| drag.moving) {
            self.session_changed();
            return;
        }
        if !pressed && window.resizing_sidebar {
            window.resizing_sidebar = false;
            let width = window.sidebar_points;
            self.config.tab_sidebar_width = width;
            if let Err(error) = self.store_config(|root| {
                root.insert("tab_sidebar_width".to_string(), serde_json::json!(width));
            }) {
                eprintln!("brisa: cannot save tab_sidebar_width: {error}");
            }
            self.refresh_themes();
            return;
        }
        if !pressed {
            if let Some((start_x, start_y, link)) = window.link_press.take() {
                let moved = (x - start_x).hypot(y - start_y);
                if moved < 3.0 * window.scale() {
                    self.open_target(id, link.target);
                }
                return;
            }
        }
        if pressed && button == WinitButton::Left {
            if let Some(hit) = window.banner_buttons.iter().find(|(area, _)| area.contains(x, y)).map(|(_, hit)| *hit) {
                self.banner_click(event_loop, hit);
                return;
            }
        }
        let chord = Chord::from_modifiers(&window.modifiers);

        if pressed && window.palette.is_some() {
            let command = window.palette_geometry.as_ref().and_then(|geometry| {
                if !geometry.rect.contains(x, y) {
                    return None;
                }
                let row = ((y - geometry.first_row_y) / geometry.row_height).floor();
                (row >= 0.0 && (row as usize) < geometry.rows).then_some(row as usize)
            });
            let inside = window.palette_geometry.as_ref().is_some_and(|geometry| geometry.rect.contains(x, y));
            let command = command.and_then(|row| window.palette.as_ref()?.run_visible_row(row));
            if !inside || command.is_some() {
                window.palette = None;
            }
            window.window.request_redraw();
            if let Some(command) = command {
                self.run_palette_command(event_loop, id, command);
            }
            return;
        }
        if pressed {
            if let Some(bar) = window.tab_bar() {
                if window.tabs_on_side && button == WinitButton::Left && tabbar::sidebar_handle(&bar, window.scale()).contains(x, y) {
                    window.resizing_sidebar = true;
                    return;
                }
            }
            if let Some(hit) = window.tab_bar().and_then(|bar| tabbar::hit(&bar, x, y)) {
                self.tab_bar_click(event_loop, id, button, hit);
                return;
            }
            if button == WinitButton::Left {
                if let Some(divider) = window.divider_at(x, y) {
                    window.dragging = Some(divider);
                    return;
                }
            }
            if Self::menu_click(window, x, y) {
                return;
            }
            let Some(pane_id) = window.pane_at(x, y) else { return };
            if button == WinitButton::Left && Self::link_chord(chord) {
                if let Some(link) = Self::link_at(window, x, y) {
                    window.link_press = Some((x, y, link));
                    return;
                }
            }
            if button == WinitButton::Right {
                let reporting = window
                    .panes
                    .get(&pane_id)
                    .is_some_and(|pane| pane.session.term.lock().mode().intersects(TermMode::MOUSE_MODE));
                if !reporting || chord.shift {
                    self.focus_pane(id, pane_id);
                    let entries = self.pane_menu(id, pane_id);
                    self.open_popup(id, entries);
                    return;
                }
            }
            let was_focused = window.focused && window.focused_id() == Some(pane_id);
            let on_search_bar = window
                .panes
                .get(&pane_id)
                .filter(|pane| pane.search.is_some())
                .is_some_and(|pane| window::search_bar_rect(window, pane).contains(x, y));
            if let Some(search) = window.panes.get_mut(&pane_id).and_then(|pane| pane.search.as_mut()) {
                search.editing = on_search_bar;
            }
            if on_search_bar {
                self.focus_pane(id, pane_id);
                if let Some(window) = self.windows.get(&id) {
                    window.window.request_redraw();
                }
                return;
            }
            window.captured = Some(pane_id);
            self.focus_pane(id, pane_id);
            if let Some(pane) = self.windows.get_mut(&id).and_then(|window| window.panes.get_mut(&pane_id)) {
                pane.mouse.focused_on_press = was_focused;
            }
        } else if window.dragging.take().is_some() {
            return;
        }

        let copy_on_select = self.config.copy_on_select;
        let click_moves_cursor = self.config.click_moves_cursor;
        let Some(window) = self.windows.get_mut(&id) else { return };
        let Some(pane_id) = window.captured else { return };
        if !pressed {
            window.captured = None;
        }
        let padding = window.padding();
        let redraw = window.window.clone();
        let Some(pane) = window.panes.get_mut(&pane_id) else { return };
        let (line, column, side) = pane.cell_at(x as f64, y as f64, padding);
        let mode = *pane.session.term.lock().mode();
        let reporting = mode.intersects(TermMode::MOUSE_MODE) && !chord.shift;
        let mapped = match button {
            WinitButton::Left => Some(MouseButton::Left),
            WinitButton::Middle => Some(MouseButton::Middle),
            WinitButton::Right => Some(MouseButton::Right),
            _ => None,
        };
        if reporting {
            if let Some(mapped) = mapped {
                pane.mouse.reported_button = pressed.then_some(mapped);
                if let Some(bytes) = input::mouse_report(mapped, pressed, false, column, line, chord, mode) {
                    pane.session.write(bytes);
                }
            }
            return;
        }
        if mapped != Some(MouseButton::Left) {
            return;
        }
        redraw.request_redraw();

        if pressed {
            let has_selection = pane.session.term.lock().selection.as_ref().is_some_and(|selection| !selection.is_empty());
            if chord.shift {
                if (pane.region_active || !has_selection) && pane.shell_edit('e', (line, column), (line, column)) {
                    return;
                }
                let mut term = pane.session.term.lock();
                let point = Point::new(Line(line as i32 - term.grid().display_offset() as i32), Column(column));
                if let Some(selection) = term.selection.as_mut() {
                    selection.update(point, side);
                }
                return;
            }
            let now = Instant::now();
            let repeated = pane.mouse.last_click.is_some_and(|(time, last_line, last_column)| {
                now.duration_since(time) < MULTI_CLICK && last_line == line && last_column == column
            });
            pane.mouse.clicks = if repeated { pane.mouse.clicks % 3 + 1 } else { 1 };
            pane.mouse.last_click = Some((now, line, column));
            pane.mouse.press = Some((line, column));
            pane.mouse.dragged = false;
            let kind = match pane.mouse.clicks {
                2 => SelectionType::Semantic,
                3 => SelectionType::Lines,
                _ => SelectionType::Simple,
            };
            let word = {
                let mut term = pane.session.term.lock();
                let offset = term.grid().display_offset() as i32;
                let point = Point::new(Line(line as i32 - offset), Column(column));
                term.selection = Some(Selection::new(kind, point, side));
                blocks::word_range(&term, line, column)
            };
            pane.mouse.selecting = true;
            match pane.mouse.clicks {
                2 => {
                    if let Some((row, first, end)) = word {
                        pane.shell_edit('r', (row, first), (row, end));
                    }
                }
                3 => {
                    pane.shell_edit('l', (line, column), (line, column));
                }
                _ => {}
            }
            return;
        }

        pane.mouse.selecting = false;
        let has_selection = {
            let mut term = pane.session.term.lock();
            if term.selection.as_ref().is_some_and(Selection::is_empty) {
                term.selection = None;
            }
            term.selection.is_some()
        };
        if let Some(start) = pane.mouse.press.take() {
            let plain = chord == Chord::default();
            if pane.mouse.dragged && plain && has_selection {
                let end = column + usize::from(side == Side::Right);
                pane.shell_edit('r', start, (line, end));
            } else if !pane.mouse.dragged
                && plain
                && pane.mouse.clicks == 1
                && click_moves_cursor
                && pane.mouse.focused_on_press
                && (!has_selection || pane.region_active)
            {
                pane.shell_edit('p', (line, column), (line, column));
            }
        }
        if copy_on_select && has_selection {
            let text = pane.session.term.lock().selection_to_string();
            self.copy_text(text);
        }
    }

    fn mouse_moved(&mut self, id: WindowId, position: PhysicalPosition<f64>) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        let was_in_bar = window.tab_bar().is_some_and(|bar| bar.rect.contains(window.cursor.x as f32, window.cursor.y as f32));
        window.cursor = position;
        let (x, y) = (position.x as f32, position.y as f32);
        if let Some(divider) = window.dragging.clone() {
            let ratio = match divider.axis {
                Axis::Horizontal => (x - divider.area.x) / divider.area.width.max(1.0),
                Axis::Vertical => (y - divider.area.y) / divider.area.height.max(1.0),
            };
            if let Some(tab) = window.active_tab_mut() {
                tab.root.set_ratio(&divider.path, ratio);
            }
            window.relayout();
            return;
        }
        if window.resizing_sidebar {
            window.sidebar_points = (x / window.scale()).clamp(140.0, 420.0).round();
            window.relayout();
            return;
        }
        if let Some(mut drag) = window.tab_drag {
            let threshold = 5.0 * window.scale();
            if !drag.moving && (x - drag.start.0).hypot(y - drag.start.1) > threshold {
                drag.moving = true;
                window.renaming = None;
            }
            if drag.moving {
                let along = |rect: &crate::layout::Rect| {
                    if window.tabs_on_side { (y, rect.y + rect.height / 2.0) } else { (x, rect.x + rect.width / 2.0) }
                };
                let target = window.tab_bar().and_then(|bar| {
                    let slots = bar.tabs;
                    let index = drag.index;
                    let shown = |slot: usize| (bar.first..bar.first + bar.visible).contains(&slot);
                    if index + 1 < slots.len() && shown(index + 1) {
                        let (pointer, middle) = along(&slots[index + 1].rect);
                        if pointer > middle {
                            return Some(index + 1);
                        }
                    }
                    if index > 0 && shown(index - 1) {
                        let (pointer, middle) = along(&slots[index - 1].rect);
                        if pointer < middle {
                            return Some(index - 1);
                        }
                    }
                    None
                });
                window.tab_drag = Some(drag);
                if let Some(target) = target {
                    if let Some(window) = self.windows.get_mut(&id) {
                        window.tab_drag = Some(window::TabDrag { index: target, ..drag });
                    }
                    self.move_tab(id, drag.index, target as isize - drag.index as isize);
                }
                return;
            }
            window.tab_drag = Some(drag);
        }
        if window.popup.is_some() || window.dialog.is_some() {
            let hit = window.popup_geometry.as_ref().and_then(|geometry| window::popup_hit(geometry, x, y));
            if let (Some(popup), Some((depth, index, swatch))) = (window.popup.as_mut(), hit) {
                popup.point(depth, index, swatch);
            }
            window.window.set_cursor(CursorIcon::Default);
            window.window.request_redraw();
            return;
        }
        let bar = window.tab_bar();
        let in_bar = bar.as_ref().is_some_and(|bar| bar.rect.contains(x, y));
        let on_handle =
            window.tabs_on_side && bar.as_ref().is_some_and(|bar| tabbar::sidebar_handle(bar, window.scale()).contains(x, y));
        let icon = match window.divider_at(x, y) {
            _ if on_handle => CursorIcon::ColResize,
            Some(divider) if divider.axis == Axis::Horizontal => CursorIcon::ColResize,
            Some(_) => CursorIcon::RowResize,
            None if in_bar => CursorIcon::Default,
            None if window.link.is_some() => CursorIcon::Pointer,
            None => CursorIcon::Text,
        };
        window.window.set_cursor(icon);
        if in_bar || was_in_bar {
            window.window.request_redraw();
        }
        if window.link.is_some() || Self::link_chord(Chord::from_modifiers(&window.modifiers)) {
            self.update_link_hover(id);
        }
        let Some(window) = self.windows.get_mut(&id) else { return };
        let Some(pane_id) = window.captured.or_else(|| window.pane_at(x, y)) else { return };
        let padding = window.padding();
        let chord = Chord::from_modifiers(&window.modifiers);
        let redraw = window.window.clone();
        let Some(pane) = window.panes.get_mut(&pane_id) else { return };
        let (line, column, side) = pane.cell_at(position.x, position.y, padding);
        if pane.mouse.selecting {
            if pane.mouse.press != Some((line, column)) {
                pane.mouse.dragged = true;
            }
            let mut term = pane.session.term.lock();
            let point = Point::new(Line(line as i32 - term.grid().display_offset() as i32), Column(column));
            if let Some(selection) = term.selection.as_mut() {
                selection.update(point, side);
            }
            redraw.request_redraw();
            return;
        }
        let mode = *pane.session.term.lock().mode();
        let motion_wanted = match pane.mouse.reported_button {
            Some(_) => mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION),
            None => mode.contains(TermMode::MOUSE_MOTION),
        };
        if motion_wanted && !chord.shift {
            let button = pane.mouse.reported_button.unwrap_or(MouseButton::Left);
            if let Some(mut bytes) = input::mouse_report(button, true, true, column, line, chord, mode) {
                if pane.mouse.reported_button.is_none() {
                    bytes = report_without_button(&bytes, mode);
                }
                pane.session.write(bytes);
            }
        }
    }

    fn mouse_wheel(&mut self, id: WindowId, delta: MouseScrollDelta) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        let (x, y) = (window.cursor.x as f32, window.cursor.y as f32);
        if let Some(bar) = window.tab_bar().filter(|bar| bar.rect.contains(x, y)) {
            let amount = match delta {
                MouseScrollDelta::LineDelta(horizontal, vertical) => if vertical.abs() >= horizontal.abs() { vertical } else { horizontal },
                MouseScrollDelta::PixelDelta(position) => (if position.y.abs() >= position.x.abs() { position.y } else { position.x } / 20.0) as f32,
            };
            let step = if amount > 0.0 { -1 } else if amount < 0.0 { 1 } else { 0 };
            let limit = window.tabs.len().saturating_sub(bar.visible);
            window.tab_first = (bar.first as isize + step).clamp(0, limit as isize) as usize;
            window.window.request_redraw();
            return;
        }
        let Some(pane_id) = window.pane_at(x, y) else { return };
        let padding = window.padding();
        let chord = Chord::from_modifiers(&window.modifiers);
        let redraw = window.window.clone();
        let Some(pane) = window.panes.get_mut(&pane_id) else { return };
        let cell = pane.cell;
        let lines = match delta {
            MouseScrollDelta::LineDelta(_, y) => y as f64 * 3.0,
            MouseScrollDelta::PixelDelta(position) => position.y / cell.height as f64,
        } + pane.mouse.scroll_remainder;
        let whole = lines.trunc() as i32;
        pane.mouse.scroll_remainder = lines.fract();
        if whole == 0 {
            return;
        }
        let mode = *pane.session.term.lock().mode();
        let (line, column, _) = pane.cell_at(x as f64, y as f64, padding);
        if mode.intersects(TermMode::MOUSE_MODE) && !chord.shift {
            let button = if whole > 0 { MouseButton::WheelUp } else { MouseButton::WheelDown };
            for _ in 0..whole.unsigned_abs() {
                if let Some(bytes) = input::mouse_report(button, true, false, column, line, chord, mode) {
                    pane.session.write(bytes);
                }
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) && !chord.shift {
            let key: &[u8] = match (whole > 0, mode.contains(TermMode::APP_CURSOR)) {
                (true, true) => b"\x1bOA",
                (true, false) => b"\x1b[A",
                (false, true) => b"\x1bOB",
                (false, false) => b"\x1b[B",
            };
            pane.session.write(key.repeat(whole.unsigned_abs() as usize));
        } else {
            pane.session.term.lock().scroll_display(Scroll::Delta(whole));
            redraw.request_redraw();
        }
    }

    fn redraw(&mut self, id: WindowId) {
        let banner = self.banner();
        let Some(gpu) = self.gpu.as_ref() else { return };
        let Some(window) = self.windows.get_mut(&id) else { return };
        let placements = window.placements();
        let focused_id = window.focused_id();
        let padding = window.padding();
        let scale = window.scale();
        let cell = window.cell;
        let theme = window.theme.clone();
        let window_focused = window.focused;
        let blink_visible = window.blink_visible;
        let cursor_blinks = self.config.cursor_blinks;
        let mut frames = Vec::with_capacity(placements.len());
        for (pane_id, rect) in &placements {
            let Some(pane) = window.panes.get_mut(pane_id) else { continue };
            pane.rect = *rect;
            let frame = {
                let term = pane.session.term.lock();
                let matches = pane.search.as_mut().map(|search| search.visible(&term)).unwrap_or_default();
                let current = pane.search.as_ref().and_then(|search| search.current.clone());
                frame::build(
                    &term,
                    &FrameInput {
                        theme: &theme,
                        cell: pane.cell,
                        origin: (rect.x, rect.y),
                        padding,
                        scale,
                        focused: window_focused && Some(*pane_id) == focused_id,
                        blink_visible,
                        shell: &pane.shell,
                        matches: &matches,
                        current_match: current.as_ref(),
                    },
                )
            };
            pane.cursor_blinks = frame.cursor_blinks && cursor_blinks;
            frames.push((*pane_id, *rect, frame));
        }
        let chrome = window::chrome(window);
        let mut overlay = Layer::default();
        window::dim_unfocused(window, &mut overlay);
        window::broadcast_border(window, &mut overlay);
        let now = Instant::now();
        for (pane_id, rect) in &placements {
            if let Some(pane) = window.panes.get_mut(pane_id) {
                match pane.flash_until {
                    Some(until) if until > now => {
                        overlay.rects.push(frame::Rect {
                            x: rect.x,
                            y: rect.y,
                            width: rect.width,
                            height: rect.height,
                            color: theme.foreground,
                            alpha: 0.14,
                            radius: 0.0,
                        });
                    }
                    Some(_) => pane.flash_until = None,
                    None => {}
                }
            }
        }
        let menu_geometry = focused_id.and_then(|focused| {
            let (_, _, frame) = frames.iter().find(|(pane_id, _, _)| *pane_id == focused)?;
            let pane = window.panes.get(&focused)?;
            window::menu_overlay(window, pane, pane.menu.as_ref()?, frame, &mut overlay)
        });
        window.menu_geometry = menu_geometry;
        let suggestion = focused_id.and_then(|focused| {
            let pane = window.panes.get(&focused).filter(|pane| pane.draws_suggestions())?;
            let file = pane.shell.history_file.clone();
            if self.suggestion_history.as_ref().is_none_or(|(loaded, _)| *loaded != file) {
                let history = file.as_deref().map(sources::history_from).unwrap_or_else(sources::history);
                self.suggestion_history = Some((file, history));
            }
            let (line, column, text) = pane.suggestion(&self.suggestion_history.as_ref()?.1)?;
            let (_, _, frame) = frames.iter().find(|(pane_id, _, _)| *pane_id == focused)?;
            let room = pane.session.size.columns.saturating_sub(column);
            Some((frame.text_origin, pane.cell, line, column, text.chars().take(room).collect::<String>(), room))
        });
        if let Some(((left, top), metrics, line, column, text, room)) = suggestion {
            overlay.labels.push(crate::render::Label {
                x: left + column as f32 * metrics.width,
                y: top + line as f32 * metrics.height,
                width: room as f32 * metrics.width,
                text,
                color: theme.foreground.mix(theme.background, 0.55),
                bold: false,
            });
        }
        for (pane_id, _) in &placements {
            if let Some(pane) = window.panes.get(pane_id) {
                window::search_bar(window, pane, Some(*pane_id) == focused_id, &mut overlay);
            }
        }
        if let Some(link) = window.link.clone() {
            if let Some((_, _, frame)) = frames.iter().find(|(pane_id, _, _)| *pane_id == link.pane) {
                let offset = window.panes.get(&link.pane).map_or(0, |pane| pane.session.term.lock().grid().display_offset() as i32);
                window::link_underline(window, &link, frame, offset, &mut overlay);
            }
        }
        window.banner_buttons = banner.as_ref().map(|banner| window::banner(window, banner, &mut overlay)).unwrap_or_default();
        window.palette_geometry =
            window.palette.as_ref().map(|palette| window::palette_overlay(window, palette, &mut overlay));
        let size = window.window.inner_size();
        let pointer = (window.cursor.x as f32, window.cursor.y as f32);
        window.popup_geometry = window.popup.as_ref().map(|popup| {
            let bounds = crate::layout::Rect::new(0.0, 0.0, size.width as f32, size.height as f32);
            window::popup_overlay(&window.theme, cell, scale, bounds, popup, pointer, &mut overlay)
        });
        window.dialog_buttons =
            window.dialog.as_ref().map(|(dialog, _)| window::dialog_overlay(window, dialog, &mut overlay)).unwrap_or_default();
        let window_family = window.font_family.clone();
        let BrisaWindow { renderer, panes, .. } = window;
        let scene = Scene {
            background: theme.background,
            panes: frames
                .iter()
                .filter_map(|(pane_id, rect, frame)| {
                    let pane = panes.get(pane_id)?;
                    Some(PaneDraw { id: *pane_id, cell: pane.cell, frame, clip: *rect, images: &pane.session.images })
                })
                .collect(),
            chrome,
            body: Layer::default(),
            overlay,
        };
        self.fonts.family = window_family;
        renderer.render(gpu, &mut self.fonts, &scene, cell);
    }

    fn type_text(&mut self, id: WindowId, text: String) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        window.window.request_redraw();
        if window.dialog.is_some() || window.popup.is_some() {
            return;
        }
        if let Some(rename) = window.renaming.as_mut() {
            rename.type_text(&text);
            return;
        }
        if let Some(palette) = window.palette.as_mut() {
            palette.handle(palette::Key::Text(text));
            return;
        }
        if let Some(pane) = window.focused_pane_mut() {
            if let Some(search) = pane.search.as_mut().filter(|search| search.editing) {
                let mut term = pane.session.term.lock();
                let query = format!("{}{text}", search.query);
                search.set_query(&term, query);
                if let Some(found) = search.current.clone() {
                    term.scroll_to_point(*found.start());
                }
                return;
            }
        }
        self.write_input(id, text.into_bytes());
    }

    fn palette_items(&self, id: WindowId) -> Vec<Item> {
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

    fn toggle_value(&self, toggle: Toggle) -> bool {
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

    fn refresh_themes(&mut self) {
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

    fn run_palette_command(&mut self, event_loop: &ActiveEventLoop, id: WindowId, command: Command) {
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
                    let options = crate::terminal::term_config(&self.config);
                    for window in self.windows.values() {
                        for pane in window.panes.values() {
                            pane.session.term.lock().set_options(options.clone());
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

    fn store_config(&mut self, update: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>)) -> std::io::Result<()> {
        let result = Config::save(update);
        self.config_stamp = Config::modified();
        result
    }

    fn update_secure_input(&mut self) {
        let active = self.windows.values().any(|window| window.focused)
            || self.settings.as_ref().is_some_and(|settings| settings.window.has_focus());
        self.secure_input.set(self.config.secure_keyboard_entry && active);
    }

    fn apply_theme(&mut self, theme: crate::config::Theme) {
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

    fn import_theme(&mut self, id: WindowId) {
        let title = if self.spanish() {
            "Elige temas de iTerm2 (.itermcolors), Ghostty, base16 (.yaml) o Brisa (.json)."
        } else {
            "Choose iTerm2 (.itermcolors), Ghostty, base16 (.yaml) or Brisa (.json) themes."
        };
        let mut dialog = rfd::AsyncFileDialog::new().set_title(title);
        if let Some(settings) = self.settings.as_ref().filter(|settings| settings.window.has_focus()) {
            dialog = dialog.set_parent(&*settings.window);
        } else if let Some(window) = self.windows.get(&id) {
            dialog = dialog.set_parent(&*window.window);
        }
        let picked = dialog.pick_files();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let paths = pollster::block_on(picked)
                .map(|files| files.iter().map(|file| file.path().to_path_buf()).collect())
                .unwrap_or_default();
            let _ = proxy.send_event(UserEvent::ThemeFiles(paths));
        });
    }

    fn imported_themes(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let mut last = None;
        let mut failures = Vec::new();
        for path in paths {
            match crate::themes::import(&path) {
                Ok(theme) => last = Some(theme),
                Err(error) => failures.push(format!("{}: {error}", path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default())),
            }
        }
        self.config.themes = crate::themes::all_themes();
        if let Some(theme) = last {
            self.apply_theme(theme);
        }
        if !failures.is_empty() {
            let spanish = self.spanish();
            let title = if spanish { "No se pudo importar el tema" } else { "Could not import the theme" }.to_string();
            let mut message = vec![if spanish {
                "El archivo no tiene fondo, texto y 16 colores ANSI en un formato reconocido."
            } else {
                "The file does not have a background, a foreground and 16 ANSI colors in a known format."
            }
            .to_string()];
            message.extend(failures.into_iter().take(4));
            if let Some(id) = self.windows.iter().find(|(_, window)| !window.quick).map(|(id, _)| *id) {
                self.notice(id, title, message);
            }
        }
    }

    fn reload_config(&mut self, event_loop: &ActiveEventLoop, manual: bool) {
        self.config_stamp = Config::modified();
        let spanish = self.spanish();
        let loaded = match Config::read() {
            Ok(config) => config,
            Err(_) => {
                if manual {
                    self.report_config_problems(Vec::new());
                }
                return;
            }
        };
        let (keymap, problems) = Keymap::from_json(loaded.keys.as_ref());
        let font_changed = loaded.font_family != self.config.font_family || loaded.font_size != self.config.font_size;
        let terminal_changed = loaded.scrollback != self.config.scrollback
            || loaded.cursor_shape != self.config.cursor_shape
            || loaded.cursor_blinks != self.config.cursor_blinks
            || loaded.clipboard_read != self.config.clipboard_read;
        let opacity_changed = loaded.background_opacity != self.config.background_opacity;
        self.config = loaded;
        self.keymap = keymap;
        if font_changed {
            let ids: Vec<WindowId> = self.windows.keys().copied().collect();
            for id in ids {
                if let Some(window) = self.windows.get_mut(&id) {
                    window.renderer.clear_text();
                }
                self.apply_fonts(id);
            }
        }
        if terminal_changed {
            let options = crate::terminal::term_config(&self.config);
            for window in self.windows.values() {
                for pane in window.panes.values() {
                    pane.session.term.lock().set_options(options.clone());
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
        if manual {
            self.report_config_problems(problems.iter().map(|problem| problem.message(spanish)).collect());
        }
        let _ = event_loop;
    }

    fn report_config_problems(&mut self, mut problems: Vec<String>) {
        let spanish = self.spanish();
        problems.splice(0..0, Config::read_problems(spanish));
        let family = &self.config.font_family;
        if !family.is_empty() && !self.fonts.has_family(family) {
            problems.push(if spanish { format!("Fuente no encontrada: {family}") } else { format!("Font not found: {family}") });
        }
        if problems.is_empty() {
            return;
        }
        let Some(id) = self.windows.iter().find(|(_, window)| window.focused && !window.quick).or_else(|| self.windows.iter().find(|(_, window)| !window.quick)).map(|(id, _)| *id) else {
            return;
        };
        let path = crate::config::config_path().map(|path| path.to_string_lossy().into_owned()).unwrap_or_default();
        problems.push(String::new());
        problems.push(if spanish { "Se usan los valores por defecto donde aplica." } else { "Defaults are used where applicable." }.to_string());
        problems.push(path);
        let title = if spanish { "Problema en config.json" } else { "Problem in config.json" };
        self.notice(id, title.to_string(), problems);
    }

    fn handle_opens(&mut self, event_loop: &ActiveEventLoop, items: Vec<String>) {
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

    fn open_request(&mut self, event_loop: &ActiveEventLoop, request: crate::requests::OpenRequest) {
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

    fn perform_request(&mut self, event_loop: &ActiveEventLoop, request: crate::requests::OpenRequest) {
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

    fn update_dock_progress(&mut self) {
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

    fn access_snapshot(&self, id: WindowId) -> Option<crate::access::Snapshot> {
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

    fn push_access(&mut self, id: WindowId) {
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

    fn watch_config(&self) {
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

    fn rebuild_menu(&mut self) {
        #[cfg(target_os = "macos")]
        {
            let broadcast = self.key_window().and_then(|id| self.windows.get(&id)?.active_tab().map(|tab| tab.broadcast)).unwrap_or(false);
            self.menubar = Some(crate::menubar::MenuBar::build(&self.keymap, self.spanish(), self.config.secure_keyboard_entry, broadcast));
        }
    }

    fn refresh_menu_checks(&self) {
        #[cfg(target_os = "macos")]
        if let Some(menubar) = self.menubar.as_ref() {
            let broadcast = self.key_window().and_then(|id| self.windows.get(&id)?.active_tab().map(|tab| tab.broadcast)).unwrap_or(false);
            menubar.set_broadcast(broadcast);
            menubar.set_secure(self.config.secure_keyboard_entry);
        }
    }

    fn key_window(&self) -> Option<WindowId> {
        self.windows
            .iter()
            .find(|(_, window)| window.focused)
            .or_else(|| self.windows.iter().find(|(_, window)| !window.quick))
            .map(|(id, _)| *id)
    }

    #[cfg(target_os = "macos")]
    fn menu_command(&mut self, event_loop: &ActiveEventLoop, id: &str) {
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
    fn window_action(&mut self, event_loop: &ActiveEventLoop, id: WindowId, action: Action) {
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

    fn run_key_action(&mut self, event_loop: &ActiveEventLoop, id: WindowId, bound: KeyAction) {
        match bound {
            KeyAction::App(action) => self.perform(event_loop, id, action),
            KeyAction::Send(bytes) => self.write_input(id, bytes),
            KeyAction::Shell(bytes) => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane) {
                    if pane.session.zsh && pane.shell.at_prompt {
                        pane.session.write(bytes);
                    }
                }
            }
            KeyAction::Snippet(name) => {
                let snippet = self.config.snippets.iter().find(|snippet| snippet.name == name).cloned();
                if let Some(snippet) = snippet {
                    self.run_palette_command(event_loop, id, Command::Snippet { command: snippet.command, run: snippet.run });
                }
            }
        }
    }

    fn link_chord(chord: Chord) -> bool {
        let wanted = if cfg!(target_os = "macos") {
            Chord { primary: true, ..Chord::default() }
        } else {
            Chord { ctrl: true, ..Chord::default() }
        };
        chord == wanted
    }

    fn link_at(window: &BrisaWindow, x: f32, y: f32) -> Option<LinkHover> {
        let pane_id = window.pane_at(x, y)?;
        let pane = window.panes.get(&pane_id)?;
        let (line, column, _) = pane.cell_at(x as f64, y as f64, window.padding());
        let term = pane.session.term.lock();
        let grid_line = line as i32 - term.grid().display_offset() as i32;
        let row = &term.grid()[Line(grid_line)];
        if let Some(link) = row[Column(column)].hyperlink().filter(|link| !link.uri().starts_with("brisa:")) {
            let same = |index: usize| row[Column(index)].hyperlink().as_ref() == Some(&link);
            let mut start = column;
            while start > 0 && same(start - 1) {
                start -= 1;
            }
            let mut end = column;
            while end + 1 < term.columns() && same(end + 1) {
                end += 1;
            }
            let cells = (start..=end).map(|column| (grid_line, column)).collect();
            return Some(LinkHover { pane: pane_id, cells, target: Target::Url(link.uri().to_string()) });
        }
        let text = links::grid_text(&term, grid_line);
        let index = text.index_of(grid_line, column)?;
        let home = dirs::home_dir();
        let directory = pane.directory.as_deref().or(home.as_deref());
        let found = links::find(&text.text, index, directory, home.as_deref())?;
        let mut cells = text.cells[found.start..found.end].to_vec();
        cells.dedup();
        Some(LinkHover { pane: pane_id, cells, target: found.target })
    }

    fn update_link_hover(&mut self, id: WindowId) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        let chord = Chord::from_modifiers(&window.modifiers);
        let (x, y) = (window.cursor.x as f32, window.cursor.y as f32);
        let blocked = window.popup.is_some() || window.dialog.is_some() || window.palette.is_some();
        let link = if Self::link_chord(chord) && !blocked { Self::link_at(window, x, y) } else { None };
        if link != window.link {
            window.window.set_cursor(if link.is_some() { CursorIcon::Pointer } else { CursorIcon::Text });
            window.link = link;
            window.window.request_redraw();
        }
    }

    fn open_target(&mut self, id: WindowId, target: Target) {
        let editor = self.config.editor.clone();
        match target {
            Target::Url(url) if opener::opens_directly(&url) => opener::open_url(&url),
            Target::Url(url) => match opener::file_url_path(&url) {
                Some(path) => opener::open_path(path, None, None, editor),
                None => {
                    let spanish = self.spanish();
                    let pick = |es: &str, en: &str| if spanish { es.to_string() } else { en.to_string() };
                    let dialog = Dialog {
                        title: pick("¿Abrir enlace de la salida de la terminal?", "Open link from terminal output?"),
                        message: vec![url.clone()],
                        preview: Vec::new(),
                        buttons: vec![pick("Cancelar", "Cancel"), pick("Abrir enlace", "Open Link")],
                        default: 0,
                        cancel: 0,
                    };
                    self.show_dialog(id, dialog, DialogPurpose::OpenLink(url));
                }
            },
            Target::File { path, line, column } => opener::open_path(path, line, column, editor),
            Target::Folder(path) => opener::open_path(path, None, None, editor),
        }
    }

    fn show_dialog(&mut self, id: WindowId, dialog: Dialog, purpose: DialogPurpose) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        window.popup = None;
        window.palette = None;
        window.dialog = Some((dialog, purpose));
        window.access_dirty = true;
        window.window.request_redraw();
    }

    fn notice(&mut self, id: WindowId, title: String, message: Vec<String>) {
        let dialog = Dialog { title, message, preview: Vec::new(), buttons: vec!["OK".to_string()], default: 0, cancel: 0 };
        self.show_dialog(id, dialog, DialogPurpose::Notice);
    }

    fn request_close(&mut self, event_loop: &ActiveEventLoop, id: WindowId, closing: Closing) {
        let spanish = self.spanish();
        let mut panes: Vec<&Pane> = Vec::new();
        if let Some(window) = self.windows.get(&id) {
            let tab_panes = |index: usize| window.tabs.get(index).map(|tab| tab.root.panes()).unwrap_or_default();
            let ids: Vec<PaneId> = match closing {
                Closing::Pane(pane) => vec![pane],
                Closing::Tab(index) => tab_panes(index),
                Closing::OtherTabs(index) => (0..window.tabs.len()).filter(|other| *other != index).flat_map(tab_panes).collect(),
                Closing::Window => window.panes.keys().copied().collect(),
                Closing::Quit => Vec::new(),
            };
            panes.extend(ids.iter().filter_map(|pane| window.panes.get(pane)));
        }
        if closing == Closing::Quit {
            panes.extend(self.windows.values().flat_map(|window| window.panes.values()));
        }
        let commands: Vec<String> = panes.iter().filter_map(|pane| pane.running_command(spanish)).collect();
        if !self.config.confirm_close || commands.is_empty() {
            self.close_now(event_loop, id, closing);
            return;
        }
        let title = match (commands.len(), spanish) {
            (1, true) => "Hay un comando en ejecución".to_string(),
            (1, false) => "A command is running".to_string(),
            (count, true) => format!("Hay {count} comandos en ejecución"),
            (count, false) => format!("{count} commands are running"),
        };
        let mut message: Vec<String> = commands.into_iter().take(6).collect();
        message.push(if spanish { "Cerrar los detiene." } else { "Closing stops them." }.to_string());
        let buttons = if spanish { ["Cancelar", "Cerrar"] } else { ["Cancel", "Close"] };
        let dialog = Dialog { title, message, preview: Vec::new(), buttons: buttons.map(str::to_string).to_vec(), default: 1, cancel: 0 };
        self.show_dialog(id, dialog, DialogPurpose::Close(closing));
    }

    fn close_now(&mut self, event_loop: &ActiveEventLoop, id: WindowId, closing: Closing) {
        match closing {
            Closing::Pane(pane) => self.close_pane(event_loop, pane),
            Closing::Tab(index) => self.close_tab(event_loop, id, index),
            Closing::OtherTabs(index) => {
                let count = self.windows.get(&id).map_or(0, |window| window.tabs.len());
                for other in (0..count).rev().filter(|other| *other != index) {
                    self.close_tab(event_loop, id, other);
                }
            }
            Closing::Window => self.close_window(event_loop, id),
            Closing::Quit => event_loop.exit(),
        }
    }

    fn dialog_choice(&mut self, event_loop: &ActiveEventLoop, id: WindowId, choice: usize) {
        let Some((dialog, purpose)) = self.windows.get_mut(&id).and_then(|window| window.dialog.take()) else { return };
        if let Some(window) = self.windows.get_mut(&id) {
            window.access_dirty = true;
            window.window.request_redraw();
        }
        if choice == dialog.cancel {
            if let DialogPurpose::RunRequest(request) = &purpose {
                self.confirming.retain(|command| Some(command) != request.command.as_ref());
            }
            return;
        }
        match purpose {
            DialogPurpose::Paste(text, from_clipboard) => {
                let current = self.clipboard.as_mut().and_then(|clipboard| clipboard.get_text().ok());
                if from_clipboard && current.as_deref() != Some(text.as_str()) {
                    return;
                }
                self.paste_now(id, text);
            }
            DialogPurpose::OpenLink(url) => opener::open_url(&url),
            DialogPurpose::Notice => {}
            DialogPurpose::Close(closing) => self.close_now(event_loop, id, closing),
            DialogPurpose::RunRequest(request) => {
                self.confirming.retain(|command| Some(command) != request.command.as_ref());
                self.perform_request(event_loop, request);
            }
        }
    }

    fn open_popup(&mut self, id: WindowId, entries: Vec<Entry<PopupCommand>>) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        window.palette = None;
        window.link = None;
        window.popup = Some(Popup::new(entries, window.cursor.x as f32, window.cursor.y as f32));
        window.window.set_cursor(CursorIcon::Default);
        window.window.request_redraw();
    }

    fn open_window_menu(&mut self, id: WindowId) {
        let entries = self.window_menu(id);
        let Some(window) = self.windows.get_mut(&id) else { return };
        let Some(button) = window.tab_bar().and_then(|bar| bar.menu) else { return };
        let gap = (4.0 * window.scale()).round();
        let top = if window.tabs_on_side { button.y - gap } else { button.bottom() + gap };
        window.palette = None;
        window.link = None;
        window.popup = Some(Popup::new(entries, button.x, top).for_button());
        window.window.set_cursor(CursorIcon::Default);
        window.window.request_redraw();
    }

    fn window_menu(&self, id: WindowId) -> Vec<Entry<PopupCommand>> {
        let Some(window) = self.windows.get(&id) else { return Vec::new() };
        let broadcast = window.active_tab().is_some_and(|tab| tab.broadcast);
        menus::sections(self.spanish(), self.config.secure_keyboard_entry, broadcast)
            .into_iter()
            .map(|section| {
                let entries = section.items.into_iter().filter_map(|item| self.window_menu_entry(window, item)).collect();
                Entry::submenu(section.title, entries)
            })
            .collect()
    }

    fn window_menu_entry(&self, window: &BrisaWindow, item: menus::Item) -> Option<Entry<PopupCommand>> {
        let shortcut = |action: &Action| self.keymap.label_for(action);
        Some(match item {
            menus::Item::Action { name, label, checked } => {
                let action = keymap::action_named(&name)?;
                let missing_tab = matches!(action, Action::SelectTab(number) if number != 9 && number > window.tabs.len());
                let label = if checked == Some(true) { format!("✓ {label}") } else { label };
                Entry::item(label, shortcut(&action), PopupCommand::Action(action)).disabled(missing_tab)
            }
            menus::Item::TabColors(label) => Entry::submenu(label, self.tab_color_entries(window, window.active)),
            menus::Item::Native(menus::Native::About, label) => Entry::item(label, shortcut(&Action::About), PopupCommand::Action(Action::About)),
            menus::Item::Native(menus::Native::Minimize, label) => Entry::item(label, "", PopupCommand::Minimize),
            menus::Item::Native(menus::Native::Maximize, label) => Entry::item(label, "", PopupCommand::Maximize),
            menus::Item::Native(..) => return None,
            menus::Item::Separator => Entry::Separator,
        })
    }

    fn tab_color_entries(&self, window: &BrisaWindow, index: usize) -> Vec<Entry<PopupCommand>> {
        let no_color = if self.spanish() { "Sin color" } else { "No Color" };
        let current = window.tabs.get(index).and_then(|tab| tab.color.clone());
        let colors = window::TAB_COLORS
            .iter()
            .filter_map(|(name, ..)| Some((window::tab_color(name, &window.theme)?, PopupCommand::TabColor(index, Some(name.to_string())))))
            .collect();
        let selected = window::TAB_COLORS.iter().position(|(name, ..)| current.as_deref() == Some(*name));
        vec![
            Entry::Swatches { colors, selected },
            Entry::item(no_color, "", PopupCommand::TabColor(index, None)).disabled(current.is_none()),
        ]
    }

    fn tab_menu(&self, id: WindowId, index: usize) -> Vec<Entry<PopupCommand>> {
        let spanish = self.spanish();
        let pick = |es: &str, en: &str| if spanish { es.to_string() } else { en.to_string() };
        let Some(window) = self.windows.get(&id) else { return Vec::new() };
        let count = window.tabs.len();
        let mut entries = vec![Entry::item(pick("Renombrar…", "Rename…"), "", PopupCommand::RenameTab(index))];
        entries.extend(self.tab_color_entries(window, index));
        entries.extend([
            Entry::Separator,
            Entry::item(pick("Mover a la izquierda", "Move Left"), "", PopupCommand::MoveTab(index, -1)).disabled(index == 0),
            Entry::item(pick("Mover a la derecha", "Move Right"), "", PopupCommand::MoveTab(index, 1)).disabled(index + 1 >= count),
            Entry::Separator,
            Entry::item(pick("Cerrar pestaña", "Close Tab"), "", PopupCommand::CloseTab(index)),
            Entry::item(pick("Cerrar las demás pestañas", "Close Other Tabs"), "", PopupCommand::CloseOtherTabs(index))
                .disabled(count < 2),
        ]);
        entries
    }

    fn pane_menu(&self, id: WindowId, pane_id: PaneId) -> Vec<Entry<PopupCommand>> {
        let spanish = self.spanish();
        let pick = |es: &str, en: &str| if spanish { es.to_string() } else { en.to_string() };
        let keys = |action: Action| self.keymap.label_for(&action);
        let Some(window) = self.windows.get(&id) else { return Vec::new() };
        let Some(pane) = window.panes.get(&pane_id) else { return Vec::new() };
        let (x, y) = (window.cursor.x as f32, window.cursor.y as f32);
        let has_selection = pane.session.term.lock().selection.as_ref().is_some_and(|selection| !selection.is_empty());
        let mut entries = vec![
            Entry::item(pick("Copiar", "Copy"), keys(Action::Copy), PopupCommand::Action(Action::Copy)).disabled(!has_selection),
            Entry::item(pick("Pegar", "Paste"), keys(Action::Paste), PopupCommand::Action(Action::Paste)),
            Entry::item(pick("Seleccionar todo", "Select All"), keys(Action::SelectAll), PopupCommand::Action(Action::SelectAll)),
        ];
        if let Some(link) = Self::link_at(window, x, y) {
            entries.push(Entry::Separator);
            match &link.target {
                Target::Url(url) => {
                    entries.push(Entry::item(pick("Abrir enlace", "Open Link"), "", PopupCommand::Open(link.target.clone())));
                    entries.push(Entry::item(pick("Copiar enlace", "Copy Link"), "", PopupCommand::CopyText(url.clone())));
                }
                Target::File { path, .. } | Target::Folder(path) => {
                    entries.push(Entry::item(pick("Abrir ruta", "Open Path"), "", PopupCommand::Open(link.target.clone())));
                    entries.push(Entry::item(
                        pick("Copiar ruta", "Copy Path"),
                        "",
                        PopupCommand::CopyText(path.to_string_lossy().into_owned()),
                    ));
                }
            }
        }
        let (line, _, _) = pane.cell_at(x as f64, y as f64, window.padding());
        let block = {
            let term = pane.session.term.lock();
            if term.mode().contains(TermMode::ALT_SCREEN) {
                None
            } else {
                let grid_line = Line(line as i32 - term.grid().display_offset() as i32);
                blocks::block_at(&term, grid_line).map(|block| (block, blocks::output_text(&term, block)))
            }
        };
        if let Some((block, output)) = block {
            let command = pane.shell.blocks.get(&block).and_then(|block| block.command.clone());
            if command.is_some() || output.is_some() {
                entries.push(Entry::Separator);
                let header = command.clone().unwrap_or_else(|| pick("Comando", "Command"));
                let header = if header.chars().count() > 40 { format!("{}…", header.chars().take(40).collect::<String>()) } else { header };
                entries.push(Entry::item(header, "", PopupCommand::Settings).disabled(true));
                let known = command.clone().unwrap_or_default();
                entries.push(
                    Entry::item(pick("Copiar comando", "Copy Command"), "", PopupCommand::CopyText(known.clone())).disabled(command.is_none()),
                );
                entries.push(
                    Entry::item(pick("Volver a ejecutar", "Run Again"), "", PopupCommand::RunAgain(pane_id, known))
                        .disabled(command.is_none() || !pane.shell.at_prompt),
                );
                entries.push(
                    Entry::item(pick("Copiar salida", "Copy Output"), "", PopupCommand::CopyText(output.clone().unwrap_or_default()))
                        .disabled(output.is_none()),
                );
                entries.push(
                    Entry::item(pick("Seleccionar salida", "Select Output"), "", PopupCommand::SelectOutput(pane_id, block))
                        .disabled(output.is_none()),
                );
            }
        }
        let broadcast = window.active_tab().is_some_and(|tab| tab.broadcast);
        entries.extend([
            Entry::Separator,
            Entry::item(pick("Buscar…", "Find…"), keys(Action::Find), PopupCommand::Action(Action::Find)),
            Entry::item(pick("Limpiar", "Clear"), keys(Action::Clear), PopupCommand::Action(Action::Clear)),
            Entry::Separator,
            Entry::item(pick("Dividir a la derecha", "Split Right"), keys(Action::SplitRight), PopupCommand::Action(Action::SplitRight)),
            Entry::item(pick("Dividir abajo", "Split Down"), keys(Action::SplitDown), PopupCommand::Action(Action::SplitDown)),
            Entry::item(
                format!("{}{}", if broadcast { "✓ " } else { "" }, pick("Escribir en todos los paneles", "Type in All Panes")),
                keys(Action::ToggleBroadcast),
                PopupCommand::Action(Action::ToggleBroadcast),
            ),
            Entry::Separator,
            Entry::item(pick("Cerrar panel", "Close Pane"), keys(Action::ClosePane), PopupCommand::Action(Action::ClosePane)),
        ]);
        let has_menu_bar = cfg!(target_os = "macos");
        if !has_menu_bar {
            entries.extend([
                Entry::Separator,
                Entry::item(pick("Nueva pestaña", "New Tab"), keys(Action::NewTab), PopupCommand::Action(Action::NewTab)),
                Entry::item(pick("Paleta de comandos…", "Command Palette…"), keys(Action::CommandPalette), PopupCommand::Action(Action::CommandPalette)),
                Entry::item(pick("Ajustes…", "Settings…"), keys(Action::Settings), PopupCommand::Action(Action::Settings)),
            ]);
        }
        entries
    }

    fn run_popup_command(&mut self, event_loop: &ActiveEventLoop, id: WindowId, command: PopupCommand) {
        match command {
            PopupCommand::Action(action) => self.perform(event_loop, id, action),
            PopupCommand::Open(target) => self.open_target(id, target),
            PopupCommand::CopyText(text) => {
                self.copy_text(Some(text));
            }
            PopupCommand::RenameTab(index) => {
                self.select_tab(id, index);
                self.start_rename(id);
            }
            PopupCommand::TabColor(index, color) => {
                if let Some(tab) = self.windows.get_mut(&id).and_then(|window| window.tabs.get_mut(index)) {
                    tab.color = color;
                }
                self.session_changed();
            }
            PopupCommand::CloseTab(index) => self.request_close(event_loop, id, Closing::Tab(index)),
            PopupCommand::CloseOtherTabs(index) => self.request_close(event_loop, id, Closing::OtherTabs(index)),
            PopupCommand::MoveTab(index, delta) => self.move_tab(id, index, delta),
            PopupCommand::RunAgain(pane_id, command) => {
                if let Some(pane) = self.windows.get(&id).and_then(|window| window.panes.get(&pane_id)) {
                    if pane.shell.at_prompt && !command.is_empty() {
                        pane.session.term.lock().scroll_display(Scroll::Bottom);
                        pane.session.write(format!("{}{command}\r", pane.session.kind.clear_line()).into_bytes());
                    }
                }
            }
            PopupCommand::SelectOutput(pane_id, block) => {
                if let Some(pane) = self.windows.get(&id).and_then(|window| window.panes.get(&pane_id)) {
                    let mut term = pane.session.term.lock();
                    if let Some((first, last)) = blocks::output_range(&term, block) {
                        let end = term.grid().last_column();
                        let mut selection = Selection::new(SelectionType::Lines, Point::new(first, Column(0)), Side::Left);
                        selection.update(Point::new(last, end), Side::Right);
                        term.selection = Some(selection);
                    }
                }
            }
            PopupCommand::Settings => self.open_settings(event_loop),
            PopupCommand::Minimize => {
                if let Some(window) = self.windows.get(&id) {
                    window.window.set_minimized(true);
                }
            }
            PopupCommand::Maximize => {
                if let Some(window) = self.windows.get(&id) {
                    window.window.set_maximized(!window.window.is_maximized());
                }
            }
        }
        if let Some(window) = self.windows.get(&id) {
            window.window.request_redraw();
        }
    }

    fn open_settings(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(settings) = self.settings.as_ref() {
            settings.window.set_visible(true);
            settings.window.focus_window();
            return;
        }
        let Some(gpu) = self.gpu.as_ref() else { return };
        let title = if self.spanish() { "Ajustes" } else { "Settings" };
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

    fn settings_theme(&self) -> crate::config::Theme {
        let dark = self
            .settings
            .as_ref()
            .and_then(|settings| settings.window.theme())
            .is_none_or(|theme| theme == WindowTheme::Dark);
        self.config.theme_for_appearance(dark)
    }

    fn settings_pages(&self) -> Vec<form::Page<settings::Key>> {
        let recording = self.settings.as_ref().and_then(|settings| settings.recording.as_deref());
        settings::pages(&self.config, self.spanish(), &self.fonts.families(), &self.keymap, recording, &self.binding)
    }

    fn save_keys(&mut self) {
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

    fn redraw_settings(&mut self) {
        let theme = self.settings_theme();
        let pages = self.settings_pages();
        let spanish = self.spanish();
        let Some(gpu) = self.gpu.as_ref() else { return };
        let Some(settings) = self.settings.as_mut() else { return };
        if settings.styled.as_ref() != Some(&theme.background) {
            titlebar::style(&settings.window, &theme, false);
            settings.styled = Some(theme.background);
        }
        let size = settings.window.inner_size();
        let scale = settings.window.scale_factor() as f32;
        let cell = settings.cell;
        let style = form::Style {
            theme: &theme,
            cell,
            scale,
            top: settings.titlebar,
            width: size.width as f32,
            height: size.height as f32,
        };
        let mut chrome = Layer::default();
        let mut body = Layer::default();
        let editing = settings.editing.as_ref().map(|(key, text)| (key, text.as_str()));
        let page = settings.page.min(pages.len().saturating_sub(1));
        let drawn = form::draw(&style, &pages, page, settings.scroll, editing, settings.cursor, &mut chrome, &mut body);
        settings.hits = drawn.hits;
        settings.content_height = drawn.content_height;
        if settings.titlebar > 0.0 {
            let title = if spanish { "Ajustes" } else { "Settings" };
            let width = title.chars().count() as f32 * cell.width;
            chrome.rects.insert(
                0,
                frame::Rect { x: 0.0, y: 0.0, width: size.width as f32, height: settings.titlebar, color: theme.background, alpha: 1.0, radius: 0.0 },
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
        settings.popup_geometry = settings
            .popup
            .as_ref()
            .map(|popup| window::popup_overlay(&theme, cell, scale, bounds, popup, settings.cursor, &mut overlay));
        let scene = Scene { background: theme.background, panes: Vec::new(), chrome, body, overlay };
        self.fonts.family = self.fonts.resolved(&self.config.font_family);
        settings.renderer.render(gpu, &mut self.fonts, &scene, cell);
    }

    fn apply_setting(&mut self, event_loop: &ActiveEventLoop, key: settings::Key, change: form::Change) {
        let families = self.fonts.families();
        let (effect, updates) = settings::apply(&mut self.config, &key, change, &families);
        if !updates.is_empty() {
            if let Err(error) = self.store_config(|root| {
                for (key, value) in updates {
                    root.insert(key, value);
                }
            }) {
                eprintln!("brisa: cannot save the settings: {error}");
            }
        }
        match effect {
            settings::Effect::Rejected | settings::Effect::Saved => {}
            settings::Effect::Theme => {
                for window in self.windows.values_mut() {
                    window.renderer.set_opacity(self.config.background_opacity);
                }
                if let Some(settings) = self.settings.as_ref() {
                    let title = if self.config.resolved_language() == "es" { "Ajustes" } else { "Settings" };
                    settings.window.set_title(title);
                }
                self.refresh_themes();
                self.rebuild_menu();
            }
            settings::Effect::Font => {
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
                let options = crate::terminal::term_config(&self.config);
                for window in self.windows.values() {
                    for pane in window.panes.values() {
                        pane.session.term.lock().set_options(options.clone());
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
                let _ = self.store_config(|_| {});
                if let Some(path) = crate::config::config_path() {
                    opener::open_url(&path.to_string_lossy());
                }
            }
        }
        if let Some(settings) = self.settings.as_ref() {
            settings.window.request_redraw();
        }
    }

    fn settings_click(&mut self, event_loop: &ActiveEventLoop) {
        let pages = self.settings_pages();
        let Some(settings) = self.settings.as_mut() else { return };
        let (x, y) = settings.cursor;
        settings.window.request_redraw();
        if settings.popup.is_some() {
            let hit = settings.popup_geometry.as_ref().map(|geometry| (window::popup_contains(geometry, x, y), window::popup_hit(geometry, x, y)));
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

    fn settings_key(&mut self, event_loop: &ActiveEventLoop, event: KeyEvent) {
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

    fn settings_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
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

    fn register_hotkey(&mut self) {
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

    fn ask_portal(&mut self) {
        #[cfg(all(unix, not(target_os = "macos")))]
        if self.config.quick_terminal && self.binding == quick::Binding::App {
            self.binding = quick::Binding::Asking;
            let description = if self.spanish() { "Mostrar u ocultar la terminal rápida" } else { "Show or hide the quick terminal" };
            crate::portal::start(self.proxy.clone(), quick::portal_trigger(&self.config.quick_terminal_hotkey), description.to_string());
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    fn portal_event(&mut self, event_loop: &ActiveEventLoop, event: crate::portal::PortalEvent) {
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

    fn quick_frames(&self, event_loop: &ActiveEventLoop) -> (quick::Frame, quick::Frame) {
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

    fn place(window: &Window, frame: quick::Frame) {
        window.set_outer_position(LogicalPosition::new(frame.x, frame.y));
    }

    fn quick_animates(&self) -> bool {
        if self.wayland {
            return false;
        }
        #[cfg(target_os = "macos")]
        if crate::macos::reduce_motion() {
            return false;
        }
        self.config.quick_terminal_animates
    }

    fn remember_previous_app(&mut self) {
        #[cfg(target_os = "macos")]
        {
            self.previous_app = crate::macos::frontmost_other_app();
        }
    }

    fn toggle_quick_terminal(&mut self, event_loop: &ActiveEventLoop) {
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

    fn show_quick(&mut self, event_loop: &ActiveEventLoop, id: WindowId) {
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

    fn reopen_quick(&mut self, event_loop: &ActiveEventLoop, old: WindowId) {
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

    fn hide_quick(&mut self, id: WindowId) {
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

    fn advance_motion(&mut self, now: Instant) -> Option<Instant> {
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

    fn move_tab(&mut self, id: WindowId, index: usize, delta: isize) {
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

    fn start_rename(&mut self, id: WindowId) {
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

    fn finish_rename(&mut self, id: WindowId, save: bool) {
        let always = self.config.always_show_tab_bar;
        let Some(window) = self.windows.get_mut(&id) else { return };
        let Some(window::Rename { index, text, .. }) = window.renaming.take() else { return };
        if save {
            if let Some(tab) = window.tabs.get_mut(index) {
                let name = text.trim_matches([' ', '\t']).to_string();
                tab.name = (!name.is_empty()).then_some(name);
            }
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

    fn pane_visible(window: &BrisaWindow, pane: PaneId) -> bool {
        window
            .active_tab()
            .is_some_and(|tab| if tab.zoomed { tab.focused == pane } else { tab.root.panes().contains(&pane) })
    }

    fn terminal_event(&mut self, event_loop: &ActiveEventLoop, pane_id: PaneId, event: TermEvent) {
        let clipboard_read = self.config.clipboard_read;
        let bell_style = self.config.bell.clone();
        match event {
            TermEvent::ClipboardStore(_, text) => {
                self.copy_text(Some(text));
                return;
            }
            TermEvent::ClipboardLoad(_, format) => {
                let text = if clipboard_read {
                    self.clipboard.as_mut().and_then(|clipboard| clipboard.get_text().ok()).unwrap_or_default()
                } else {
                    String::new()
                };
                if let Some(pane) = self.pane(pane_id) {
                    pane.session.write(format(&text).into_bytes());
                }
                return;
            }
            TermEvent::ChildExit(_) | TermEvent::Exit => {
                self.close_pane(event_loop, pane_id);
                return;
            }
            _ => {}
        }
        let Some(window_id) = self.owners.get(&pane_id).copied() else { return };
        let Some(window) = self.windows.get_mut(&window_id) else { return };
        let visible = Self::pane_visible(window, pane_id);
        let focused_here = window.focused && window.focused_id() == Some(pane_id);
        let is_focused_pane = window.focused_id() == Some(pane_id);
        let window_focused = window.focused;
        let theme = window.theme.clone();
        let handle = window.window.clone();
        let Some(pane) = window.panes.get_mut(&pane_id) else { return };
        match event {
            TermEvent::Wakeup | TermEvent::CursorBlinkingChange => {
                if visible {
                    handle.request_redraw();
                    window.access_dirty = true;
                }
            }
            TermEvent::Title(title) => {
                pane.title = title;
                if is_focused_pane {
                    window.update_title();
                }
                handle.request_redraw();
            }
            TermEvent::ResetTitle => {
                pane.title.clear();
                if is_focused_pane {
                    window.update_title();
                }
            }
            TermEvent::PtyWrite(text) => pane.session.write(text.into_bytes()),
            TermEvent::ColorRequest(index, format) => {
                let colors = *pane.session.term.lock().colors();
                let color = frame::indexed_color(index, &colors, &theme);
                let reply = format(alacritty_terminal::vte::ansi::Rgb { r: color.r, g: color.g, b: color.b });
                pane.session.write(reply.into_bytes());
            }
            TermEvent::TextAreaSizeRequest(format) => {
                let size = pane.session.size;
                let reply = format(alacritty_terminal::event::WindowSize {
                    num_lines: size.lines as u16,
                    num_cols: size.columns as u16,
                    cell_width: size.cell_width as u16,
                    cell_height: size.cell_height as u16,
                });
                pane.session.write(reply.into_bytes());
            }
            TermEvent::Bell => {
                if matches!(bell_style.as_str(), "sound" | "both") {
                    crate::secure::beep();
                }
                if matches!(bell_style.as_str(), "visual" | "both") && visible {
                    pane.flash_until = Some(Instant::now() + BELL_FLASH);
                    handle.request_redraw();
                }
                if !focused_here {
                    pane.bell = true;
                    handle.request_redraw();
                }
                if !window_focused {
                    handle.request_user_attention(Some(UserAttentionType::Informational));
                }
            }
            _ => {}
        }
    }

    fn pane(&self, pane_id: PaneId) -> Option<&Pane> {
        self.windows.get(self.owners.get(&pane_id)?)?.panes.get(&pane_id)
    }

    fn notify(&mut self, title: &str, body: &str, pane: Option<PaneId>) {
        if !self.notifications_ready {
            let proxy = std::sync::Mutex::new(self.proxy.clone());
            notify::prepare(Box::new(move |pane| {
                if let Ok(proxy) = proxy.lock() {
                    let _ = proxy.send_event(UserEvent::FocusPane(pane));
                }
            }));
            self.notifications_ready = true;
        }
        let now = Instant::now();
        if self.last_notification.is_some_and(|last| now.duration_since(last) < Duration::from_secs(3)) {
            return;
        }
        self.last_notification = Some(now);
        let title = if title.trim().is_empty() { "Brisa" } else { title };
        notify::show(&notify::clean(title, 80), &notify::clean(body, 240), pane);
    }

    fn reveal_pane(&mut self, pane_id: PaneId) {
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

    fn shell_events(&mut self, event_loop: &ActiveEventLoop, pane_id: PaneId, events: Vec<ShellEvent>) {
        let Some(window_id) = self.owners.get(&pane_id).copied() else { return };
        let notify_after = self.config.notify_after_seconds;
        let program_notifications = self.config.program_notifications;
        let spanish = self.spanish();
        let mut requests = Vec::new();
        let mut notifications = Vec::new();
        let mut directory_changed = false;
        let mut history_changed = false;
        let mut announcement = None;
        {
            let Some(window) = self.windows.get_mut(&window_id) else { return };
            let visible = Self::pane_visible(window, pane_id);
            let watched = window.focused && visible;
            let window_focused = window.focused;
            let handle = window.window.clone();
            let Some(pane) = window.panes.get_mut(&pane_id) else { return };
            for event in events {
                match event {
                    ShellEvent::Request(request) => requests.push(request),
                    ShellEvent::Menu { token, items } => {
                        match menu::arrival(pane.menu_token.as_deref(), pane.menu.is_some(), &token, &items) {
                            menu::Arrival::Ignore => {}
                            menu::Arrival::Cancel => pane.answer_menu("x", false),
                            menu::Arrival::Open(candidates) => pane.menu = Some(Menu::new(candidates)),
                        }
                    }
                    ShellEvent::Region(active) => pane.region_active = active,
                    ShellEvent::Directory(directory) => {
                        if !directory.is_dir() {
                            continue;
                        }
                        pane.directory = Some(directory);
                        directory_changed = true;
                        if self.session_due.is_none() {
                            self.session_due = Some(Instant::now() + SESSION_DELAY);
                        }
                    }
                    ShellEvent::Notify { title, body } => {
                        if program_notifications && !watched {
                            notifications.push((title.unwrap_or_else(|| pane.label()), body));
                        }
                    }
                    ShellEvent::Progress(progress) => {
                        pane.progress = progress.map(|progress| (progress, Instant::now() + PROGRESS_TIMEOUT));
                    }
                    event => {
                        let at_prompt = event == ShellEvent::AtPrompt;
                        let finished = match &event {
                            ShellEvent::CommandFinished { block, status, .. } => Some((*block, *status)),
                            _ => None,
                        };
                        if let ShellEvent::CommandStarted { .. } = event {
                            pane.menu = None;
                            pane.menu_token = None;
                            pane.region_active = false;
                        }
                        if at_prompt {
                            pane.session.term.lock().set_cursor_style(None);
                        }
                        let seconds = pane.shell.apply(event);
                        if at_prompt {
                            pane.send_pending_command();
                        }
                        if let Some((block, status)) = finished {
                            history_changed = true;
                            pane.progress = None;
                            if is_failure(status) && !visible {
                                pane.failed_unseen = true;
                            }
                            let output = blocks::output_text(&pane.session.term.lock(), block);
                            let last = output.as_deref().and_then(|text| text.lines().rev().find(|line| !line.trim().is_empty()));
                            announcement = Some(crate::access::announcement(spanish, status, is_failure(status), last));
                        }
                        if let (Some(seconds), Some((block, status))) = (seconds, finished) {
                            if !watched && notify_after > 0 && seconds >= notify_after {
                                let command = pane
                                    .shell
                                    .blocks
                                    .get(&block)
                                    .and_then(|block| block.command.clone())
                                    .unwrap_or_else(|| pane.label());
                                let title = match (spanish, is_failure(status)) {
                                    (true, false) => "Comando terminado".to_string(),
                                    (true, true) => format!("Comando falló (código {status})"),
                                    (false, false) => "Command finished".to_string(),
                                    (false, true) => format!("Command failed (code {status})"),
                                };
                                notifications.push((title, format!("{command} · {}", notify::duration(seconds))));
                                if !window_focused {
                                    handle.request_user_attention(Some(UserAttentionType::Informational));
                                }
                            }
                        }
                    }
                }
            }
            handle.request_redraw();
        }
        if let Some(window) = self.windows.get_mut(&window_id) {
            window.update_title();
            if let Some(text) = announcement {
                window.announcement = text;
                window.access_dirty = true;
            }
        }
        if directory_changed {
            self.auto_profile(window_id, pane_id);
        }
        if history_changed {
            self.suggestion_history = None;
        }
        self.update_dock_progress();
        for (title, body) in notifications {
            self.notify(&title, &body, Some(pane_id));
        }
        for request in requests {
            self.handle_request(event_loop, window_id, request);
        }
    }

    fn handle_request(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId, request: Request) {
        let directory = Some(PathBuf::from(&request.directory)).filter(|directory| directory.is_dir());
        let command = Some(request.command).filter(|command| !command.is_empty());
        let quick = self.windows.get(&window_id).is_some_and(|window| window.quick);
        match request.action.as_str() {
            "new-window" => self.open_window(event_loop, directory, command),
            "new-tab" | "run" if quick => self.open_window(event_loop, directory, command),
            "new-tab" | "run" => {
                self.new_tab(window_id, directory, command);
            }
            "split-right" => self.split(window_id, Axis::Horizontal, directory, command),
            "split-down" => self.split(window_id, Axis::Vertical, directory, command),
            _ => {}
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if !self.windows.is_empty() {
            return;
        }
        update::clean_stale_staging();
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
        let restored = directory.is_none() && self.config.restore_session && self.restore_session(event_loop);
        if !restored {
            self.open_window(event_loop, directory, None);
        }
        if self.config.check_for_updates && self.memory.due() {
            self.start_update_check(false);
        }
        self.register_hotkey();
        self.update_secure_input();
        self.watch_config();
        let spanish = self.spanish();
        let problems = Keymap::from_json(self.config.keys.as_ref()).1.iter().map(|problem| problem.message(spanish)).collect();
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
            crate::instance::register(self.spanish());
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
        self.save_session(true);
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
                if !self.windows.values().any(|window| !window.quick && window.window.is_visible().unwrap_or(true)) {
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
            WindowEvent::Resized(size) => {
                self.session_changed();
                let Some(gpu) = self.gpu.as_ref() else { return };
                let Some(window) = self.windows.get_mut(&id) else { return };
                window.renderer.resize(gpu, size.width, size.height);
                window.refresh_titlebar();
                window.relayout();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.apply_fonts(id);
            }
            WindowEvent::ThemeChanged(_) => self.refresh_tab_look(id),
            WindowEvent::Focused(focused) => {
                let busy = self.windows.get(&id).is_some_and(|window| window.palette.is_some() || window.dialog.is_some() || window.popup.is_some());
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
                        term.is_focused = focused;
                        term.mode().contains(TermMode::FOCUS_IN_OUT)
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
                let text = format!("{} ", shell_escape(&path.to_string_lossy()));
                self.paste(id, Some(text));
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let mut wake: Option<Instant> = self.advance_motion(now);
        match self.session_due {
            Some(_) if self.windows.is_empty() => self.session_due = None,
            Some(due) if due <= now => self.save_session(false),
            Some(due) => wake = Some(due),
            None => {}
        }
        let mut progress_expired = false;
        let badge_labels: Vec<String> = (1..=9)
            .map(|number| self.keymap.chords_for(&format!("tab_{number}")).first().map(|chord| keymap::label(chord)).unwrap_or_default())
            .collect();
        for window in self.windows.values_mut() {
            match window.badge_due {
                Some(due) if due <= now => {
                    window.badge_due = None;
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
            if let Some(until) = window.panes.values().filter_map(|pane| pane.flash_until).min() {
                let next = until.max(now);
                if until <= now {
                    window.window.request_redraw();
                }
                wake = Some(wake.map_or(next, |soonest| soonest.min(next)));
            }
            if window.animating() {
                window.animation_phase = (self.started.elapsed().as_secs_f32() / 1.2).fract();
                window.window.request_redraw();
                let next = now + ACTIVITY_FRAME;
                wake = Some(wake.map_or(next, |soonest| soonest.min(next)));
            }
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
        assert_eq!(shell_escape("/tmp/file.txt"), "/tmp/file.txt");
        if !cfg!(windows) {
            assert_eq!(shell_escape("/tmp/my file"), "'/tmp/my file'");
            assert_eq!(shell_escape("/tmp/it's"), "'/tmp/it'\\''s'");
        }
    }

    #[test]
    fn random_tokens_use_the_menu_alphabet() {
        let token = random_text(8);
        assert_eq!(token.len(), 8);
        assert!(token.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()));
    }
}
