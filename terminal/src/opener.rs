use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const UNSAFE_EXTENSIONS: &[&str] = &[
    "app", "command", "terminal", "tool", "workflow", "action", "pkg", "mpkg", "dmg", "scpt", "scptd", "applescript", "sh",
    "zsh", "bash", "fish", "py", "rb", "pl", "php", "js", "jar", "prefpane", "inetloc", "webloc", "url", "fileloc", "service",
    "qlgenerator", "saver", "osax", "bundle", "plugin", "kext", "dylib", "shortcut", "mobileconfig", "configprofile", "exe",
    "bat", "cmd", "ps1", "lnk", "msi", "vbs", "desktop", "appimage", "com", "scr", "cpl", "hta", "pif", "msc", "msp", "mst",
    "msu", "jse", "vbe", "wsf", "wsh", "ws", "wsc", "sct", "scf", "reg", "inf", "chm", "gadget", "application", "appref-ms",
    "psm1", "psd1", "ps1xml", "ps2", "ps2xml", "psc1", "psc2", "xbap", "xll", "diagcab", "settingcontent-ms", "library-ms",
];

pub const EDITORS: [(&str, &str); 6] =
    [("auto", "Automático"), ("code", "VS Code"), ("cursor", "Cursor"), ("zed", "Zed"), ("subl", "Sublime Text"), ("xcode", "Xcode")];

fn quiet(mut command: Command) -> Command {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command
}

pub fn opens_directly(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    ["http://", "https://", "mailto:", "ftp://"].iter().any(|scheme| lower.starts_with(scheme) && lower.len() > scheme.len())
}

pub fn file_url_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let path = &rest[rest.find('/')?..];
    let mut bytes = Vec::with_capacity(path.len());
    let raw = path.as_bytes();
    let mut index = 0;
    let hex = |byte: u8| (byte as char).to_digit(16);
    while index < raw.len() {
        if raw[index] == b'%'
            && index + 2 < raw.len()
            && let (Some(high), Some(low)) = (hex(raw[index + 1]), hex(raw[index + 2]))
        {
            bytes.push((high * 16 + low) as u8);
            index += 3;
            continue;
        }
        bytes.push(raw[index]);
        index += 1;
    }
    let path = String::from_utf8(bytes).ok()?;
    let drive = path.as_bytes();
    let starts_with_drive = drive.len() >= 3 && drive[0] == b'/' && drive[1].is_ascii_alphabetic() && drive[2] == b':';
    Some(PathBuf::from(if cfg!(windows) && starts_with_drive { &path[1..] } else { &path[..] }))
}

pub fn is_risky(path: &Path) -> bool {
    let extension = path.extension().map(|extension| extension.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if UNSAFE_EXTENSIONS.contains(&extension.as_str()) {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = std::fs::metadata(path) {
            if metadata.is_file() && metadata.permissions().mode() & 0o111 != 0 {
                return true;
            }
        }
    }
    false
}

pub fn open_url(url: &str) {
    crate::update::open_url(url);
}

pub fn reveal(path: &Path) {
    let command = if cfg!(target_os = "macos") {
        let mut command = Command::new("open");
        command.arg("-R").arg(path);
        command
    } else if cfg!(windows) {
        let mut command = Command::new("explorer.exe");
        command.arg(format!("/select,{}", path.display()));
        command
    } else {
        let mut command = Command::new("xdg-open");
        command.arg(path.parent().unwrap_or(path));
        command
    };
    let _ = quiet(command).spawn();
}

#[cfg(any(target_os = "macos", test))]
fn query_component(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(any(target_os = "macos", test))]
fn percent_encode_path(path: &str) -> String {
    let mut encoded = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~!$&'()*+,;=:@".contains(&byte) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(not(target_os = "macos"))]
fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let extensions: Vec<String> = if cfg!(windows) {
        vec![String::new(), ".exe".to_string(), ".cmd".to_string(), ".bat".to_string()]
    } else {
        vec![String::new()]
    };
    let mut directories: Vec<PathBuf> = std::env::split_paths(&path).collect();
    if cfg!(target_os = "macos") {
        directories.extend(["/usr/local/bin", "/opt/homebrew/bin"].map(PathBuf::from));
    }
    directories.into_iter().find_map(|directory| {
        extensions.iter().map(|extension| directory.join(format!("{name}{extension}"))).find(|candidate| candidate.is_file())
    })
}

fn editor_order(editor: &str) -> Vec<&'static str> {
    let all = ["code", "cursor", "zed", "subl", "xcode"];
    match all.iter().find(|known| **known == editor) {
        Some(known) => vec![*known],
        None if editor == "auto" => all.to_vec(),
        None => Vec::new(),
    }
}

#[cfg(target_os = "macos")]
fn launch_editor(editor: &str, path: &Path, line: u32, column: Option<u32>) -> bool {
    let encoded = percent_encode_path(&path.to_string_lossy());
    let position = match column {
        Some(column) => format!(":{line}:{column}"),
        None => format!(":{line}"),
    };
    let command = match editor {
        "code" => vec!["open".to_string(), format!("vscode://file{encoded}{position}")],
        "cursor" => vec!["open".to_string(), format!("cursor://file{encoded}{position}")],
        "zed" => vec!["open".to_string(), format!("zed://file{encoded}{position}")],
        "subl" => vec![
            "open".to_string(),
            format!("subl://open?url={}&line={line}&column={}", query_component(&format!("file://{encoded}")), column.unwrap_or(1)),
        ],
        "xcode" if Path::new("/Applications/Xcode.app").exists() => {
            vec!["/usr/bin/xed".to_string(), "--line".to_string(), line.to_string(), path.to_string_lossy().into_owned()]
        }
        _ => return false,
    };
    let mut process = Command::new(&command[0]);
    process.args(&command[1..]);
    quiet(process).status().is_ok_and(|status| status.success())
}

#[cfg(not(target_os = "macos"))]
fn launch_editor(editor: &str, path: &Path, line: u32, column: Option<u32>) -> bool {
    let Some(program) = (editor != "xcode").then(|| find_in_path(editor)).flatten() else { return false };
    let location = match column {
        Some(column) => format!("{}:{line}:{column}", path.display()),
        None => format!("{}:{line}", path.display()),
    };
    let mut arguments = Vec::new();
    if matches!(editor, "code" | "cursor") {
        arguments.push("-g".to_string());
    }
    arguments.push(location);
    let mut process = Command::new(&program);
    process.args(&arguments);
    quiet(process).spawn().is_ok()
}

pub fn open_path(path: PathBuf, line: Option<u32>, column: Option<u32>, editor: String) {
    std::thread::spawn(move || {
        let path = path.canonicalize().unwrap_or(path);
        let Ok(metadata) = std::fs::metadata(&path) else { return };
        if let (Some(line), false) = (line, metadata.is_dir()) {
            if editor_order(&editor).into_iter().any(|editor| launch_editor(editor, &path, line, column)) {
                return;
            }
        }
        if is_risky(&path) {
            reveal(&path);
        } else {
            open_url(&path.to_string_lossy());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_and_mail_links_open_without_asking() {
        assert!(opens_directly("https://example.com"));
        assert!(opens_directly("MAILTO:me@example.com"));
        assert!(!opens_directly("https://"));
        assert!(!opens_directly("ssh://host"));
        assert!(!opens_directly("file:///etc/hosts"));
    }

    #[test]
    fn file_urls_decode_to_paths() {
        assert_eq!(file_url_path("file:///Users/me/my%20file.txt"), Some(PathBuf::from("/Users/me/my file.txt")));
        assert_eq!(file_url_path("file://host/tmp/a"), Some(PathBuf::from("/tmp/a")));
        assert_eq!(file_url_path("https://x"), None);
        assert_eq!(file_url_path("file:///tmp/%€"), Some(PathBuf::from("/tmp/%€")));
        assert_eq!(file_url_path("file:///tmp/%e2%82%ac"), Some(PathBuf::from("/tmp/€")));
        if cfg!(windows) {
            assert_eq!(file_url_path("file:///C:/Users/me/my%20file.txt"), Some(PathBuf::from("C:/Users/me/my file.txt")));
        }
    }

    #[test]
    fn scripts_and_executables_are_risky() {
        assert!(is_risky(Path::new("/tmp/install.sh")));
        assert!(is_risky(Path::new("C:/setup.EXE")));
        for name in ["C:/run.com", "C:/saver.scr", "C:/panel.cpl", "C:/page.HTA", "/Applications/Brisa.app"] {
            assert!(is_risky(Path::new(name)), "{name}");
        }
        assert!(!is_risky(Path::new("/tmp/notes.md")));
        #[cfg(unix)]
        assert!(is_risky(Path::new("/bin/ls")));
    }

    #[test]
    fn paths_are_percent_encoded_for_editor_urls() {
        assert_eq!(percent_encode_path("/tmp/my file#1.rs"), "/tmp/my%20file%231.rs");
        assert_eq!(query_component("file:///tmp/a&b%20c.rs"), "file%3A%2F%2F%2Ftmp%2Fa%26b%2520c.rs");
        assert_eq!(editor_order("auto").len(), 5);
        assert_eq!(editor_order("zed"), vec!["zed"]);
        assert!(editor_order("vim").is_empty());
    }
}
