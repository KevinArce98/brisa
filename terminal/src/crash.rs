use std::io::Write;
use std::panic::PanicHookInfo;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const FILE_NAME: &str = "crash.log";
const SIZE_LIMIT: u64 = 256 * 1024;
const MESSAGE_LIMIT: usize = 1000;

// Writes what stopped Brisa to crash.log, in its data folder. Nothing is sent.
pub fn install() {
    let print = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        print(info);
        record(&describe(info));
    }));
}

pub fn record(what: &str) {
    let Some(directory) = crate::session::data_directory() else { return };
    let _ = append(&directory, what);
}

fn append(directory: &Path, what: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(directory)?;
    let path = directory.join(FILE_NAME);
    let full = std::fs::metadata(&path).is_ok_and(|metadata| metadata.len() > SIZE_LIMIT);
    let mut options = std::fs::OpenOptions::new();
    options.create(true).write(true).append(!full).truncate(full);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs());
    let (version, system, machine) = (env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    options.open(path)?.write_all(format!("Brisa {version}, {system} {machine}, Unix time {seconds}\n{what}\n\n").as_bytes())
}

fn describe(info: &PanicHookInfo) -> String {
    let payload = info.payload();
    let message = payload.downcast_ref::<&str>().copied().or_else(|| payload.downcast_ref::<String>().map(String::as_str));
    let place = info.location().map(|location| format!(" at {}:{}", location.file(), location.line())).unwrap_or_default();
    let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
    let message = without_quoted_text(message.unwrap_or("unknown panic"));
    format!("thread {thread} panicked{place}: {message}\n{}", std::backtrace::Backtrace::force_capture())
}

// The messages about slicing a string quote the whole string, which can be text from
// the terminal.
fn without_quoted_text(message: &str) -> String {
    let end = message.find('`').unwrap_or(message.len());
    let mut kept: String = message[..end].chars().take(MESSAGE_LIMIT).collect();
    if kept.len() < message.len() {
        kept.push('…');
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_keeps_what_happened_and_starts_over_when_it_is_big() {
        let directory = std::env::temp_dir().join(format!("brisa-crash-{}", std::process::id()));
        append(&directory, "first").unwrap();
        append(&directory, "second").unwrap();
        let path = directory.join(FILE_NAME);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with(&format!("Brisa {}", env!("CARGO_PKG_VERSION"))), "{text}");
        assert!(text.find("first").unwrap() < text.find("second").unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::write(&path, "x".repeat(SIZE_LIMIT as usize + 1)).unwrap();
        append(&directory, "third").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("third") && !text.contains("xxx"));
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn terminal_text_stays_out_of_the_log() {
        let secret = std::hint::black_box(String::from("contraseña secreta"));
        let attempts: [Box<dyn Fn() + std::panic::UnwindSafe>; 3] = [
            Box::new({
                let secret = secret.clone();
                move || drop(secret[..9].to_string())
            }),
            Box::new({
                let secret = secret.clone();
                move || drop(secret[100..].to_string())
            }),
            Box::new(move || {
                secret.parse::<u32>().map_err(|_| format!("`{secret}`")).unwrap();
            }),
        ];
        for attempt in attempts {
            let payload = std::panic::catch_unwind(attempt).unwrap_err();
            let message = payload.downcast_ref::<String>().unwrap();
            let kept = without_quoted_text(message);
            assert!(!kept.contains("secreta") && !kept.is_empty(), "{message}\n{kept}");
        }
        assert_eq!(without_quoted_text("index out of bounds: the len is 50 but the index is 70").len(), 54);
    }
}
