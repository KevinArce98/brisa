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
}
