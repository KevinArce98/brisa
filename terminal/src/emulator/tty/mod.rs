use std::io::{self, Read, Write};
use std::sync::Arc;

use polling::{Event, PollMode, Poller};

use super::GridSize;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use self::unix::{PTY_CHILD_EVENT_TOKEN, PTY_READ_WRITE_TOKEN, Pty, new};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::{PTY_CHILD_EVENT_TOKEN, PTY_READ_WRITE_TOKEN, Pty, new};

#[derive(Debug, PartialEq, Eq)]
pub enum ChildEvent {
    Exited,
}

pub trait EventedReadWrite {
    type Reader: Read;
    type Writer: Write;

    unsafe fn register(&mut self, poller: &Arc<Poller>, interest: Event, mode: PollMode) -> io::Result<()>;
    fn reregister(&mut self, poller: &Arc<Poller>, interest: Event, mode: PollMode) -> io::Result<()>;
    fn deregister(&mut self, poller: &Arc<Poller>) -> io::Result<()>;
    fn reader(&mut self) -> &mut Self::Reader;
    fn writer(&mut self) -> &mut Self::Writer;
}

pub trait EventedPty: EventedReadWrite {
    fn next_child_event(&mut self) -> Option<ChildEvent>;
}

pub trait OnResize {
    fn on_resize(&mut self, size: GridSize);
}
