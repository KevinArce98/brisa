use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::Arc;

use polling::{Event as PollingEvent, PollMode, Poller};

use super::tty::{self, ChildEvent, EventedPty, EventedReadWrite, OnResize};
use super::{Backend, Emulator, Event, GridSize, event_loop};

pub struct Command {
    pub program: String,
    pub args: Vec<String>,
    pub working_directory: Option<PathBuf>,
    pub env: HashMap<String, String>,
}

pub type Filter = Box<dyn FnMut(&[u8], &mut Vec<u8>) + Send>;

pub struct Pty {
    sender: event_loop::Sender,
}

impl Pty {
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        self.sender.write(bytes);
    }

    pub fn resize(&self, size: GridSize) {
        self.sender.resize(size);
    }

    pub fn shutdown(&self) {
        self.sender.shutdown();
    }
}

impl Emulator {
    pub fn spawn(&self, command: Command, size: GridSize, id: u64, filter: Filter) -> io::Result<Pty> {
        let (terminal, listener) = match &self.backend {
            #[cfg(test)]
            Backend::Alacritty { .. } => return Err(io::Error::other("alacritty panes cannot run a shell")),
            Backend::Native { terminal, listener } => (terminal.clone(), listener.clone()),
        };
        let notify = listener.clone();
        let parse = move |bytes: &[u8]| {
            let events = {
                let mut terminal = terminal.lock_unfair();
                terminal.advance(bytes);
                terminal.take_events()
            };
            for event in events {
                (listener.0)(event);
            }
        };
        spawn_native(command, size, id, filter, parse, move |event| (notify.0)(event))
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
    let pty = FilteredPty::new(tty::new(&command, size, id)?, filter);
    Ok(Pty { sender: event_loop::spawn(pty, parse, events)? })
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
    fn on_resize(&mut self, size: GridSize) {
        self.reader.pty.on_resize(size);
    }
}
