#[cfg(target_os = "macos")]
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn EnableSecureEventInput() -> i32;
    fn DisableSecureEventInput() -> i32;
}

#[derive(Default)]
pub struct SecureInput {
    enabled: bool,
}

impl SecureInput {
    pub fn set(&mut self, wanted: bool) {
        if wanted == self.enabled {
            return;
        }
        #[cfg(target_os = "macos")]
        unsafe {
            if wanted {
                EnableSecureEventInput();
            } else {
                DisableSecureEventInput();
            }
        }
        self.enabled = wanted;
    }
}

#[cfg(target_os = "macos")]
#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    fn NSBeep();
}

#[cfg(windows)]
#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBeep(kind: u32) -> i32;
}

pub fn beep() {
    #[cfg(target_os = "macos")]
    unsafe {
        NSBeep();
    }
    #[cfg(windows)]
    unsafe {
        MessageBeep(0);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    play_bell();
}

#[cfg(all(unix, not(target_os = "macos")))]
fn play_bell() {
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    static PLAYING: AtomicBool = AtomicBool::new(false);
    if PLAYING.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(|| {
        let played = |program: &str, arguments: &[&str]| {
            Command::new(program)
                .args(arguments)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
        };
        let sound = "/usr/share/sounds/freedesktop/stereo/bell.oga";
        let _ = played("canberra-gtk-play", &["--id=bell"])
            || std::path::Path::new(sound).is_file() && (played("paplay", &[sound]) || played("pw-play", &[sound]));
        PLAYING.store(false, Ordering::Release);
    });
}
