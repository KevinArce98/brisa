use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use winit::event_loop::EventLoopProxy;

use crate::config::{self, Config};
use crate::emulator::{CursorShape, Emulator, Event, GridSize, Pty, Settings};
use crate::images::{Geometry, Images};
use crate::layout::PaneId;
use crate::saved_screen::Replay;
use crate::shell::{self, ShellKind};
use crate::shell_stream::{ShellEvent, ShellFilter};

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

pub fn settings(config: &Config) -> Settings {
    let cursor_shape = match config.cursor_shape {
        config::CursorShape::Bar => CursorShape::Beam,
        config::CursorShape::Block => CursorShape::Block,
        config::CursorShape::Underline => CursorShape::Underline,
    };
    Settings {
        scrollback: config.scrollback,
        cursor_shape,
        cursor_blinks: config.cursor_blinks,
        clipboard_read: config.clipboard_read,
        clipboard_write: config.clipboard_write,
        grapheme_clustering: config.grapheme_clustering,
    }
}

pub struct Session {
    pub term: Emulator,
    pty: Pty,
    pub size: GridSize,
    pub images: Arc<Mutex<Images>>,
    pub zsh: bool,
    pub kind: ShellKind,
    geometry: Arc<Mutex<Geometry>>,
}

fn handle_image_event(images: &Mutex<Images>, event: &Event) -> bool {
    let Event::DeleteImages { links, free } = event else { return false };
    if let Ok(mut images) = images.lock() {
        images.delete_placements(links, *free);
    }
    true
}

fn geometry(size: GridSize, scale: f32) -> Geometry {
    Geometry { columns: size.columns, lines: size.lines, cell_width: size.cell_width, cell_height: size.cell_height, scale }
}

impl Session {
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        config: &Config,
        size: GridSize,
        scale: f32,
        proxy: EventLoopProxy<UserEvent>,
        pane: PaneId,
        working_directory: Option<PathBuf>,
        token: &str,
        replay: Option<&Replay>,
    ) -> std::io::Result<Self> {
        let terminal_events = proxy.clone();
        let images = Arc::new(Mutex::new(Images::default()));
        let marked_images = images.clone();
        let term = Emulator::new(&settings(config), size, move |event| {
            if !handle_image_event(&marked_images, &event) {
                let _ = terminal_events.send_event(UserEvent::Terminal(pane, event));
            }
        });
        if let Some(replay) = replay {
            term.feed(replay.text.as_bytes());
        }
        let command = shell::launch(config, working_directory, token);
        let geometry = Arc::new(Mutex::new(geometry(size, scale)));
        let mut filter = ShellFilter::new(token.to_string(), geometry.clone(), images.clone());
        filter.set_language(config.resolved_language());
        if let Some(replay) = replay {
            filter.resume_after(replay.last_block);
        }
        let pty = term.spawn(
            command,
            size,
            pane,
            Box::new(move |input, output| {
                filter.feed(input, output);
                let events = filter.take_events();
                if !events.is_empty() {
                    let _ = proxy.send_event(UserEvent::Shell(pane, events));
                }
            }),
        )?;
        let kind = shell::kind(config);
        let zsh = kind == ShellKind::Zsh;
        Ok(Self { term, pty, size, images, zsh, kind, geometry })
    }

    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        self.pty.write(bytes);
    }

    pub fn resize(&mut self, size: GridSize, scale: f32) {
        if let Ok(mut current) = self.geometry.lock() {
            *current = geometry(size, scale);
        }
        if size == self.size {
            return;
        }
        self.size = size;
        self.term.resize(size);
        self.pty.resize(size);
    }

    pub fn shutdown(&self) {
        self.pty.shutdown();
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
    use crate::emulator::Mode;

    const SIZE: GridSize = GridSize { columns: 40, lines: 10, cell_width: 10.0, cell_height: 20.0 };

    fn recording() -> (Emulator, Arc<Mutex<Vec<String>>>) {
        let replies = Arc::new(Mutex::new(Vec::new()));
        let recorded = replies.clone();
        let term = Emulator::new(&settings(&Config::default()), SIZE, move |event| {
            if let Event::PtyWrite(text) = event {
                recorded.lock().unwrap().push(text);
            }
        });
        (term, replies)
    }

    #[test]
    fn kitty_deletes_by_position_go_through_the_core_and_free_the_pictures() {
        let images = Arc::new(Mutex::new(Images::default()));
        let shared = images.clone();
        let term = Emulator::new(&settings(&Config::default()), SIZE, move |event| {
            handle_image_event(&shared, &event);
        });
        let mut filter = ShellFilter::new("t".into(), Arc::new(Mutex::new(geometry(SIZE, 1.0))), images.clone());
        let mut feed = |bytes: &[u8]| {
            let mut filtered = Vec::new();
            filter.feed(bytes, &mut filtered);
            term.feed(&filtered);
            filter.take_events()
        };
        feed(b"\x1b_Ga=T,f=24,s=1,v=1,i=1;AAAA\x1b\\\x1b_Ga=T,f=24,s=1,v=1,i=2;AAAA\x1b\\");
        assert!(images.lock().unwrap().store.contains(1) && images.lock().unwrap().store.contains(2));
        feed(b"\x1b_Ga=d,d=P,x=2,y=1\x1b\\");
        assert!(images.lock().unwrap().store.contains(1) && !images.lock().unwrap().store.contains(2));
        let events = feed(b"\x1b_Ga=p,i=2\x1b\\\x1b_Ga=p,i=1,p=7\x1b\\");
        assert_eq!(
            events,
            [
                ShellEvent::Reply(b"\x1b_Gi=2;ENOENT:no image with this id or number\x1b\\".to_vec()),
                ShellEvent::Reply(b"\x1b_Gi=1,p=7;OK\x1b\\".to_vec()),
                ShellEvent::ImagesChanged
            ]
        );
        feed(b"\x1b[1;1H\x1b_Ga=d,d=c\x1b\\");
        assert!(!images.lock().unwrap().store.contains(1) && images.lock().unwrap().store.contains(3));
    }

    #[test]
    fn a_theme_change_reaches_programs_that_asked_for_color_scheme_updates() {
        let (term, replies) = recording();
        term.lock().set_color_scheme(false);
        assert!(replies.lock().unwrap().is_empty());
        term.feed(b"\x1b[?2031h");
        term.lock().set_color_scheme(true);
        assert_eq!(replies.lock().unwrap().as_slice(), ["\x1b[?997;1n"]);
    }

    #[test]
    fn endless_keyboard_protocol_pushes_through_the_shell_filter_do_not_crash_the_terminal() {
        let geometry = Geometry { columns: 40, lines: 10, cell_width: 10.0, cell_height: 20.0, scale: 1.0 };
        let mut filter = ShellFilter::new("t".into(), Arc::new(Mutex::new(geometry)), Arc::new(Mutex::new(Images::default())));
        let mut filtered = Vec::new();
        filter.feed(&b"\x1b[>1u".repeat(5000), &mut filtered);
        filter.feed(b"\x1b[?1049h", &mut filtered);
        filter.feed(&b"\x1b[>1u".repeat(5000), &mut filtered);
        let (term, _) = recording();
        term.feed(&filtered);
        assert_ne!(term.lock().mode().kitty_flags & Mode::KITTY_DISAMBIGUATE, 0);
    }

    #[test]
    fn programs_can_turn_the_kitty_keyboard_protocol_on_and_off() {
        let (term, replies) = recording();
        term.feed(b"\x1b[?u");
        assert_eq!(replies.lock().unwrap().as_slice(), ["\x1b[?0u"]);
        term.feed(b"\x1b[>5u");
        assert_eq!(term.lock().mode().kitty_flags, Mode::KITTY_DISAMBIGUATE | Mode::KITTY_ALTERNATE_KEYS);
        term.feed(b"\x1b[>1u\x1b[<99u");
        assert_eq!(term.lock().mode().kitty_flags, 0);
    }
}
