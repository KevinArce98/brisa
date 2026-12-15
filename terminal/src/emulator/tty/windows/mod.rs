mod blocking;
mod child;
mod conpty;

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::iter::once;
use std::os::windows::ffi::OsStrExt;
use std::sync::Arc;
use std::sync::mpsc::TryRecvError;

use polling::{Event, PollMode, Poller};

use self::blocking::{UnblockedReader, UnblockedWriter};
use self::child::ChildExitWatcher;
use self::conpty::Conpty;
use super::{ChildEvent, EventedPty, EventedReadWrite, OnResize};
use crate::emulator::{Command, GridSize};

pub use self::conpty::new;

pub const PTY_CHILD_EVENT_TOKEN: usize = 1;
pub const PTY_READ_WRITE_TOKEN: usize = 2;

pub struct Pty {
    conpty: Conpty,
    output: UnblockedReader<File>,
    input: UnblockedWriter<File>,
    child_watcher: ChildExitWatcher,
}

fn with_key(mut event: Event, key: usize) -> Event {
    event.key = key;
    event
}

impl EventedReadWrite for Pty {
    type Reader = UnblockedReader<File>;
    type Writer = UnblockedWriter<File>;

    unsafe fn register(&mut self, poller: &Arc<Poller>, interest: Event, mode: PollMode) -> io::Result<()> {
        self.reregister(poller, interest, mode)
    }

    fn reregister(&mut self, poller: &Arc<Poller>, interest: Event, mode: PollMode) -> io::Result<()> {
        self.input.register(poller, with_key(interest, PTY_READ_WRITE_TOKEN), mode);
        self.output.register(poller, with_key(interest, PTY_READ_WRITE_TOKEN), mode);
        self.child_watcher.register(poller, with_key(interest, PTY_CHILD_EVENT_TOKEN));
        Ok(())
    }

    fn deregister(&mut self, _poller: &Arc<Poller>) -> io::Result<()> {
        self.input.deregister();
        self.output.deregister();
        self.child_watcher.deregister();
        Ok(())
    }

    fn reader(&mut self) -> &mut Self::Reader {
        &mut self.output
    }

    fn writer(&mut self) -> &mut Self::Writer {
        &mut self.input
    }
}

impl EventedPty for Pty {
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        match self.child_watcher.receiver().try_recv() {
            Ok(event) => Some(event),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(ChildEvent::Exited),
        }
    }
}

impl OnResize for Pty {
    fn on_resize(&mut self, size: GridSize) {
        self.conpty.resize(size);
    }
}

fn push_escaped_argument(line: &mut String, argument: &str) {
    let quote = argument.is_empty() || argument.contains([' ', '\t']);
    if quote {
        line.push('"');
    }
    let mut backslashes = 0;
    for character in argument.chars() {
        if character == '\\' {
            backslashes += 1;
        } else {
            if character == '"' {
                line.extend((0..=backslashes).map(|_| '\\'));
            }
            backslashes = 0;
        }
        line.push(character);
    }
    if quote {
        line.extend((0..backslashes).map(|_| '\\'));
        line.push('"');
    }
}

fn command_line(command: &Command) -> String {
    let mut line = String::new();
    push_escaped_argument(&mut line, &command.program);
    for argument in &command.args {
        line.push(' ');
        push_escaped_argument(&mut line, argument);
    }
    line
}

fn wide<S: AsRef<OsStr> + ?Sized>(value: &S) -> Vec<u16> {
    value.as_ref().encode_wide().chain(once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_quoted_the_way_windows_splits_them() {
        let cases = [
            ("abc", "abc"),
            ("", "\"\""),
            (" ", "\" \""),
            ("ab c", "\"ab c\""),
            ("ab\tc", "\"ab\tc\""),
            ("ab\\c", "ab\\c"),
            ("ab\"c", "ab\\\"c"),
            ("\"", "\\\""),
            ("a\"b\"c", "a\\\"b\\\"c"),
            ("ab \"c", "\"ab \\\"c\""),
            ("a \"b\" c", "\"a \\\"b\\\" c\""),
            ("C:\\Program Files\\", "\"C:\\Program Files\\\\\""),
            ("C:\\Program Files\\a.txt", "\"C:\\Program Files\\a.txt\""),
        ];
        for (argument, expected) in cases {
            let mut line = String::new();
            push_escaped_argument(&mut line, argument);
            assert_eq!(line, expected, "argument {argument:?}");
        }
    }

    #[test]
    fn a_program_path_with_spaces_is_quoted() {
        let command = Command {
            program: "C:\\Program Files\\PowerShell\\7\\pwsh.exe".into(),
            args: vec!["-NoLogo".into()],
            working_directory: None,
            env: Default::default(),
        };
        assert_eq!(command_line(&command), "\"C:\\Program Files\\PowerShell\\7\\pwsh.exe\" -NoLogo");
    }
}
