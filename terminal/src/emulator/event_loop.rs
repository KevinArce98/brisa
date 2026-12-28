use std::borrow::Cow;
use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use polling::{Event as PollingEvent, Events, PollMode, Poller};

use super::tty::{ChildEvent, EventedPty, OnResize, PTY_CHILD_EVENT_TOKEN, PTY_READ_WRITE_TOKEN};
use super::{Event, GridSize};

const READ_BUFFER_SIZE: usize = 0x10_0000;
const MAX_BYTES_PER_BATCH: usize = u16::MAX as usize;
const MAX_BATCHES_DRAINED_AT_EXIT: usize = 64;

enum Message {
    Input(Cow<'static, [u8]>),
    Resize(GridSize),
    Shutdown,
}

pub(super) struct Sender {
    messages: mpsc::Sender<Message>,
    poller: Arc<Poller>,
}

impl Sender {
    pub(super) fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        if !bytes.is_empty() {
            self.send(Message::Input(bytes));
        }
    }

    pub(super) fn resize(&self, size: GridSize) {
        self.send(Message::Resize(size));
    }

    pub(super) fn shutdown(&self) {
        self.send(Message::Shutdown);
    }

    fn send(&self, message: Message) {
        if self.messages.send(message).is_ok() {
            let _ = self.poller.notify();
        }
    }
}

pub(super) fn spawn<Pty>(pty: Pty, parse: impl FnMut(&[u8]) + Send + 'static, notify: impl Fn(Event) + Send + 'static) -> io::Result<Sender>
where
    Pty: EventedPty + OnResize + Send + 'static,
{
    let poller = Arc::new(Poller::new()?);
    let (messages, receiver) = mpsc::channel();
    let event_loop = EventLoop {
        pty,
        parse,
        notify,
        poller: poller.clone(),
        messages: receiver,
        buffer: vec![0; READ_BUFFER_SIZE],
        pending: VecDeque::new(),
        written: 0,
    };
    thread::Builder::new().name("PTY reader".into()).spawn(move || event_loop.run())?;
    Ok(Sender { messages, poller })
}

#[derive(PartialEq, Eq)]
enum Input {
    Received,
    BatchFull,
    Idle,
    Ended,
}

#[derive(PartialEq, Eq)]
enum Stop {
    Requested,
    Closed,
}

struct EventLoop<Pty, Parse, Notify> {
    pty: Pty,
    parse: Parse,
    notify: Notify,
    poller: Arc<Poller>,
    messages: Receiver<Message>,
    buffer: Vec<u8>,
    pending: VecDeque<Cow<'static, [u8]>>,
    written: usize,
}

impl<Pty, Parse, Notify> EventLoop<Pty, Parse, Notify>
where
    Pty: EventedPty + OnResize,
    Parse: FnMut(&[u8]),
    Notify: Fn(Event),
{
    fn run(mut self) {
        if self.serve() == Stop::Closed {
            (self.notify)(Event::Exit);
            (self.notify)(Event::Wakeup);
        }
    }

    fn serve(&mut self) -> Stop {
        let mut interest = PollingEvent::readable(0);
        if unsafe { self.pty.register(&self.poller, interest, PollMode::Level) }.is_err() {
            return Stop::Closed;
        }
        let stop = self.poll(&mut interest);
        let _ = self.pty.deregister(&self.poller);
        stop
    }

    fn poll(&mut self, interest: &mut PollingEvent) -> Stop {
        let mut events = Events::new();
        let mut registered = *interest;
        let mut output_left = false;
        loop {
            events.clear();
            if let Err(error) = self.poller.wait(&mut events, output_left.then_some(Duration::ZERO)) {
                if error.kind() == ErrorKind::Interrupted {
                    continue;
                }
                return Stop::Closed;
            }
            if let Some(stop) = self.receive_messages() {
                return stop;
            }
            let mut readable = std::mem::take(&mut output_left);
            let mut writable = false;
            for event in events.iter() {
                match event.key {
                    PTY_CHILD_EVENT_TOKEN => {
                        if let Some(ChildEvent::Exited) = self.pty.next_child_event() {
                            if interest.readable {
                                self.drain();
                            }
                            return Stop::Closed;
                        }
                    }
                    PTY_READ_WRITE_TOKEN => {
                        if event.is_interrupt() {
                            continue;
                        }
                        readable |= event.readable;
                        writable |= event.writable;
                    }
                    _ => {}
                }
            }
            if readable && interest.readable {
                match self.read() {
                    Ok(Input::BatchFull) => output_left = true,
                    Ok(Input::Received | Input::Idle) => {}
                    Ok(Input::Ended) => interest.readable = false,
                    Err(error) if client_hung_up(&error) => interest.readable = false,
                    Err(_) => return Stop::Closed,
                }
            }
            if writable && self.write().is_err() {
                return Stop::Closed;
            }
            interest.writable = !self.pending.is_empty();
            if interest.readable != registered.readable || interest.writable != registered.writable {
                registered = *interest;
                if self.pty.reregister(&self.poller, *interest, PollMode::Level).is_err() {
                    return Stop::Closed;
                }
            }
        }
    }

    fn receive_messages(&mut self) -> Option<Stop> {
        loop {
            match self.messages.try_recv() {
                Ok(Message::Input(bytes)) => self.pending.push_back(bytes),
                Ok(Message::Resize(size)) => self.pty.on_resize(size),
                Ok(Message::Shutdown) | Err(TryRecvError::Disconnected) => return Some(Stop::Requested),
                Err(TryRecvError::Empty) => return None,
            }
        }
    }

    fn read(&mut self) -> io::Result<Input> {
        let mut processed = 0;
        let mut ended = false;
        while processed < MAX_BYTES_PER_BATCH {
            match self.pty.reader().read(&mut self.buffer) {
                Ok(0) => {
                    ended = true;
                    break;
                }
                Ok(count) => {
                    (self.parse)(&self.buffer[..count]);
                    processed += count;
                }
                Err(error) if interrupted_or_would_block(&error) => break,
                Err(error) => {
                    if processed > 0 {
                        (self.notify)(Event::Wakeup);
                    }
                    return Err(error);
                }
            }
        }
        if processed > 0 {
            (self.notify)(Event::Wakeup);
        }
        Ok(if ended {
            Input::Ended
        } else if processed >= MAX_BYTES_PER_BATCH {
            Input::BatchFull
        } else if processed > 0 {
            Input::Received
        } else {
            Input::Idle
        })
    }

    fn drain(&mut self) {
        for _ in 0..MAX_BATCHES_DRAINED_AT_EXIT {
            if !matches!(self.read(), Ok(Input::Received | Input::BatchFull)) {
                return;
            }
        }
    }

    fn write(&mut self) -> io::Result<()> {
        while let Some(bytes) = self.pending.front() {
            match self.pty.writer().write(&bytes[self.written..]) {
                Ok(0) => break,
                Ok(count) => {
                    self.written += count;
                    if self.written == bytes.len() {
                        self.pending.pop_front();
                        self.written = 0;
                    }
                }
                Err(error) if interrupted_or_would_block(&error) => break,
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

fn interrupted_or_would_block(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock)
}

#[cfg(target_os = "linux")]
fn client_hung_up(error: &io::Error) -> bool {
    error.raw_os_error() == Some(libc::EIO)
}

#[cfg(not(target_os = "linux"))]
fn client_hung_up(_: &io::Error) -> bool {
    false
}

#[cfg(all(test, unix))]
mod tests {
    use std::collections::HashMap;
    use std::io::{self, ErrorKind, Read, Write};
    use std::os::unix::net::UnixStream;
    use std::sync::Arc;
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
    use std::thread;
    use std::time::{Duration, Instant};

    use polling::{Event as PollingEvent, PollMode, Poller};

    use super::MAX_BYTES_PER_BATCH;
    use crate::emulator::pty::spawn_native;
    use crate::emulator::tty::{ChildEvent, EventedPty, EventedReadWrite, OnResize, PTY_READ_WRITE_TOKEN};
    use crate::emulator::{Command, Event, GridSize, Pty};

    const SIZE: GridSize = GridSize { columns: 40, lines: 10, cell_width: 10.0, cell_height: 20.0 };
    const PATIENCE: Duration = Duration::from_secs(10);
    const LARGEST_FILTERED_READ: usize = 64 * 1024;

    enum Output {
        Bytes(Vec<u8>),
        Event(Event),
    }

    #[derive(Default)]
    struct Transcript {
        bytes: Vec<u8>,
        unannounced: usize,
        largest_batch: usize,
        wakeups: usize,
        exits: usize,
        finished: bool,
    }

    impl Transcript {
        fn record(&mut self, output: Output) {
            match output {
                Output::Bytes(bytes) => {
                    self.unannounced += bytes.len();
                    self.bytes.extend(bytes);
                }
                Output::Event(Event::Wakeup) => {
                    self.largest_batch = self.largest_batch.max(self.unannounced);
                    self.unannounced = 0;
                    self.wakeups += 1;
                }
                Output::Event(Event::Exit) => self.exits += 1,
                Output::Event(_) => {}
            }
        }

        fn line_count(&self) -> usize {
            self.bytes.iter().filter(|&&byte| byte == b'\n').count()
        }
    }

    struct Session {
        pty: Pty,
        output: Receiver<Output>,
        transcript: Transcript,
    }

    impl Session {
        fn spawn(script: &str) -> Self {
            Self::spawn_with_parse_delay(script, Duration::ZERO)
        }

        fn spawn_with_parse_delay(script: &str, delay_per_chunk: Duration) -> Self {
            let (bytes, output) = mpsc::channel();
            let events = bytes.clone();
            let command =
                Command { program: "/bin/sh".into(), args: vec!["-c".into(), script.into()], working_directory: None, env: HashMap::new() };
            let pty = spawn_native(
                command,
                SIZE,
                0,
                Box::new(|input, output| output.extend_from_slice(input)),
                move |chunk| {
                    thread::sleep(delay_per_chunk);
                    let _ = bytes.send(Output::Bytes(chunk.to_vec()));
                },
                move |event| {
                    let _ = events.send(Output::Event(event));
                },
            )
            .expect("spawn the command through the native event loop");
            Self { pty, output, transcript: Transcript::default() }
        }

        fn wait_until(&mut self, condition: impl Fn(&Transcript) -> bool) {
            let deadline = Instant::now() + PATIENCE;
            while !condition(&self.transcript) {
                assert!(!self.transcript.finished, "the event loop ended before the expected output");
                match self.output.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                    Ok(output) => self.transcript.record(output),
                    Err(RecvTimeoutError::Disconnected) => self.transcript.finished = true,
                    Err(RecvTimeoutError::Timeout) => panic!("timed out waiting for the event loop"),
                }
            }
        }

        fn text(&self) -> String {
            String::from_utf8_lossy(&self.transcript.bytes).into_owned()
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            self.pty.shutdown();
        }
    }

    struct UnreadOutput(usize);

    impl Read for UnreadOutput {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let count = self.0.min(4096).min(buffer.len());
            self.0 -= count;
            if count == 0 { Err(ErrorKind::WouldBlock.into()) } else { Ok(count) }
        }
    }

    struct PtyThatAnnouncesOutputOnce {
        output: UnreadOutput,
        input: io::Sink,
        announcement: UnixStream,
        _announcer: UnixStream,
    }

    impl PtyThatAnnouncesOutputOnce {
        fn new(output: usize) -> Self {
            let (announcement, mut announcer) = UnixStream::pair().unwrap();
            announcer.write_all(b"!").unwrap();
            Self { output: UnreadOutput(output), input: io::sink(), announcement, _announcer: announcer }
        }
    }

    impl EventedReadWrite for PtyThatAnnouncesOutputOnce {
        type Reader = UnreadOutput;
        type Writer = io::Sink;

        unsafe fn register(&mut self, poller: &Arc<Poller>, _: PollingEvent, _: PollMode) -> io::Result<()> {
            unsafe { poller.add_with_mode(&self.announcement, PollingEvent::readable(PTY_READ_WRITE_TOKEN), PollMode::Oneshot) }
        }

        fn reregister(&mut self, _: &Arc<Poller>, _: PollingEvent, _: PollMode) -> io::Result<()> {
            Ok(())
        }

        fn deregister(&mut self, poller: &Arc<Poller>) -> io::Result<()> {
            poller.delete(&self.announcement)
        }

        fn reader(&mut self) -> &mut UnreadOutput {
            &mut self.output
        }

        fn writer(&mut self) -> &mut io::Sink {
            &mut self.input
        }
    }

    impl EventedPty for PtyThatAnnouncesOutputOnce {
        fn next_child_event(&mut self) -> Option<ChildEvent> {
            None
        }
    }

    impl OnResize for PtyThatAnnouncesOutputOnce {
        fn on_resize(&mut self, _: GridSize) {}
    }

    #[test]
    fn output_left_by_a_full_batch_is_read_without_another_announcement() {
        let total = MAX_BYTES_PER_BATCH * 7 / 2;
        let (parsed, chunks) = mpsc::channel();
        let parse = move |chunk: &[u8]| parsed.send(chunk.len()).unwrap_or_default();
        let sender = super::spawn(PtyThatAnnouncesOutputOnce::new(total), parse, |_| {}).unwrap();
        let mut read = 0;
        while read < total {
            read += chunks.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| panic!("stopped after {read} of {total} bytes"));
        }
        sender.shutdown();
    }

    #[test]
    fn output_is_parsed_announced_with_a_wakeup_and_the_exit_is_reported_once() {
        let mut session = Session::spawn("printf hello; read line");
        session.wait_until(|transcript| transcript.bytes.starts_with(b"hello") && transcript.unannounced == 0);
        assert!(session.transcript.wakeups > 0);
        session.pty.write(b"\n".to_vec());
        session.wait_until(|transcript| transcript.finished);
        assert!(session.text().starts_with("hello"));
        assert_eq!(session.transcript.exits, 1);
    }

    #[test]
    fn input_reaches_the_child_and_both_the_echo_and_its_answer_come_back() {
        let mut session = Session::spawn("exec cat");
        session.pty.write(b"brisa\n".to_vec());
        session.wait_until(|transcript| transcript.line_count() == 2);
        assert_eq!(session.text(), "brisa\r\nbrisa\r\n");
    }

    #[test]
    fn input_larger_than_the_pty_buffers_is_written_completely_and_in_order() {
        let mut session = Session::spawn("stty raw -echo; printf ready; exec cat");
        session.wait_until(|transcript| transcript.bytes == b"ready");
        let input: Vec<u8> = (0..256 * 1024).map(|index| b'a' + (index % 26) as u8).collect();
        session.pty.write(input.clone());
        session.wait_until(|transcript| transcript.bytes.len() >= b"ready".len() + input.len());
        assert!(session.transcript.bytes[b"ready".len()..] == input[..]);
    }

    #[test]
    fn a_flood_of_output_arrives_complete_in_order_and_in_bounded_batches() {
        let mut session = Session::spawn_with_parse_delay(
            "stty -opost; awk 'BEGIN { for (line = 1; line <= 600000; line++) print line }'; read line",
            Duration::from_micros(200),
        );
        let expected: String = (1..=600_000).map(|line| format!("{line}\n")).collect();
        session.wait_until(|transcript| transcript.bytes.len() >= expected.len() && transcript.unannounced == 0);
        assert!(session.transcript.bytes == expected.as_bytes());
        assert!(session.transcript.largest_batch < MAX_BYTES_PER_BATCH + LARGEST_FILTERED_READ);
    }

    #[test]
    fn output_written_right_before_the_child_exits_is_not_lost() {
        let mut session = Session::spawn_with_parse_delay("stty -opost; head -c 300000 /dev/zero | tr '\\0' x", Duration::from_millis(2));
        session.wait_until(|transcript| transcript.finished);
        assert_eq!(session.transcript.bytes.len(), 300_000);
        assert_eq!(session.transcript.exits, 1);
    }

    #[test]
    fn a_resize_reaches_the_child_before_later_input() {
        let mut session = Session::spawn("stty size; read line; stty size; read line");
        session.wait_until(|transcript| transcript.line_count() == 1);
        session.pty.resize(GridSize { columns: 120, lines: 33, ..SIZE });
        session.pty.write(b"\n".to_vec());
        session.wait_until(|transcript| transcript.line_count() == 3);
        assert_eq!(session.text(), "10 40\r\n\r\n33 120\r\n");
    }

    #[test]
    fn shutdown_ends_the_loop_promptly_without_reporting_an_exit() {
        let mut session = Session::spawn("exec cat");
        let started = Instant::now();
        session.pty.shutdown();
        session.wait_until(|transcript| transcript.finished);
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(session.transcript.exits, 0);
    }
}
