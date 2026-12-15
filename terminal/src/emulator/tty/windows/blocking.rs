use std::io::{self, Read, Write};
use std::marker::PhantomData;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::thread;

use piper::{Reader, Writer, pipe};
use polling::os::iocp::{CompletionPacket, PollerIocpExt};
use polling::{Event, PollMode, Poller};

#[derive(Clone, Copy)]
enum PipeEnd {
    Reader,
    Writer,
}

struct Interest {
    event: Event,
    poller: Arc<Poller>,
    mode: PollMode,
}

struct Registration {
    interest: Mutex<Option<Interest>>,
    end: PipeEnd,
}

impl Registration {
    fn new(end: PipeEnd) -> Arc<Self> {
        Arc::new(Self { interest: Mutex::new(None), end })
    }

    fn set(&self, interest: Option<Interest>) {
        if let Ok(mut current) = self.interest.lock() {
            *current = interest;
        }
    }
}

impl Wake for Registration {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        let Ok(mut current) = self.interest.lock() else { return };
        let Some(interest) = current.as_ref() else { return };
        let ready = match self.end {
            PipeEnd::Reader => interest.event.readable,
            PipeEnd::Writer => interest.event.writable,
        };
        if ready {
            let _ = interest.poller.post(CompletionPacket::new(interest.event));
            if matches!(interest.mode, PollMode::Oneshot | PollMode::EdgeOneshot) {
                *current = None;
            }
        }
    }
}

struct ThreadWaker(thread::Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

fn pump(name: &str, mut step: impl FnMut(&mut Context<'_>) -> Poll<io::Result<usize>> + Send + 'static) {
    let _ = thread::Builder::new().name(name.to_string()).spawn(move || {
        let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
        let mut context = Context::from_waker(&waker);
        loop {
            match step(&mut context) {
                Poll::Ready(Ok(0)) => return,
                Poll::Ready(Ok(_)) => {}
                Poll::Ready(Err(error)) if error.kind() == io::ErrorKind::Interrupted => {}
                Poll::Ready(Err(_)) => return,
                Poll::Pending => thread::park(),
            }
        }
    });
}

pub struct UnblockedReader<R> {
    registration: Arc<Registration>,
    pipe: Reader,
    first_register: bool,
    source: PhantomData<R>,
}

impl<R: Read + Send + 'static> UnblockedReader<R> {
    pub fn new(mut source: R, capacity: usize) -> Self {
        let (reader, mut writer) = pipe(capacity);
        pump("brisa-pty-reader", move |context| writer.poll_fill(context, &mut source));
        Self { registration: Registration::new(PipeEnd::Reader), pipe: reader, first_register: true, source: PhantomData }
    }

    pub fn register(&mut self, poller: &Arc<Poller>, event: Event, mode: PollMode) {
        self.registration.set(Some(Interest { event, poller: poller.clone(), mode }));
        if (!self.pipe.is_empty() && event.readable) || self.first_register {
            self.first_register = false;
            let _ = poller.post(CompletionPacket::new(event));
        }
    }

    pub fn deregister(&self) {
        self.registration.set(None);
    }
}

impl<R: Read + Send + 'static> Read for UnblockedReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let waker = Waker::from(self.registration.clone());
        match self.pipe.poll_drain_bytes(&mut Context::from_waker(&waker), buffer) {
            Poll::Pending => Err(io::ErrorKind::WouldBlock.into()),
            Poll::Ready(count) => Ok(count),
        }
    }
}

pub struct UnblockedWriter<W> {
    registration: Arc<Registration>,
    pipe: Writer,
    sink: PhantomData<W>,
}

impl<W: Write + Send + 'static> UnblockedWriter<W> {
    pub fn new(mut sink: W, capacity: usize) -> Self {
        let (mut reader, writer) = pipe(capacity);
        pump("brisa-pty-writer", move |context| reader.poll_drain(context, &mut sink));
        Self { registration: Registration::new(PipeEnd::Writer), pipe: writer, sink: PhantomData }
    }

    pub fn register(&self, poller: &Arc<Poller>, event: Event, mode: PollMode) {
        self.registration.set(Some(Interest { event, poller: poller.clone(), mode }));
        if !self.pipe.is_full() && event.writable {
            let _ = poller.post(CompletionPacket::new(event));
        }
    }

    pub fn deregister(&self) {
        self.registration.set(None);
    }
}

impl<W: Write + Send + 'static> Write for UnblockedWriter<W> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let waker = Waker::from(self.registration.clone());
        match self.pipe.poll_fill_bytes(&mut Context::from_waker(&waker), buffer) {
            Poll::Pending => Ok(0),
            Poll::Ready(count) => Ok(count),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
