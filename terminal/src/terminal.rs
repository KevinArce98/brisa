use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{self, Osc52, Term};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle, Processor};
use winit::event_loop::EventLoopProxy;

use crate::config::{self, Config};
use crate::images::{Geometry, ImageStore};
use crate::layout::PaneId;
use crate::shell::{self, ShellKind};
use crate::shell_stream::{FilteredPty, ShellEvent, ShellFilter};

#[derive(Debug)]
pub enum UpdateEvent {
    Checked { result: Result<crate::update::Release, String>, manual: bool },
    Progress(f32),
    Staged(Result<crate::update::Staged, String>),
}

#[derive(Debug)]
pub enum UserEvent {
    Terminal(PaneId, Event),
    Shell(PaneId, Vec<ShellEvent>),
    Update(UpdateEvent),
    Hotkey(u32),
    ConfigChanged,
    ThemeFiles(Vec<std::path::PathBuf>),
    #[cfg(target_os = "macos")]
    Menu(String),
    Open(Vec<String>),
    #[cfg(target_os = "macos")]
    Reopen,
    FocusPane(PaneId),
    Access(accesskit_winit::Event),
    #[cfg(all(unix, not(target_os = "macos")))]
    Portal(crate::portal::PortalEvent),
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(event: accesskit_winit::Event) -> Self {
        UserEvent::Access(event)
    }
}

#[derive(Clone)]
pub struct EventProxy {
    proxy: EventLoopProxy<UserEvent>,
    pane: PaneId,
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        let _ = self.proxy.send_event(UserEvent::Terminal(self.pane, event));
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridSize {
    pub columns: usize,
    pub lines: usize,
    pub cell_width: f32,
    pub cell_height: f32,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.lines
    }

    fn screen_lines(&self) -> usize {
        self.lines
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

impl GridSize {
    fn window_size(&self) -> WindowSize {
        WindowSize {
            num_lines: self.lines as u16,
            num_cols: self.columns as u16,
            cell_width: self.cell_width as u16,
            cell_height: self.cell_height as u16,
        }
    }
}

pub fn term_config(config: &Config) -> term::Config {
    let shape = match config.cursor_shape {
        config::CursorShape::Bar => CursorShape::Beam,
        config::CursorShape::Block => CursorShape::Block,
        config::CursorShape::Underline => CursorShape::Underline,
    };
    term::Config {
        scrolling_history: config.scrollback,
        default_cursor_style: CursorStyle { shape, blinking: config.cursor_blinks },
        osc52: if config.clipboard_read { Osc52::CopyPaste } else { Osc52::OnlyCopy },
        kitty_keyboard: true,
        ..term::Config::default()
    }
}

pub struct Session {
    pub term: Arc<FairMutex<Term<EventProxy>>>,
    sender: EventLoopSender,
    pub size: GridSize,
    pub images: Arc<Mutex<ImageStore>>,
    pub zsh: bool,
    pub kind: ShellKind,
    geometry: Arc<Mutex<Geometry>>,
}

fn geometry(size: GridSize, scale: f32) -> Geometry {
    Geometry {
        columns: size.columns,
        lines: size.lines,
        cell_width: size.cell_width,
        cell_height: size.cell_height,
        scale,
    }
}

impl Session {
    pub fn spawn(
        config: &Config,
        size: GridSize,
        scale: f32,
        proxy: EventLoopProxy<UserEvent>,
        pane: PaneId,
        working_directory: Option<PathBuf>,
        token: &str,
        initial_text: Option<&str>,
    ) -> std::io::Result<Self> {
        let listener = EventProxy { proxy: proxy.clone(), pane };
        let mut term = Term::new(term_config(config), &size, listener.clone());
        if let Some(text) = initial_text {
            let mut processor: Processor = Processor::new();
            processor.advance(&mut term, text.as_bytes());
        }
        let term = Arc::new(FairMutex::new(term));
        let options = shell::launch(config, working_directory, token);
        let pty = tty::new(&options, size.window_size(), pane)?;
        let geometry = Arc::new(Mutex::new(geometry(size, scale)));
        let images = Arc::new(Mutex::new(ImageStore::default()));
        let filter = ShellFilter::new(token.to_string(), geometry.clone(), images.clone());
        let sink = Box::new(move |events| {
            let _ = proxy.send_event(UserEvent::Shell(pane, events));
        });
        let pty = FilteredPty::new(pty, filter, sink);
        let event_loop = EventLoop::new(term.clone(), listener, pty, false, false)?;
        let sender = event_loop.channel();
        event_loop.spawn();
        let kind = shell::kind(config);
        let zsh = kind == ShellKind::Zsh;
        Ok(Self { term, sender, size, images, zsh, kind, geometry })
    }

    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        if bytes.is_empty() {
            return;
        }
        let _ = self.sender.send(Msg::Input(bytes));
    }

    pub fn resize(&mut self, size: GridSize, scale: f32) {
        if let Ok(mut current) = self.geometry.lock() {
            *current = geometry(size, scale);
        }
        if size == self.size {
            return;
        }
        self.size = size;
        self.term.lock().resize(size);
        let _ = self.sender.send(Msg::Resize(size.window_size()));
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(Msg::Shutdown);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Size;

    impl Dimensions for Size {
        fn total_lines(&self) -> usize {
            10
        }
        fn screen_lines(&self) -> usize {
            10
        }
        fn columns(&self) -> usize {
            40
        }
    }

    #[derive(Clone, Default)]
    struct Replies(Arc<Mutex<Vec<String>>>);

    impl EventListener for Replies {
        fn send_event(&self, event: Event) {
            if let Event::PtyWrite(text) = event {
                self.0.lock().unwrap().push(text);
            }
        }
    }

    #[test]
    fn endless_keyboard_protocol_pushes_through_the_shell_filter_do_not_crash_the_terminal() {
        let geometry = Geometry { columns: 40, lines: 10, cell_width: 10.0, cell_height: 20.0, scale: 1.0 };
        let mut filter = ShellFilter::new("t".into(), Arc::new(Mutex::new(geometry)), Arc::new(Mutex::new(ImageStore::default())));
        let mut filtered = Vec::new();
        filter.feed(&b"\x1b[>1u".repeat(5000), &mut filtered);
        filter.feed(b"\x1b[?1049h", &mut filtered);
        filter.feed(&b"\x1b[>1u".repeat(5000), &mut filtered);
        let mut term = Term::new(term_config(&Config::default()), &Size, Replies::default());
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, &filtered);
        assert!(term.mode().contains(term::TermMode::DISAMBIGUATE_ESC_CODES));
    }

    #[test]
    fn programs_can_turn_the_kitty_keyboard_protocol_on_and_off() {
        let replies = Replies::default();
        let mut term = Term::new(term_config(&Config::default()), &Size, replies.clone());
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, b"\x1b[?u");
        assert_eq!(replies.0.lock().unwrap().as_slice(), ["\x1b[?0u"]);
        parser.advance(&mut term, b"\x1b[>5u");
        assert!(term.mode().contains(term::TermMode::DISAMBIGUATE_ESC_CODES));
        assert!(term.mode().contains(term::TermMode::REPORT_ALTERNATE_KEYS));
        parser.advance(&mut term, b"\x1b[>1u\x1b[<99u");
        assert!(!term.mode().intersects(term::TermMode::KITTY_KEYBOARD_PROTOCOL));
    }
}
