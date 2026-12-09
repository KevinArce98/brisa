#[cfg(any(not(target_os = "macos"), test))]
use crate::shell_stream::Progress;

#[cfg(any(not(target_os = "macos"), test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Clear,
    Normal(u8),
    Error(u8),
    Paused(u8),
    Indeterminate,
}

#[cfg(any(not(target_os = "macos"), test))]
pub fn state(progress: Option<Progress>) -> State {
    match progress {
        None => State::Clear,
        Some(Progress { percent: None, error: false, paused: false }) => State::Indeterminate,
        Some(Progress { error: true, percent, .. }) => State::Error(percent.unwrap_or(100)),
        Some(Progress { paused: true, percent, .. }) => State::Paused(percent.unwrap_or(100)),
        Some(Progress { percent: Some(percent), .. }) => State::Normal(percent),
    }
}

#[cfg(windows)]
pub fn taskbar(window: &winit::window::Window, progress: Option<Progress>) {
    use std::cell::RefCell;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
    use windows::Win32::UI::Shell::{
        ITaskbarList3, TBPF_ERROR, TBPF_INDETERMINATE, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED, TaskbarList,
    };
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    thread_local! {
        static LIST: RefCell<Option<ITaskbarList3>> = const { RefCell::new(None) };
    }
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else { return };
    let hwnd = HWND(win32.hwnd.get() as *mut std::ffi::c_void);
    LIST.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                if let Ok(list) = CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER) {
                    if list.HrInit().is_ok() {
                        *slot = Some(list);
                    }
                }
            }
        }
        let Some(list) = slot.as_ref() else { return };
        let (flag, value) = match state(progress) {
            State::Clear => (TBPF_NOPROGRESS, None),
            State::Indeterminate => (TBPF_INDETERMINATE, None),
            State::Normal(percent) => (TBPF_NORMAL, Some(percent)),
            State::Error(percent) => (TBPF_ERROR, Some(percent)),
            State::Paused(percent) => (TBPF_PAUSED, Some(percent)),
        };
        unsafe {
            let _ = list.SetProgressState(hwnd, flag);
            if let Some(percent) = value {
                let _ = list.SetProgressValue(hwnd, u64::from(percent), 100);
            }
        }
    });
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn launcher(progress: Option<Progress>) {
    use std::sync::mpsc::{Sender, channel};
    use std::sync::{Mutex, OnceLock};

    static SENDER: OnceLock<Mutex<Sender<Option<Progress>>>> = OnceLock::new();
    let sender = SENDER.get_or_init(|| {
        let (sender, receiver) = channel::<Option<Progress>>();
        std::thread::spawn(move || {
            let Ok(connection) = pollster::block_on(zbus::Connection::session()) else { return };
            while let Ok(progress) = receiver.recv() {
                let (value, visible) = match state(progress) {
                    State::Clear => (0.0, false),
                    State::Indeterminate => (0.0, true),
                    State::Normal(percent) | State::Error(percent) | State::Paused(percent) => (f64::from(percent) / 100.0, true),
                };
                let mut properties = std::collections::HashMap::new();
                properties.insert("progress", zbus::Variant::from(value));
                properties.insert("progress-visible", zbus::Variant::from(visible));
                properties.insert("urgent", zbus::Variant::from(matches!(state(progress), State::Error(_))));
                let _ = pollster::block_on(connection.emit_signal(
                    None::<&str>,
                    "/com/canonical/unity/launcherentry/brisa",
                    "com.canonical.Unity.LauncherEntry",
                    "Update",
                    &("application://brisa.desktop", properties),
                ));
            }
        });
        Mutex::new(sender)
    });
    if let Ok(sender) = sender.lock() {
        let _ = sender.send(progress);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_reports_map_to_platform_states() {
        let report = |error, paused, percent| Some(Progress { error, paused, percent });
        assert_eq!(state(None), State::Clear);
        assert_eq!(state(report(false, false, None)), State::Indeterminate);
        assert_eq!(state(report(false, false, Some(40))), State::Normal(40));
        assert_eq!(state(report(true, false, None)), State::Error(100));
        assert_eq!(state(report(false, true, Some(20))), State::Paused(20));
    }
}
