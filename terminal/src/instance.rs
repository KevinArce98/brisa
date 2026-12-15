use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use winit::event_loop::EventLoopProxy;

use crate::i18n::Language;
use crate::terminal::UserEvent;

const NEW_WINDOW: &str = "brisa://new-window";
const MESSAGE_LIMIT: usize = 64 * 1024;

static LOCK: OnceLock<std::fs::File> = OnceLock::new();

fn record() -> Option<PathBuf> {
    crate::session::data_directory().map(|directory| directory.join("instance"))
}

pub fn items(arguments: &[String], current: &Path, activation: Option<&str>) -> Vec<String> {
    let items: Vec<String> = arguments
        .iter()
        .filter(|argument| !argument.is_empty() && !argument.starts_with("-psn"))
        .map(|argument| {
            if argument == crate::quick::TOGGLE_FLAG {
                crate::quick::toggle_item(activation)
            } else if argument.contains("://") || Path::new(argument).is_absolute() {
                argument.clone()
            } else {
                current.join(argument).to_string_lossy().into_owned()
            }
        })
        .collect();
    if items.is_empty() { vec![NEW_WINDOW.to_string()] } else { items }
}

pub fn encode(token: &str, items: &[String]) -> String {
    let mut message = format!("{token}\n");
    for item in items.iter().filter(|item| !item.contains('\n')) {
        message.push_str(item);
        message.push('\n');
    }
    message.push('\n');
    message
}

pub fn decode(message: &str, token: &str) -> Option<Vec<String>> {
    let mut lines = message.lines();
    if lines.next()? != token {
        return None;
    }
    Some(lines.take_while(|line| !line.is_empty()).map(str::to_string).collect())
}

pub fn forward(arguments: &[String]) -> bool {
    let Some(text) = record().and_then(|path| std::fs::read_to_string(path).ok()) else { return false };
    let Some((port, token)) = text.trim().split_once(' ') else { return false };
    let Ok(port) = port.parse::<u16>() else { return false };
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(mut stream) = TcpStream::connect_timeout(&address, Duration::from_millis(300)) else { return false };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let current = std::env::current_dir().unwrap_or_default();
    let activation = std::env::var("XDG_ACTIVATION_TOKEN").ok();
    if stream.write_all(encode(token, &items(arguments, &current, activation.as_deref())).as_bytes()).is_err() {
        return false;
    }
    let mut reply = String::new();
    let _ = stream.read_to_string(&mut reply);
    reply.trim() == "ok"
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn toggle_command() -> String {
    let executable = std::env::var("APPIMAGE")
        .ok()
        .filter(|path| !path.is_empty())
        .or_else(|| std::env::current_exe().ok().map(|path| path.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "brisa".to_string());
    if executable.contains(char::is_whitespace) {
        format!("\"{executable}\" {}", crate::quick::TOGGLE_FLAG)
    } else {
        format!("{executable} {}", crate::quick::TOGGLE_FLAG)
    }
}

pub fn claim() -> bool {
    let Some(path) = crate::session::data_directory().map(|directory| directory.join("instance.lock")) else { return true };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(file) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path) else { return true };
    if file.try_lock().is_err() {
        return false;
    }
    let _ = LOCK.set(file);
    true
}

pub fn owner() -> bool {
    LOCK.get().is_some()
}

fn random_token() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(text.as_bytes())
}

pub fn listen(proxy: EventLoopProxy<UserEvent>) {
    let Some(path) = record() else { return };
    let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)) else { return };
    let Ok(address) = listener.local_addr() else { return };
    let token = random_token();
    if write_private(&path, &format!("{} {token}\n", address.port())).is_err() {
        return;
    }
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let Some(message) = read_message(&stream) else { continue };
            let Some(items) = decode(&message, &token) else { continue };
            let _ = (&stream).write_all(b"ok\n");
            if proxy.send_event(UserEvent::Open(items)).is_err() {
                return;
            }
        }
    });
}

fn read_message(stream: impl Read) -> Option<String> {
    let mut reader = BufReader::new(stream.take(MESSAGE_LIMIT as u64 + 1));
    let mut message = String::new();
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) if line == "\n" => {
                message.push_str(&line);
                break;
            }
            Ok(_) => message.push_str(&line),
        }
    }
    (message.len() <= MESSAGE_LIMIT).then_some(message)
}

pub fn forget() {
    if !owner() {
        return;
    }
    if let Some(path) = record() {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(windows)]
pub fn register(language: Language) {
    // reg.exe is slow to start (and antivirus scans make it slower); running it on
    // the event loop froze the first window for seconds, leaving it blank.
    std::thread::spawn(move || register_now(language));
}

#[cfg(windows)]
fn register_now(language: Language) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let Ok(executable) = std::env::current_exe() else { return };
    let executable = executable.to_string_lossy().into_owned();
    let marker = crate::session::data_directory().map(|directory| directory.join("registered"));
    if marker.as_ref().and_then(|marker| std::fs::read_to_string(marker).ok()).as_deref() == Some(executable.as_str()) {
        return;
    }
    let label = language.tr("Open in Brisa");
    let quoted = format!("\"{executable}\"");
    let entries: Vec<Vec<String>> = vec![
        vec![r"HKCU\Software\Classes\brisa".into(), "/ve".into(), "/d".into(), "URL:Brisa".into()],
        vec![r"HKCU\Software\Classes\brisa".into(), "/v".into(), "URL Protocol".into(), "/d".into(), String::new()],
        vec![r"HKCU\Software\Classes\brisa\shell\open\command".into(), "/ve".into(), "/d".into(), format!("{quoted} \"%1\"")],
        vec![r"HKCU\Software\Classes\Directory\shell\Brisa".into(), "/ve".into(), "/d".into(), label.into()],
        vec![r"HKCU\Software\Classes\Directory\shell\Brisa".into(), "/v".into(), "Icon".into(), "/d".into(), quoted.clone()],
        vec![r"HKCU\Software\Classes\Directory\shell\Brisa\command".into(), "/ve".into(), "/d".into(), format!("{quoted} \"%1\"")],
        vec![r"HKCU\Software\Classes\Directory\Background\shell\Brisa".into(), "/ve".into(), "/d".into(), label.into()],
        vec![r"HKCU\Software\Classes\Directory\Background\shell\Brisa".into(), "/v".into(), "Icon".into(), "/d".into(), quoted.clone()],
        vec![
            r"HKCU\Software\Classes\Directory\Background\shell\Brisa\command".into(),
            "/ve".into(),
            "/d".into(),
            format!("{quoted} \"%V\""),
        ],
    ];
    let mut done = true;
    for entry in entries {
        let status = std::process::Command::new("reg")
            .arg("add")
            .args(&entry)
            .arg("/f")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        done &= status.is_ok_and(|status| status.success());
    }
    if let (true, Some(marker)) = (done, marker) {
        let _ = write_private(&marker, &executable);
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn register(language: Language) {
    let Ok(executable) = std::env::current_exe() else { return };
    let Some(applications) = dirs::data_dir().map(|directory| directory.join("applications")) else { return };
    let file = applications.join("brisa.desktop");
    let comment = language.tr("Lightweight terminal");
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Brisa\nComment={comment}\nExec=\"{}\" %u\nTerminal=false\nCategories=System;TerminalEmulator;\nMimeType=x-scheme-handler/brisa;inode/directory;\nStartupWMClass=brisa\n",
        executable.display()
    );
    if std::fs::read_to_string(&file).ok().as_deref() == Some(text.as_str()) {
        return;
    }
    if std::fs::create_dir_all(&applications).is_err() || std::fs::write(&file, text).is_err() {
        return;
    }
    std::thread::spawn(|| {
        let _ = std::process::Command::new("xdg-mime")
            .args(["default", "brisa.desktop", "x-scheme-handler/brisa"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_messages_are_refused_while_reading() {
        let fits = format!("token\n{}\n\n", "a".repeat(100));
        assert_eq!(read_message(fits.as_bytes()), Some(fits.clone()));
        let endless = "a".repeat(MESSAGE_LIMIT * 4);
        assert_eq!(read_message(endless.as_bytes()), None);
    }

    #[test]
    fn arguments_become_absolute_items() {
        let current = Path::new("/home/me");
        assert_eq!(items(&[], current, None), vec![NEW_WINDOW.to_string()]);
        assert_eq!(
            items(&["code".to_string(), "/tmp".to_string(), "brisa://run?cmd=ls".to_string()], current, None),
            vec![current.join("code").to_string_lossy().into_owned(), "/tmp".to_string(), "brisa://run?cmd=ls".to_string()]
        );
        assert_eq!(items(&["--toggle-quick".to_string()], current, Some("token_1")), vec!["--toggle-quick=token_1".to_string()]);
    }

    #[test]
    fn messages_need_the_token() {
        let message = encode("secret", &["/tmp".to_string(), "bad\nline".to_string(), "ssh://host".to_string()]);
        assert_eq!(decode(&message, "secret"), Some(vec!["/tmp".to_string(), "ssh://host".to_string()]));
        assert_eq!(decode(&message, "guess"), None);
    }
}
