use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenRequest {
    pub action: String,
    pub directory: Option<PathBuf>,
    pub command: Option<String>,
    pub trusted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Open(OpenRequest),
    Rejected,
    Ignored,
}

pub const ACTIONS: [&str; 5] = ["new-tab", "new-window", "split-right", "split-down", "run"];
const EXTERNAL_BURST: usize = 3;
const EXTERNAL_WINDOW: Duration = Duration::from_secs(2);

static EXTERNAL_REQUESTS: Mutex<Limiter> = Mutex::new(Limiter::new(EXTERNAL_BURST, EXTERNAL_WINDOW));

pub struct Limiter {
    recent: VecDeque<Instant>,
    burst: usize,
    window: Duration,
}

impl Limiter {
    pub const fn new(burst: usize, window: Duration) -> Self {
        Self { recent: VecDeque::new(), burst, window }
    }

    pub fn allow(&mut self, now: Instant) -> bool {
        while self.recent.front().is_some_and(|earlier| now.saturating_duration_since(*earlier) >= self.window) {
            self.recent.pop_front();
        }
        if self.recent.len() >= self.burst {
            return false;
        }
        self.recent.push_back(now);
        true
    }
}

pub fn allow_external_request() -> bool {
    EXTERNAL_REQUESTS.lock().is_ok_and(|mut limiter| limiter.allow(Instant::now()))
}

pub fn has_hidden_characters(text: &str) -> bool {
    text.chars().any(crate::shell_stream::is_hidden)
}

pub fn wrap_columns(text: &str, columns: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0.0;
    for character in text.chars() {
        let width = if character.is_ascii() { 1.0 } else { 2.0 };
        if !line.is_empty() && used + width > columns {
            lines.push(std::mem::take(&mut line));
            used = 0.0;
        }
        line.push(character);
        used += width;
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                match std::str::from_utf8(&bytes[index + 1..index + 3]).ok().and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                    Some(value) => {
                        decoded.push(value);
                        index += 3;
                        continue;
                    }
                    None => decoded.push(b'%'),
                }
            }
            b'+' => decoded.push(b' '),
            byte => decoded.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

struct Url {
    scheme: String,
    user: Option<String>,
    host: String,
    port: Option<u32>,
    path: String,
    query: Vec<(String, String)>,
}

fn parse_url(text: &str) -> Option<Url> {
    let (scheme, rest) = text.split_once(':')?;
    let rest = rest.strip_prefix("//")?;
    let (rest, query) = match rest.split_once('?') {
        Some((rest, query)) => (rest, query),
        None => (rest, ""),
    };
    let (authority, path) = match rest.find('/') {
        Some(slash) => (&rest[..slash], &rest[slash..]),
        None => (rest, ""),
    };
    let (user, host_port) = match authority.rsplit_once('@') {
        Some((user, host)) => (Some(percent_decode(user)), host),
        None => (None, authority),
    };
    let (host, port) = match host_port.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() => (host, Some(port.parse().ok()?)),
        _ => (host_port, None),
    };
    let query = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(name), percent_decode(value))
        })
        .collect();
    Some(Url { scheme: scheme.to_ascii_lowercase(), user, host: percent_decode(host), port, path: percent_decode(path), query })
}

pub fn valid_host(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 253
        && !text.starts_with('-')
        && text.chars().all(|character| character.is_ascii_alphanumeric() || "._-".contains(character))
}

fn valid_request_name(name: &str) -> bool {
    let parts: Vec<&str> = name.split('-').collect();
    parts.len() == 5
        && parts.iter().zip([8, 4, 4, 4, 12]).all(|(part, length)| part.len() == length && part.chars().all(|c| c.is_ascii_hexdigit()))
}

pub fn existing_directory(raw: Option<&str>) -> Option<PathBuf> {
    let raw = raw.filter(|raw| !raw.is_empty())?;
    let home = dirs::home_dir();
    let expanded = PathBuf::from(crate::config::expand_home(raw, home.as_deref()));
    if !expanded.is_absolute() {
        return None;
    }
    let path = expanded.canonicalize().ok()?;
    if path.is_dir() { Some(path) } else { path.parent().filter(|parent| parent.is_dir()).map(Path::to_path_buf) }
}

fn request(action: &str, directory: Option<&str>, command: Option<String>, trusted: bool) -> Outcome {
    if command.as_deref().is_some_and(|text| has_hidden_characters(text) || text.chars().count() > 2000) {
        return Outcome::Rejected;
    }
    if !ACTIONS.contains(&action) {
        return Outcome::Ignored;
    }
    if cfg!(windows) && !trusted && directory.is_some_and(crate::opener::is_network_path) {
        return Outcome::Rejected;
    }
    let command = if action != "run" && !trusted { None } else { command.filter(|command| !command.is_empty()) };
    if action == "run" && command.is_none() {
        return Outcome::Ignored;
    }
    Outcome::Open(OpenRequest { action: action.to_string(), directory: existing_directory(directory), command, trusted })
}

fn local_request(name: &str, requests: &Path) -> Outcome {
    if !valid_request_name(name) {
        return Outcome::Ignored;
    }
    let file = requests.join(name);
    let Ok(metadata) = std::fs::symlink_metadata(&file) else { return Outcome::Ignored };
    let text = std::fs::read_to_string(&file);
    let _ = std::fs::remove_file(&file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.uid() != unsafe { libc::getuid() } {
            return Outcome::Ignored;
        }
    }
    if !metadata.file_type().is_file() {
        return Outcome::Ignored;
    }
    let Ok(text) = text else { return Outcome::Ignored };
    let mut lines = text.splitn(3, '\n');
    let (Some(action), Some(directory), Some(command)) = (lines.next(), lines.next(), lines.next()) else { return Outcome::Ignored };
    let command = command.trim_end_matches(['\n', '\r']).to_string();
    request(action, Some(directory), Some(command), true)
}

pub fn from_url(text: &str, requests: &Path) -> Outcome {
    if let Some(path) = crate::opener::file_url_path(text) {
        return match existing_directory(path.to_str()) {
            Some(directory) => {
                Outcome::Open(OpenRequest { action: "new-tab".to_string(), directory: Some(directory), command: None, trusted: true })
            }
            None => Outcome::Ignored,
        };
    }
    let Some(url) = parse_url(text) else { return Outcome::Ignored };
    match url.scheme.as_str() {
        "ssh" => {
            if !valid_host(&url.host) {
                return Outcome::Ignored;
            }
            let mut arguments = Vec::new();
            if let Some(port) = url.port.filter(|port| (1..=65_535).contains(port)) {
                arguments.push(format!("-p {port}"));
            }
            match url.user.filter(|user| valid_host(user)) {
                Some(user) => arguments.push(format!("{user}@{}", url.host)),
                None => arguments.push(url.host.clone()),
            }
            request("run", None, Some(format!("ssh {}", arguments.join(" "))), false)
        }
        "brisa" => {
            let action = url.host.to_ascii_lowercase();
            if action == "request" {
                return local_request(url.path.trim_start_matches('/'), requests);
            }
            let value = |name: &str| url.query.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone());
            let action = match action.as_str() {
                "split" if value("direction").as_deref() == Some("down") => "split-down".to_string(),
                "split" => "split-right".to_string(),
                other => other.to_string(),
            };
            request(&action, value("dir").as_deref(), value("cmd"), false)
        }
        _ => Outcome::Ignored,
    }
}

pub fn from_path(path: &Path) -> Outcome {
    match existing_directory(path.to_str()) {
        Some(directory) => {
            Outcome::Open(OpenRequest { action: "new-tab".to_string(), directory: Some(directory), command: None, trusted: true })
        }
        None => Outcome::Ignored,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(outcome: Outcome) -> OpenRequest {
        match outcome {
            Outcome::Open(request) => request,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn brisa_links_drop_commands_unless_they_run() {
        let temp = std::env::temp_dir().canonicalize().unwrap();
        let dir = temp.to_string_lossy().replace('/', "%2F");
        let tab = open(from_url(&format!("brisa://new-tab?dir={dir}&cmd=rm%20-rf"), &temp));
        assert_eq!(tab.action, "new-tab");
        assert_eq!(tab.directory.as_deref(), Some(temp.as_path()));
        assert_eq!(tab.command, None);
        assert!(!tab.trusted);
        let run = open(from_url("brisa://run?cmd=make+test", &temp));
        assert_eq!(run.command.as_deref(), Some("make test"));
        assert_eq!(open(from_url("brisa://split?direction=down", &temp)).action, "split-down");
        assert_eq!(open(from_url("brisa://split", &temp)).action, "split-right");
        assert_eq!(from_url("brisa://run", &temp), Outcome::Ignored);
        assert_eq!(from_url("brisa://delete-everything", &temp), Outcome::Ignored);
        assert_eq!(from_url("brisa://run?cmd=echo%0Aboom", &temp), Outcome::Rejected);
        assert_eq!(from_url(&format!("brisa://run?cmd={}", "x".repeat(2001)), &temp), Outcome::Rejected);
        for hidden in ["%E2%80%AE", "%E2%81%A6", "%E2%80%8F", "%D8%9C", "%C2%85", "%09"] {
            assert_eq!(from_url(&format!("brisa://run?cmd=ls{hidden}x"), &temp), Outcome::Rejected, "{hidden}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn links_cannot_open_folders_on_other_computers() {
        let temp = std::env::temp_dir();
        for folder in ["%5C%5Cserver%5Cshare", "//server/share", "%5C%5C%3F%5CUNC%5Cserver%5Cshare", "%5C%3F%3F%5CUNC%5Cserver%5Cshare"] {
            assert_eq!(from_url(&format!("brisa://new-tab?dir={folder}"), &temp), Outcome::Rejected, "{folder}");
        }
    }

    #[test]
    fn external_requests_are_rate_limited() {
        let start = Instant::now();
        let mut limiter = Limiter::new(3, Duration::from_secs(2));
        assert!((0..3).all(|_| limiter.allow(start)));
        assert!(!limiter.allow(start + Duration::from_millis(500)));
        assert!(limiter.allow(start + Duration::from_secs(2)));
    }

    #[test]
    fn long_text_wraps_by_display_width() {
        assert_eq!(wrap_columns("abcdefg", 3.0), vec!["abc", "def", "g"]);
        assert_eq!(wrap_columns("", 3.0), vec![""]);
        assert_eq!(wrap_columns("漢漢漢", 4.0), vec!["漢漢", "漢"]);
        assert_eq!(wrap_columns("aéb", 2.0), vec!["a", "é", "b"]);
        assert_eq!(wrap_columns(&"x".repeat(100), 10.0).concat(), "x".repeat(100));
    }

    #[test]
    fn ssh_links_validate_host_user_and_port() {
        let temp = std::env::temp_dir();
        let link = open(from_url("ssh://deploy@example.com:2222", &temp));
        assert_eq!(link.command.as_deref(), Some("ssh -p 2222 deploy@example.com"));
        assert!(!link.trusted);
        assert_eq!(open(from_url("ssh://host.local", &temp)).command.as_deref(), Some("ssh host.local"));
        assert_eq!(from_url("ssh://-oProxyCommand=x", &temp), Outcome::Ignored);
        assert_eq!(from_url("ssh://bad%20host", &temp), Outcome::Ignored);
        assert_eq!(open(from_url("ssh://me;rm@host", &temp)).command.as_deref(), Some("ssh host"));
    }

    #[test]
    fn folders_and_files_open_tabs() {
        let temp = std::env::temp_dir().canonicalize().unwrap();
        let file = temp.join(format!("brisa-request-file-{}", std::process::id()));
        std::fs::write(&file, "x").unwrap();
        let tab = open(from_path(&file));
        assert_eq!(tab.directory.as_deref(), Some(temp.as_path()));
        assert!(tab.trusted);
        let text = temp.to_string_lossy().trim_start_matches(r"\\?\").replace('\\', "/");
        let url = if text.starts_with('/') { format!("file://{text}") } else { format!("file:///{text}") };
        assert_eq!(open(from_url(&url, &temp)).directory.as_deref(), Some(temp.as_path()));
        assert_eq!(from_path(Path::new("relative/dir")), Outcome::Ignored);
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn request_files_are_trusted_once() {
        let folder = std::env::temp_dir().join(format!("brisa-requests-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let name = "0A1B2C3D-0000-4000-8000-00000000ABCD";
        let directory = std::env::temp_dir().canonicalize().unwrap();
        std::fs::write(folder.join(name), format!("new-window\n{}\nhtop\n", directory.display())).unwrap();
        let request = open(from_url(&format!("brisa://request/{name}"), &folder));
        assert_eq!(request.action, "new-window");
        assert_eq!(request.command.as_deref(), Some("htop"));
        assert!(request.trusted);
        assert!(!folder.join(name).exists());
        assert_eq!(from_url(&format!("brisa://request/{name}"), &folder), Outcome::Ignored);
        assert_eq!(from_url("brisa://request/../../etc/passwd", &folder), Outcome::Ignored);
        let _ = std::fs::remove_dir_all(folder);
    }
}
