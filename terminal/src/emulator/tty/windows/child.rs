use std::ffi::c_void;
use std::io::Error;
use std::ptr;
use std::sync::{Arc, Mutex, mpsc};

use polling::os::iocp::{CompletionPacket, PollerIocpExt};
use polling::{Event, Poller};
use windows_sys::Win32::Foundation::{BOOLEAN, CloseHandle, HANDLE};
use windows_sys::Win32::System::Threading::{
    INFINITE, RegisterWaitForSingleObject, UnregisterWait, WT_EXECUTEINWAITTHREAD, WT_EXECUTEONLYONCE,
};

use crate::emulator::tty::ChildEvent;

struct Interest {
    poller: Arc<Poller>,
    event: Event,
}

struct ExitSender {
    sender: mpsc::Sender<ChildEvent>,
    interest: Arc<Mutex<Option<Interest>>>,
}

extern "system" fn child_exited(context: *mut c_void, timed_out: BOOLEAN) {
    if timed_out != 0 {
        return;
    }
    let exit = unsafe { Box::from_raw(context as *mut ExitSender) };
    let _ = exit.sender.send(ChildEvent::Exited);
    if let Some(interest) = exit.interest.lock().ok().as_deref().and_then(Option::as_ref) {
        let _ = interest.poller.post(CompletionPacket::new(interest.event));
    }
}

pub struct ChildExitWatcher {
    wait_handle: HANDLE,
    process: HANDLE,
    receiver: mpsc::Receiver<ChildEvent>,
    interest: Arc<Mutex<Option<Interest>>>,
}

unsafe impl Send for ChildExitWatcher {}

impl ChildExitWatcher {
    pub fn new(process: HANDLE) -> Result<Self, Error> {
        let (sender, receiver) = mpsc::channel();
        let interest = Arc::new(Mutex::new(None));
        let context = Box::into_raw(Box::new(ExitSender { sender, interest: interest.clone() }));
        let mut wait_handle: HANDLE = ptr::null_mut();
        let registered = unsafe {
            RegisterWaitForSingleObject(
                &mut wait_handle,
                process,
                Some(child_exited),
                context.cast(),
                INFINITE,
                WT_EXECUTEINWAITTHREAD | WT_EXECUTEONLYONCE,
            )
        };
        if registered == 0 {
            drop(unsafe { Box::from_raw(context) });
            return Err(Error::last_os_error());
        }
        Ok(Self { wait_handle, process, receiver, interest })
    }

    pub fn receiver(&self) -> &mpsc::Receiver<ChildEvent> {
        &self.receiver
    }

    pub fn register(&self, poller: &Arc<Poller>, event: Event) {
        if let Ok(mut interest) = self.interest.lock() {
            *interest = Some(Interest { poller: poller.clone(), event });
        }
    }

    pub fn deregister(&self) {
        if let Ok(mut interest) = self.interest.lock() {
            *interest = None;
        }
    }
}

impl Drop for ChildExitWatcher {
    fn drop(&mut self) {
        unsafe {
            UnregisterWait(self.wait_handle);
            CloseHandle(self.process);
        }
    }
}
