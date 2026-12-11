use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::shell::ShellKind;

const HISTORY_TAIL: u64 = 300_000;
const HISTORY_LIMIT: usize = 300;
const FOLDER_LIMIT: usize = 40;

pub fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && !host.starts_with('-')
        && host.chars().all(|character| character.is_ascii_alphanumeric() || "._-".contains(character))
}

fn expand(pattern: &str, base: &Path) -> Vec<PathBuf> {
    let expanded = match pattern.strip_prefix("~/") {
        Some(rest) => dirs::home_dir().map(|home| home.join(rest)).unwrap_or_else(|| PathBuf::from(pattern)),
        None => PathBuf::from(pattern),
    };
    let path = if expanded.is_absolute() { expanded } else { base.join(expanded) };
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else { return vec![path] };
    if !name.contains('*') && !name.contains('?') {
        return vec![path];
    }
    let Some(parent) = path.parent() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(parent) else { return Vec::new() };
    let mut found: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|candidate| {
            candidate.file_name().and_then(|file| file.to_str()).is_some_and(|file| wildcard(name, file))
        })
        .collect();
    found.sort();
    found
}

fn wildcard(pattern: &str, text: &str) -> bool {
    fn matches(pattern: &[char], text: &[char]) -> bool {
        match (pattern.first(), text.first()) {
            (None, None) => true,
            (Some('*'), _) => matches(&pattern[1..], text) || (!text.is_empty() && matches(pattern, &text[1..])),
            (Some('?'), Some(_)) => matches(&pattern[1..], &text[1..]),
            (Some(a), Some(b)) if a == b => matches(&pattern[1..], &text[1..]),
            _ => false,
        }
    }
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    matches(&pattern, &text)
}

pub fn parse_ssh_config(text: &str, base: &Path, depth: usize, visited: &mut HashSet<PathBuf>, hosts: &mut Vec<String>) {
    for line in text.lines() {
        let words: Vec<&str> = line.split([' ', '\t', '=']).filter(|word| !word.is_empty()).collect();
        let Some(keyword) = words.first().map(|word| word.to_ascii_lowercase()) else { continue };
        if keyword == "host" {
            hosts.extend(words[1..].iter().filter(|host| valid_host(host)).map(|host| host.to_string()));
        } else if keyword == "include" && depth < 4 {
            for pattern in &words[1..] {
                for file in expand(pattern, base) {
                    if visited.insert(file.clone()) {
                        if let Ok(included) = std::fs::read_to_string(&file) {
                            parse_ssh_config(&included, base, depth + 1, visited, hosts);
                        }
                    }
                }
            }
        }
    }
}

pub fn ssh_hosts() -> Vec<String> {
    let Some(directory) = dirs::home_dir().map(|home| home.join(".ssh")) else { return Vec::new() };
    let config = directory.join("config");
    let Ok(text) = std::fs::read_to_string(&config) else { return Vec::new() };
    let mut visited = HashSet::from([config]);
    let mut hosts = Vec::new();
    parse_ssh_config(&text, &directory, 0, &mut visited, &mut hosts);
    let mut seen = HashSet::new();
    hosts.retain(|host| seen.insert(host.clone()));
    hosts
}

fn unmetafy(bytes: &[u8]) -> Vec<u8> {
    let mut result = Vec::with_capacity(bytes.len());
    let mut flip = false;
    for byte in bytes {
        if flip {
            result.push(byte ^ 32);
            flip = false;
        } else if *byte == 0x83 {
            flip = true;
        } else {
            result.push(*byte);
        }
    }
    result
}

pub fn parse_zsh_history(bytes: &[u8]) -> Vec<String> {
    parse_history(&String::from_utf8_lossy(&unmetafy(bytes)))
}

pub fn parse_history(text: &str) -> Vec<String> {
    let mut commands = Vec::new();
    let mut seen = HashSet::new();
    for line in text.split('\n').rev() {
        let mut command = line;
        if command.starts_with(": ") {
            if let Some((_, rest)) = command.split_once(';') {
                command = rest;
            }
        }
        let command = command.trim();
        let timestamp = command.strip_prefix('#').is_some_and(|stamp| !stamp.is_empty() && stamp.bytes().all(|byte| byte.is_ascii_digit()));
        let usable = !command.is_empty()
            && !timestamp
            && command.chars().count() <= 400
            && !command.ends_with('\\')
            && !command.chars().any(|character| (character as u32) < 0x20 || character == '\u{7f}' || character == '\u{fffd}');
        if usable && seen.insert(command.to_string()) {
            commands.push(command.to_string());
            if commands.len() == HISTORY_LIMIT {
                break;
            }
        }
    }
    commands
}

fn history_files() -> Vec<PathBuf> {
    let Some(home) = dirs::home_dir() else { return Vec::new() };
    let zdotdir = std::env::var_os("ZDOTDIR").map(PathBuf::from).unwrap_or_else(|| home.clone());
    let mut files = vec![zdotdir.join(".zsh_history"), home.join(".bash_history"), home.join(".local/share/fish/fish_history")];
    if let Some(data) = dirs::data_dir() {
        files.push(data.join("Microsoft/Windows/PowerShell/PSReadLine/ConsoleHost_history.txt"));
    }
    files
}

pub fn history() -> Vec<String> {
    let Some(file) = history_files().into_iter().find(|file| file.is_file()) else { return Vec::new() };
    history_from(&file)
}

pub fn history_from(file: &std::path::Path) -> Vec<String> {
    let Ok(mut handle) = std::fs::File::open(file) else { return Vec::new() };
    let size = handle.metadata().map(|metadata| metadata.len()).unwrap_or(0);
    if size > HISTORY_TAIL && handle.seek(SeekFrom::Start(size - HISTORY_TAIL)).is_err() {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    if handle.read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    if file.ends_with("fish_history") {
        let commands: String = String::from_utf8_lossy(&bytes)
            .lines()
            .filter_map(|line| line.strip_prefix("- cmd: "))
            .map(|command| format!("{command}\n"))
            .collect();
        return parse_history(&commands);
    }
    if file.ends_with(".zsh_history") {
        return parse_zsh_history(&bytes);
    }
    parse_history(&String::from_utf8_lossy(&bytes))
}

pub fn parse_folders(text: &str, now: u64) -> Vec<PathBuf> {
    let mut entries: Vec<(u64, &str)> = text
        .lines()
        .filter_map(|line| {
            let mut fields = line.splitn(3, '|');
            let _count: u64 = fields.next()?.parse().ok()?;
            let stamp: u64 = fields.next()?.parse().ok()?;
            let directory = fields.next()?;
            let safe = !directory.chars().any(|character| (character as u32) < 0x20 || character == '\u{7f}');
            (safe && stamp <= now + 60).then_some((stamp, directory))
        })
        .collect();
    entries.sort_by(|a, b| b.0.cmp(&a.0));
    entries.into_iter().take(FOLDER_LIMIT).map(|(_, directory)| PathBuf::from(directory)).collect()
}

pub fn dirs_file() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join(".local/share")))
        .map(|home| home.join("brisa/dirs"))
}

pub fn recent_folders() -> Vec<PathBuf> {
    let Some(file) = dirs_file() else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(file) else { return Vec::new() };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_secs()).unwrap_or(0);
    parse_folders(&text, now).into_iter().filter(|directory| directory.is_dir()).collect()
}

pub fn shell_quote(text: &str, kind: ShellKind) -> String {
    match kind {
        ShellKind::PowerShell => {
            let mut quoted = String::from("'");
            for character in text.chars() {
                if matches!(character, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
                    quoted.push(character);
                }
                quoted.push(character);
            }
            quoted.push('\'');
            quoted
        }
        ShellKind::Cmd => format!("\"{}\"", text.replace('"', "")),
        _ => format!("'{}'", text.replace('\'', "'\\''")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssh_hosts_skip_patterns_and_options() {
        let mut hosts = Vec::new();
        parse_ssh_config(
            "Host prod staging-1\n  HostName 10.0.0.1\nHost *.internal !bad\nhost=box\nHost -oProxy\n",
            Path::new("/nonexistent"),
            0,
            &mut HashSet::new(),
            &mut hosts,
        );
        assert_eq!(hosts, vec!["prod", "staging-1", "box"]);
    }

    #[test]
    fn wildcards_match_file_names() {
        assert!(wildcard("*.conf", "work.conf"));
        assert!(wildcard("host?", "host1"));
        assert!(!wildcard("*.conf", "work.config"));
    }

    #[test]
    fn zsh_history_is_unmetafied_and_deduplicated() {
        let mut bytes = b": 1700000000:0;ls -la\n: 1700000001:0;git status\n".to_vec();
        bytes.extend_from_slice(b": 1700000002:0;echo caf\xc3");
        bytes.extend_from_slice(&[0x83, 0xa9 ^ 32]);
        bytes.extend_from_slice(b"\n: 1700000003:0;ls -la\nmulti \\\n");
        assert_eq!(parse_zsh_history(&bytes), vec!["ls -la", "echo café", "git status"]);
    }

    #[test]
    fn other_histories_keep_plain_utf8() {
        assert_eq!(parse_history("echo ă\ngit status\n"), vec!["git status", "echo ă"]);
    }

    #[test]
    fn bash_history_timestamps_are_not_commands() {
        assert_eq!(parse_history("#1700000000\nmake\n#1700000005\n# notes\n"), vec!["# notes", "make"]);
    }

    #[test]
    fn folders_are_sorted_by_last_visit() {
        let text = "3|100|/a\n1|300|/b\nbad line\n2|200|/c\n9|9999999|/future";
        assert_eq!(parse_folders(text, 1000), vec![PathBuf::from("/b"), PathBuf::from("/c"), PathBuf::from("/a")]);
    }

    #[test]
    fn quoting_follows_the_shell() {
        assert_eq!(shell_quote("it's here", ShellKind::Zsh), "'it'\\''s here'");
        assert_eq!(shell_quote("C:\\a $(calc) it's", ShellKind::PowerShell), "'C:\\a $(calc) it''s'");
        assert_eq!(shell_quote("it\u{2019}s", ShellKind::PowerShell), "'it\u{2019}\u{2019}s'");
        assert_eq!(shell_quote("C:\\My Files", ShellKind::Cmd), "\"C:\\My Files\"");
    }
}
