use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::Arc;

use alacritty_terminal::event::{OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::tty::{self, ChildEvent, EventedPty, EventedReadWrite, Options, Shell};
use polling::{Event as PollingEvent, PollMode, Poller};

use super::{Backend, Emulator, Event, GridSize, event_loop};

pub struct Command {
    pub program: String,
    pub args: Vec<String>,
    pub working_directory: Option<PathBuf>,
    pub env: HashMap<String, String>,
}

pub type Filter = Box<dyn FnMut(&[u8], &mut Vec<u8>) + Send>;

enum Channel {
    Alacritty(EventLoopSender),
    Native(event_loop::Sender),
}

pub struct Pty {
    channel: Channel,
}

impl Pty {
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        if bytes.is_empty() {
            return;
        }
        match &self.channel {
            Channel::Alacritty(sender) => {
                let _ = sender.send(Msg::Input(bytes));
            }
            Channel::Native(sender) => sender.write(bytes),
        }
    }

    pub fn resize(&self, size: GridSize) {
        match &self.channel {
            Channel::Alacritty(sender) => {
                let _ = sender.send(Msg::Resize(size.window_size()));
            }
            Channel::Native(sender) => sender.resize(size),
        }
    }

    pub fn shutdown(&self) {
        match &self.channel {
            Channel::Alacritty(sender) => {
                let _ = sender.send(Msg::Shutdown);
            }
            Channel::Native(sender) => sender.shutdown(),
        }
    }
}

impl Emulator {
    pub fn spawn(&self, command: Command, size: GridSize, id: u64, filter: Filter) -> io::Result<Pty> {
        match &self.backend {
            Backend::Alacritty { term, listener } => {
                let pty = open(command, size, id, filter)?;
                let event_loop = EventLoop::new(term.clone(), listener.clone(), pty, false, false)?;
                let sender = event_loop.channel();
                event_loop.spawn();
                Ok(Pty { channel: Channel::Alacritty(sender) })
            }
            Backend::Native { terminal, listener } => {
                let terminal = terminal.clone();
                let parsed = listener.clone();
                let notify = listener.clone();
                let parse = move |bytes: &[u8]| {
                    let events = {
                        let mut terminal = terminal.lock_unfair();
                        terminal.advance(bytes);
                        terminal.take_events()
                    };
                    for event in events {
                        (parsed.0)(event);
                    }
                };
                spawn_native(command, size, id, filter, parse, move |event| (notify.0)(event))
            }
        }
    }
}

pub(super) fn spawn_native(
    command: Command,
    size: GridSize,
    id: u64,
    filter: Filter,
    parse: impl FnMut(&[u8]) + Send + 'static,
    events: impl Fn(Event) + Send + 'static,
) -> io::Result<Pty> {
    let pty = open(command, size, id, filter)?;
    let sender = event_loop::spawn(pty, parse, events)?;
    Ok(Pty { channel: Channel::Native(sender) })
}

fn open(command: Command, size: GridSize, id: u64, filter: Filter) -> io::Result<FilteredPty> {
    let options = Options {
        shell: Some(Shell::new(command.program, command.args)),
        working_directory: command.working_directory,
        drain_on_exit: false,
        env: command.env,
        #[cfg(windows)]
        escape_args: true,
    };
    Ok(FilteredPty::new(tty::new(&options, size.window_size(), id)?, filter))
}

struct FilteredReader {
    pty: tty::Pty,
    filter: Filter,
    raw: Vec<u8>,
    pending: Vec<u8>,
    offset: usize,
}

impl Read for FilteredReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.offset < self.pending.len() {
                let count = buffer.len().min(self.pending.len() - self.offset);
                buffer[..count].copy_from_slice(&self.pending[self.offset..self.offset + count]);
                self.offset += count;
                return Ok(count);
            }
            let got = self.pty.reader().read(&mut self.raw)?;
            if got == 0 {
                return Ok(0);
            }
            self.pending.clear();
            self.offset = 0;
            (self.filter)(&self.raw[..got], &mut self.pending);
        }
    }
}

struct FilteredPty {
    reader: FilteredReader,
}

impl FilteredPty {
    fn new(pty: tty::Pty, filter: Filter) -> Self {
        Self { reader: FilteredReader { pty, filter, raw: vec![0; 64 * 1024], pending: Vec::new(), offset: 0 } }
    }
}

impl EventedReadWrite for FilteredPty {
    type Reader = FilteredReader;
    type Writer = <tty::Pty as EventedReadWrite>::Writer;

    unsafe fn register(&mut self, poll: &Arc<Poller>, interest: PollingEvent, mode: PollMode) -> io::Result<()> {
        unsafe { self.reader.pty.register(poll, interest, mode) }
    }

    fn reregister(&mut self, poll: &Arc<Poller>, interest: PollingEvent, mode: PollMode) -> io::Result<()> {
        self.reader.pty.reregister(poll, interest, mode)
    }

    fn deregister(&mut self, poll: &Arc<Poller>) -> io::Result<()> {
        self.reader.pty.deregister(poll)
    }

    fn reader(&mut self) -> &mut Self::Reader {
        &mut self.reader
    }

    fn writer(&mut self) -> &mut Self::Writer {
        self.reader.pty.writer()
    }
}

impl EventedPty for FilteredPty {
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        self.reader.pty.next_child_event()
    }
}

impl OnResize for FilteredPty {
    fn on_resize(&mut self, window_size: WindowSize) {
        self.reader.pty.on_resize(window_size);
    }
}
