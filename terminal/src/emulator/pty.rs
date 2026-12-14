use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::Arc;

use alacritty_terminal::event::{OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::tty::{self, ChildEvent, EventedPty, EventedReadWrite, Options, Shell};
use polling::{Event, PollMode, Poller};

use super::{Backend, Emulator, GridSize};

pub struct Command {
    pub program: String,
    pub args: Vec<String>,
    pub working_directory: Option<PathBuf>,
    pub env: HashMap<String, String>,
}

pub type Filter = Box<dyn FnMut(&[u8], &mut Vec<u8>) + Send>;

pub struct Pty {
    sender: EventLoopSender,
}

impl Pty {
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        if bytes.is_empty() {
            return;
        }
        let _ = self.sender.send(Msg::Input(bytes));
    }

    pub fn resize(&self, size: GridSize) {
        let _ = self.sender.send(Msg::Resize(size.window_size()));
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(Msg::Shutdown);
    }
}

impl Emulator {
    pub fn spawn(&self, command: Command, size: GridSize, id: u64, filter: Filter) -> io::Result<Pty> {
        let options = Options {
            shell: Some(Shell::new(command.program, command.args)),
            working_directory: command.working_directory,
            drain_on_exit: false,
            env: command.env,
            #[cfg(windows)]
            escape_args: true,
        };
        let Backend::Alacritty { term, listener } = &self.backend else {
            return Err(io::Error::other("the Brisa engine cannot run a shell yet"));
        };
        let pty = FilteredPty::new(tty::new(&options, size.window_size(), id)?, filter);
        let event_loop = EventLoop::new(term.clone(), listener.clone(), pty, false, false)?;
        let sender = event_loop.channel();
        event_loop.spawn();
        Ok(Pty { sender })
    }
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

    unsafe fn register(&mut self, poll: &Arc<Poller>, interest: Event, mode: PollMode) -> io::Result<()> {
        unsafe { self.reader.pty.register(poll, interest, mode) }
    }

    fn reregister(&mut self, poll: &Arc<Poller>, interest: Event, mode: PollMode) -> io::Result<()> {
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
