use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Read};
use std::mem::{ManuallyDrop, MaybeUninit};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command as Process};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use polling::{Event, PollMode, Poller};
use signal_hook::SigId;
use signal_hook::consts::SIGCHLD;
use signal_hook::low_level::{pipe as signal_pipe, unregister};

use super::{ChildEvent, EventedPty, EventedReadWrite, OnResize};
use crate::emulator::{Command, GridSize};

pub const PTY_READ_WRITE_TOKEN: usize = 0;
pub const PTY_CHILD_EVENT_TOKEN: usize = 1;
const HANGUP_GRACE: Duration = Duration::from_secs(3);
const REAP_INTERVAL: Duration = Duration::from_millis(50);

pub struct Pty {
    child: Child,
    file: ManuallyDrop<File>,
    signals: UnixStream,
    signal_id: SigId,
}

fn window_size(size: GridSize) -> libc::winsize {
    let rows = size.lines as libc::c_ushort;
    let columns = size.columns as libc::c_ushort;
    libc::winsize {
        ws_row: rows,
        ws_col: columns,
        ws_xpixel: columns.saturating_mul(size.cell_width as libc::c_ushort),
        ws_ypixel: rows.saturating_mul(size.cell_height as libc::c_ushort),
    }
}

fn open_pair(size: GridSize) -> io::Result<(OwnedFd, OwnedFd)> {
    let mut controller: libc::c_int = -1;
    let mut user: libc::c_int = -1;
    let mut window = window_size(size);
    let result = unsafe {
        libc::openpty(&mut controller, &mut user, std::ptr::null_mut(), std::ptr::null_mut(), &raw mut window)
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    let (controller, user) = unsafe { (OwnedFd::from_raw_fd(controller), OwnedFd::from_raw_fd(user)) };
    for descriptor in [controller.as_raw_fd(), user.as_raw_fd()] {
        unsafe { libc::fcntl(descriptor, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    Ok((controller, user))
}

fn accept_utf8_input(descriptor: RawFd) {
    let mut settings = MaybeUninit::<libc::termios>::uninit();
    if unsafe { libc::tcgetattr(descriptor, settings.as_mut_ptr()) } != 0 {
        return;
    }
    let mut settings = unsafe { settings.assume_init() };
    settings.c_iflag |= libc::IUTF8;
    unsafe { libc::tcsetattr(descriptor, libc::TCSANOW, &settings) };
}

fn set_nonblocking(descriptor: RawFd) {
    unsafe { libc::fcntl(descriptor, libc::F_SETFL, libc::fcntl(descriptor, libc::F_GETFL, 0) | libc::O_NONBLOCK) };
}

struct Account {
    user: String,
    home: String,
}

impl Account {
    fn from_environment() -> io::Result<Self> {
        if let (Ok(user), Ok(home)) = (std::env::var("USER"), std::env::var("HOME")) {
            return Ok(Self { user, home });
        }
        let mut buffer = [0 as libc::c_char; 1024];
        let mut entry = MaybeUninit::<libc::passwd>::uninit();
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        let status = unsafe {
            libc::getpwuid_r(libc::getuid(), entry.as_mut_ptr(), buffer.as_mut_ptr(), buffer.len(), &mut found)
        };
        if status != 0 || found.is_null() {
            return Err(io::Error::other("could not find the current user"));
        }
        let entry = unsafe { entry.assume_init() };
        let text = |pointer: *const libc::c_char| unsafe { CStr::from_ptr(pointer).to_string_lossy().into_owned() };
        Ok(Self {
            user: std::env::var("USER").unwrap_or_else(|_| text(entry.pw_name)),
            home: std::env::var("HOME").unwrap_or_else(|_| text(entry.pw_dir)),
        })
    }
}

pub fn new(command: &Command, size: GridSize, window_id: u64) -> io::Result<Pty> {
    let (controller, user) = open_pair(size)?;
    let controller_descriptor = controller.as_raw_fd();
    let user_descriptor = user.as_raw_fd();
    accept_utf8_input(controller_descriptor);
    let account = Account::from_environment()?;
    let mut process = Process::new(&command.program);
    process.args(&command.args);
    process.stdin(user.try_clone()?);
    process.stderr(user.try_clone()?);
    process.stdout(user);
    process.env("USER", account.user);
    process.env("HOME", account.home);
    process.env("WINDOWID", window_id.to_string());
    for (key, value) in &command.env {
        process.env(key, value);
    }
    process.env_remove("XDG_ACTIVATION_TOKEN");
    process.env_remove("DESKTOP_STARTUP_ID");
    let directory =
        command.working_directory.as_ref().and_then(|path| CString::new(path.as_os_str().as_bytes()).ok());
    unsafe {
        process.pre_exec(move || {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            if let Some(directory) = directory.as_ref() {
                libc::chdir(directory.as_ptr());
            }
            if libc::ioctl(user_descriptor, libc::TIOCSCTTY as _, 0) != 0 {
                return Err(io::Error::last_os_error());
            }
            libc::close(user_descriptor);
            libc::close(controller_descriptor);
            for signal in [libc::SIGCHLD, libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM, libc::SIGALRM] {
                libc::signal(signal, libc::SIG_DFL);
            }
            Ok(())
        });
    }
    let (sender, signals) = UnixStream::pair()?;
    let signal_id = signal_pipe::register(SIGCHLD, sender)?;
    signals.set_nonblocking(true)?;
    match process.spawn() {
        Ok(child) => {
            set_nonblocking(controller_descriptor);
            Ok(Pty { child, file: ManuallyDrop::new(File::from(controller)), signals, signal_id })
        }
        Err(error) => {
            unregister(signal_id);
            Err(io::Error::new(error.kind(), format!("could not start {}: {error}", command.program)))
        }
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        unregister(self.signal_id);
        unsafe { ManuallyDrop::drop(&mut self.file) };
        if !matches!(self.child.try_wait(), Ok(None)) {
            return;
        }
        let pid = self.child.id() as libc::pid_t;
        unsafe { libc::kill(pid, libc::SIGHUP) };
        let reaper = thread::Builder::new().name("PTY reaper".into()).spawn(move || reap(pid));
        if reaper.is_err() {
            reap(pid);
        }
    }
}

fn reap(pid: libc::pid_t) {
    let deadline = Instant::now() + HANGUP_GRACE;
    let mut status = 0;
    loop {
        match unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) } {
            0 if Instant::now() < deadline => thread::sleep(REAP_INTERVAL),
            0 => {
                unsafe {
                    libc::kill(pid, libc::SIGKILL);
                    libc::waitpid(pid, &mut status, 0);
                }
                return;
            }
            -1 if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted => {}
            _ => return,
        }
    }
}

impl EventedReadWrite for Pty {
    type Reader = File;
    type Writer = File;

    unsafe fn register(&mut self, poller: &Arc<Poller>, mut interest: Event, mode: PollMode) -> io::Result<()> {
        interest.key = PTY_READ_WRITE_TOKEN;
        unsafe {
            poller.add_with_mode(&*self.file, interest, mode)?;
            poller.add_with_mode(&self.signals, Event::readable(PTY_CHILD_EVENT_TOKEN), PollMode::Level)
        }
    }

    fn reregister(&mut self, poller: &Arc<Poller>, mut interest: Event, mode: PollMode) -> io::Result<()> {
        interest.key = PTY_READ_WRITE_TOKEN;
        poller.modify_with_mode(&*self.file, interest, mode)?;
        poller.modify_with_mode(&self.signals, Event::readable(PTY_CHILD_EVENT_TOKEN), PollMode::Level)
    }

    fn deregister(&mut self, poller: &Arc<Poller>) -> io::Result<()> {
        poller.delete(&*self.file)?;
        poller.delete(&self.signals)
    }

    fn reader(&mut self) -> &mut File {
        &mut self.file
    }

    fn writer(&mut self) -> &mut File {
        &mut self.file
    }
}

impl EventedPty for Pty {
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        let mut signal = [0u8; 1];
        if self.signals.read(&mut signal).is_err() {
            return None;
        }
        match self.child.try_wait() {
            Ok(Some(_)) => Some(ChildEvent::Exited),
            Ok(None) | Err(_) => None,
        }
    }
}

impl OnResize for Pty {
    fn on_resize(&mut self, size: GridSize) {
        let window = window_size(size);
        unsafe { libc::ioctl(self.file.as_raw_fd(), libc::TIOCSWINSZ, &window as *const libc::winsize) };
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn dropping_the_pty_does_not_wait_for_a_child_that_ignores_hangup() {
        let command = Command {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), "trap '' HUP; printf ready; sleep 6".into()],
            working_directory: None,
            env: HashMap::new(),
        };
        let size = GridSize { columns: 40, lines: 10, cell_width: 10.0, cell_height: 20.0 };
        let mut pty = new(&command, size, 0).expect("spawn the shell");
        let mut ready = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready.ends_with(b"ready") {
            assert!(Instant::now() < deadline, "the child never became ready");
            let mut buffer = [0; 64];
            match pty.reader().read(&mut buffer) {
                Ok(count) => ready.extend_from_slice(&buffer[..count]),
                Err(_) => thread::sleep(REAP_INTERVAL),
            }
        }
        let pid = pty.child.id() as libc::pid_t;
        let started = Instant::now();
        drop(pty);
        assert!(started.elapsed() < Duration::from_secs(1));
        let deadline = Instant::now() + HANGUP_GRACE + Duration::from_secs(5);
        while unsafe { libc::kill(pid, 0) } == 0 {
            assert!(Instant::now() < deadline, "the child was neither killed nor reaped");
            thread::sleep(REAP_INTERVAL);
        }
    }
}
