use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const DOCUMENT_EXTENSIONS: &[&str] = &[
    "txt", "text", "md", "markdown", "rst", "log", "csv", "tsv", "json", "yaml", "yml", "toml", "pdf", "png", "jpg", "jpeg", "gif", "webp",
    "bmp", "tif", "tiff", "heic", "avif", "mp3", "wav", "flac", "m4a", "aac", "ogg", "mp4", "m4v", "mov", "webm", "mkv", "avi",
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
    let slash = rest.find('/')?;
    if !crate::shell_stream::local_host(&rest[..slash]) {
        return None;
    }
    let path = &rest[slash..];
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
    if is_network_path(&path) || (cfg!(windows) && is_network_path(path.trim_start_matches('/'))) {
        return None;
    }
    let drive = path.as_bytes();
    let starts_with_drive = drive.len() >= 3 && drive[0] == b'/' && drive[1].is_ascii_alphabetic() && drive[2] == b':';
    Some(PathBuf::from(if cfg!(windows) && starts_with_drive { &path[1..] } else { &path[..] }))
}

fn is_bundle(path: &Path) -> bool {
    const BUNDLE_EXTENSIONS: &[&str] = &[
        "app",
        "bundle",
        "framework",
        "plugin",
        "kext",
        "pkg",
        "mpkg",
        "appex",
        "xpc",
        "prefpane",
        "qlgenerator",
        "mdimporter",
        "saver",
        "workflow",
        "action",
    ];
    let extension = path.extension().map(|extension| extension.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    BUNDLE_EXTENSIONS.contains(&extension.as_str())
}

pub fn is_network_path(path: &str) -> bool {
    let separator = ['/', '\\'];
    // Windows reads \??\ as another way to write \\?\.
    let rest = match path.strip_prefix(r"\?") {
        Some(rest) if rest.starts_with(r"?\") => rest,
        _ => match path.strip_prefix(separator).and_then(|rest| rest.strip_prefix(separator)) {
            Some(rest) => rest,
            None => return false,
        },
    };
    let Some(local) = rest.strip_prefix(['?', '.']).and_then(|rest| rest.strip_prefix(['/', '\\'])) else {
        return true;
    };
    let drive = local.as_bytes();
    !(drive.len() >= 2 && drive[0].is_ascii_alphabetic() && drive[1] == b':')
}

pub fn opens_as_document(path: &Path) -> bool {
    let extension = path.extension().map(|extension| extension.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    DOCUMENT_EXTENSIONS.contains(&extension.as_str()) && !is_executable(path)
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(_path: &Path) -> bool {
    false
}

pub fn openable_link(url: &str) -> bool {
    let Some((scheme, _)) = url.split_once(':') else { return false };
    let mut characters = scheme.chars();
    let well_formed = scheme.len() >= 2
        && characters.next().is_some_and(|first| first.is_ascii_alphabetic())
        && characters.all(|character| character.is_ascii_alphanumeric() || "+.-".contains(character));
    well_formed
        && !scheme.eq_ignore_ascii_case("file")
        && !crate::requests::has_hidden_characters(url)
        && !url.contains(char::is_whitespace)
}

pub fn open_url(url: &str) {
    crate::update::open_url(url);
}

pub fn open_link(url: &str) {
    if openable_link(url) {
        open_url(url);
    }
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
    let extensions: Vec<String> =
        if cfg!(windows) { vec![String::new(), ".exe".to_string(), ".cmd".to_string(), ".bat".to_string()] } else { vec![String::new()] };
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
        if is_network_path(&path.to_string_lossy()) {
            return;
        }
        let path = path.canonicalize().unwrap_or(path);
        let Ok(metadata) = std::fs::metadata(&path) else { return };
        if metadata.is_dir() {
            if is_bundle(&path) {
                reveal(&path);
            } else {
                open_url(&path.to_string_lossy());
            }
            return;
        }
        let document = opens_as_document(&path);
        if line.is_some() || !document {
            let line = line.unwrap_or(1);
            if editor_order(&editor).into_iter().any(|editor| launch_editor(editor, &path, line, column)) {
                return;
            }
        }
        if document {
            open_url(&path.to_string_lossy());
        } else {
            reveal(&path);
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
        assert_eq!(file_url_path("file://localhost/tmp/a"), Some(PathBuf::from("/tmp/a")));
        assert_eq!(file_url_path("file://server/share/a"), None);
        assert_eq!(file_url_path("file:////server/share/a"), None);
        assert_eq!(file_url_path("file:///%5C%5Cserver%5Cshare"), None);
        assert_eq!(file_url_path("https://x"), None);
        assert_eq!(file_url_path("file:///tmp/%€"), Some(PathBuf::from("/tmp/%€")));
        assert_eq!(file_url_path("file:///tmp/%e2%82%ac"), Some(PathBuf::from("/tmp/€")));
        if let Some(name) = crate::shell_stream::machine_name() {
            assert_eq!(file_url_path(&format!("file://{name}/tmp/a")), Some(PathBuf::from("/tmp/a")), "{name}");
        }
        assert!(is_bundle(Path::new("/Applications/Safari.app")));
        assert!(!is_bundle(Path::new("/Users/me/go/src/github.com")));
        assert!(!is_bundle(Path::new("/Users/me/brisa.github.io")));
        if cfg!(windows) {
            assert_eq!(file_url_path("file:///C:/Users/me/my%20file.txt"), Some(PathBuf::from("C:/Users/me/my file.txt")));
        }
    }

    #[test]
    fn only_plain_documents_open_directly() {
        for name in [
            "/tmp/install.sh",
            "C:/setup.EXE",
            "C:/run.com",
            "C:/page.HTA",
            "/Applications/Brisa.app",
            "/tmp/a.pyw",
            "/tmp/a.jnlp",
            "/tmp/a.msix",
            "/tmp/disk.iso",
            "/tmp/page.html",
            "/tmp/image.svg",
            "/tmp/macro.docm",
            "/tmp/link.lnk",
            "/tmp/x.terminal",
            "/tmp/x.command",
            "/tmp/x.jar",
            "/tmp/x.desktop",
            "/tmp/x.AppImage",
            "/tmp/x.deb",
            "/tmp/Makefile",
            "/tmp/a.settingcontent-ms",
        ] {
            assert!(!opens_as_document(Path::new(name)), "{name}");
        }
        for name in ["/tmp/notes.md", "/tmp/photo.JPG", "/tmp/report.pdf"] {
            assert!(opens_as_document(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn links_need_a_real_scheme_and_no_network_paths() {
        for url in ["ssh://host", "vscode://file/x", "news:comp.lang"] {
            assert!(openable_link(url), "{url}");
        }
        for url in [
            "-a Calculator",
            "C:/Windows/calc.exe",
            "\\\\server\\share",
            "//server/share",
            "file:///etc/passwd",
            "file://server/x",
            "",
            "x",
            "https://a\u{202e}b",
            "https://a b",
        ] {
            assert!(!openable_link(url), "{url}");
        }
        assert!(is_network_path("\\\\server\\share"));
        assert!(is_network_path("//server/share"));
        assert!(!is_network_path("/tmp/x"));
        assert!(!is_network_path(r"\\?\C:\Users\me\notes.md"));
        assert!(!is_network_path(r"\\.\D:\x"));
        assert!(is_network_path(r"\\?\UNC\server\share"));
        assert!(is_network_path(r"\\.\pipe\x"));
        assert!(is_network_path(r"\??\UNC\server\share"));
        assert!(!is_network_path(r"\??\C:\Users\me\notes.md"));
        assert!(!is_network_path(r"\?"));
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
