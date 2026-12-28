use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::emulator::Command;
use crate::i18n::Language;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellKind {
    Zsh,
    Bash,
    Fish,
    PowerShell,
    Cmd,
    Other,
}

impl ShellKind {
    pub fn of(program: &str) -> Self {
        let file = program.rsplit(['/', '\\']).next().unwrap_or(program);
        let name = file.trim_start_matches('-').to_ascii_lowercase();
        match name.strip_suffix(".exe").unwrap_or(&name) {
            "zsh" => Self::Zsh,
            "bash" => Self::Bash,
            "fish" => Self::Fish,
            "pwsh" | "powershell" => Self::PowerShell,
            "cmd" => Self::Cmd,
            _ => Self::Other,
        }
    }

    /// Keys that empty the shell's input line before Brisa types a command.
    /// zsh and bash get a private key that Brisa's integration binds in the emacs
    /// and vi keymaps; fish understands Ctrl+E/Ctrl+U. PSReadLine on Windows
    /// would insert them as literal ^E^U, so PowerShell gets nothing, like the
    /// shells Brisa does not know.
    pub fn clear_line(self) -> &'static str {
        match self {
            Self::Bash | Self::Zsh => "\x1b[7777~",
            Self::Fish => "\x05\x15",
            Self::PowerShell | Self::Cmd | Self::Other => "",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEditor {
    Zsh,
    Bash,
    PowerShell,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorRequest {
    CompletionMenu,
    MenuAnswer,
    MouseEdit,
    CopySelection,
    HistoryMenu,
}

macro_rules! ctrl_alt_shift_f12_then {
    ($letter:literal) => {
        concat!("\x1b[24;8~", $letter)
    };
}

impl LineEditor {
    pub fn sequence(self, request: EditorRequest) -> Option<&'static str> {
        Some(match (self, request) {
            (Self::Zsh | Self::Bash, EditorRequest::CompletionMenu) => "\x1b[7774~",
            (Self::Zsh | Self::Bash, EditorRequest::MenuAnswer) => "\x1b[7775~",
            (Self::Zsh | Self::Bash, EditorRequest::MouseEdit) => "\x1b[7773~",
            (Self::Zsh, EditorRequest::CopySelection) => "\x1b[33~",
            (Self::Zsh, EditorRequest::HistoryMenu) | (Self::Bash, EditorRequest::CopySelection) => return None,
            (Self::Bash, EditorRequest::HistoryMenu) => "\x1b[7776~",
            (Self::PowerShell, EditorRequest::CompletionMenu) => ctrl_alt_shift_f12_then!("m"),
            (Self::PowerShell, EditorRequest::MenuAnswer) => ctrl_alt_shift_f12_then!("a"),
            (Self::PowerShell, EditorRequest::MouseEdit) => ctrl_alt_shift_f12_then!("e"),
            (Self::PowerShell, EditorRequest::CopySelection) => ctrl_alt_shift_f12_then!("c"),
            (Self::PowerShell, EditorRequest::HistoryMenu) => ctrl_alt_shift_f12_then!("h"),
        })
    }
}

pub fn available(language: Language) -> Vec<(String, String)> {
    let mut shells = Vec::new();
    if cfg!(windows) {
        shells.push(("powershell.exe".to_string(), "Windows PowerShell".to_string()));
        if executable_in_path("pwsh.exe") {
            shells.push(("pwsh.exe".to_string(), "PowerShell 7".to_string()));
        }
        shells.push(("cmd.exe".to_string(), language.tr("Command Prompt (cmd)").to_string()));
        if let Some(bash) = git_bash() {
            shells.push((bash.to_string_lossy().into_owned(), "Git Bash".to_string()));
        }
        if wsl_has_distribution() {
            shells.push(("wsl.exe".to_string(), "WSL (Linux)".to_string()));
        }
    } else if let Ok(listed) = std::fs::read_to_string("/etc/shells") {
        for line in listed.lines().map(str::trim) {
            if line.starts_with('/') && Path::new(line).is_file() && !shells.iter().any(|(path, _)| path == line) {
                shells.push((line.to_string(), line.to_string()));
            }
        }
    }
    shells
}

#[cfg(windows)]
fn git_bash() -> Option<PathBuf> {
    let mut roots: Vec<PathBuf> =
        ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"].iter().filter_map(|name| std::env::var_os(name).map(PathBuf::from)).collect();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        roots.push(PathBuf::from(local).join("Programs"));
    }
    roots.into_iter().map(|root| root.join("Git").join("bin").join("bash.exe")).find(|bash| bash.is_file())
}

#[cfg(not(windows))]
fn git_bash() -> Option<PathBuf> {
    None
}

#[cfg(windows)]
fn wsl_has_distribution() -> bool {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegOpenKeyExW(key: isize, subkey: *const u16, options: u32, access: u32, result: *mut isize) -> i32;
        fn RegQueryInfoKeyW(
            key: isize,
            class: *mut u16,
            class_length: *mut u32,
            reserved: *mut u32,
            subkeys: *mut u32,
            longest_subkey: *mut u32,
            longest_class: *mut u32,
            values: *mut u32,
            longest_value_name: *mut u32,
            longest_value: *mut u32,
            security_descriptor: *mut u32,
            time: *mut u64,
        ) -> i32;
        fn RegCloseKey(key: isize) -> i32;
    }
    const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    const KEY_READ: u32 = 0x20019;
    let path: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Lxss".encode_utf16().chain([0]).collect();
    let mut key = 0;
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ, &mut key) } != 0 {
        return false;
    }
    let mut subkeys = 0;
    let none: *mut u32 = std::ptr::null_mut();
    let found =
        unsafe { RegQueryInfoKeyW(key, none.cast(), none, none, &mut subkeys, none, none, none, none, none, none, none.cast()) } == 0;
    unsafe { RegCloseKey(key) };
    found && subkeys > 0
}

#[cfg(not(windows))]
fn wsl_has_distribution() -> bool {
    false
}

pub(crate) const POWERSHELL_INTEGRATION: &str =
    "try { . ([ScriptBlock]::Create([IO.File]::ReadAllText($env:BRISA_POWERSHELL))) } catch { Write-Warning ('Brisa: ' + $_) }";

pub fn resources_directory() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("BRISA_RESOURCES") {
        return Some(PathBuf::from(path));
    }
    let executable = std::env::current_exe().ok()?;
    let executable = executable.canonicalize().unwrap_or(executable);
    let executable_directory = executable.parent()?;
    let candidates = [
        executable_directory.join("../Resources"),
        executable_directory.join("resources"),
        executable_directory.join("../share/brisa"),
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/resources")),
    ];
    candidates
        .into_iter()
        .find(|candidate| candidate.join("zsh").join("brisa.zsh").is_file())
        .and_then(|candidate| candidate.canonicalize().ok())
}

fn default_shell() -> String {
    if cfg!(windows) {
        return if executable_in_path("pwsh.exe") { "pwsh.exe" } else { "powershell.exe" }.to_string();
    }
    if let Ok(shell) = std::env::var("SHELL")
        && Path::new(&shell).is_file()
    {
        return shell;
    }
    for fallback in ["/bin/zsh", "/usr/bin/zsh", "/bin/bash", "/bin/sh"] {
        if Path::new(fallback).is_file() {
            return fallback.to_string();
        }
    }
    "/bin/sh".to_string()
}

fn executable_in_path(name: &str) -> bool {
    std::env::var_os("PATH").map(|paths| std::env::split_paths(&paths).any(|directory| directory.join(name).is_file())).unwrap_or(false)
}

fn windows_program_folders() -> Vec<PathBuf> {
    let system = std::env::var_os("SystemRoot").map(|root| PathBuf::from(root).join("System32"));
    let path = std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect::<Vec<_>>()).unwrap_or_default();
    std::iter::once(PathBuf::new()).chain(system).chain(path).collect()
}

fn windows_can_start(program: &str, folders: &[PathBuf]) -> bool {
    let names = [program.to_string(), format!("{program}.exe")];
    let exists_even_as_a_store_alias = |path: PathBuf| path.symlink_metadata().is_ok_and(|metadata| !metadata.is_dir());
    folders.iter().any(|folder| names.iter().any(|name| exists_even_as_a_store_alias(folder.join(name))))
}

fn program(config: &Config) -> String {
    let configured = config.shell.trim();
    let can_start =
        if cfg!(windows) { windows_can_start(configured, &windows_program_folders()) } else { Path::new(&config.shell).is_file() };
    if configured.is_empty() || !can_start { default_shell() } else { config.shell.clone() }
}

pub fn kind(config: &Config) -> ShellKind {
    ShellKind::of(&program(config))
}

pub fn launch(config: &Config, working_directory: Option<PathBuf>, token: &str) -> Command {
    let program = program(config);
    let kind = ShellKind::of(&program);
    let mut env = HashMap::new();
    env.insert("TERM".to_string(), "xterm-256color".to_string());
    env.insert("COLORTERM".to_string(), "truecolor".to_string());
    env.insert("TERM_PROGRAM".to_string(), "Brisa".to_string());
    env.insert("TERM_PROGRAM_VERSION".to_string(), env!("CARGO_PKG_VERSION").to_string());
    env.insert("BRISA_LANGUAGE".to_string(), config.resolved_language().code().to_string());
    env.insert("BRISA_TOKEN".to_string(), token.to_string());
    if let Some(file) = crate::sources::dirs_file() {
        env.insert("BRISA_DIRS_FILE".to_string(), file.to_string_lossy().into_owned());
    }
    if !cfg!(windows) {
        env.insert("SHELL".to_string(), program.clone());
        if std::env::var_os("LANG").is_none() && std::env::var_os("LC_ALL").is_none() {
            env.insert("LANG".to_string(), "en_US.UTF-8".to_string());
        }
    }

    let mut args = Vec::new();
    let resources = resources_directory();
    if let Some(bin) = resources.as_deref().map(|resources| resources.join("bin")).filter(|bin| bin.join("brisa").is_file()) {
        env.insert("BRISA_BIN".to_string(), bin.to_string_lossy().into_owned());
        if matches!(kind, ShellKind::Cmd | ShellKind::Other) {
            let mut paths: Vec<PathBuf> = std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default();
            paths.push(bin);
            if let Ok(path) = std::env::join_paths(paths) {
                env.insert("PATH".to_string(), path.to_string_lossy().into_owned());
            }
        }
    }
    match (kind, resources.as_deref()) {
        (ShellKind::Zsh, Some(resources)) if resources.join("zsh/.zshenv").is_file() => {
            let integration = resources.join("zsh").to_string_lossy().into_owned();
            if let Ok(user_zdotdir) = std::env::var("ZDOTDIR") {
                env.insert("BRISA_USER_ZDOTDIR".to_string(), user_zdotdir);
            }
            env.insert("BRISA_ZSH".to_string(), integration.clone());
            env.insert("ZDOTDIR".to_string(), integration);
            args.push("-l".to_string());
        }
        (ShellKind::Bash, Some(resources)) if resources.join("shell/brisa.bash").is_file() => {
            let script = resources.join("shell/brisa.bash").to_string_lossy().into_owned();
            args.extend(["--rcfile".to_string(), script, "-i".to_string()]);
        }
        (ShellKind::Fish, Some(resources)) if resources.join("shell/brisa.fish").is_file() => {
            let script = resources.join("shell/brisa.fish").to_string_lossy().into_owned();
            env.insert("BRISA_FISH".to_string(), script);
            args.extend(["--login".to_string(), "--init-command".to_string(), "source \"$BRISA_FISH\"".to_string()]);
        }
        (ShellKind::PowerShell, Some(resources)) if resources.join("shell/brisa.ps1").is_file() => {
            env.insert("BRISA_POWERSHELL".to_string(), resources.join("shell/brisa.ps1").to_string_lossy().into_owned());
            if let Ok(application) = std::env::current_exe() {
                env.insert("BRISA_APP".to_string(), application.to_string_lossy().into_owned());
            }
            if let Some(requests) = crate::session::data_directory().map(|directory| directory.join("requests")) {
                env.insert("BRISA_REQUESTS_DIR".to_string(), requests.to_string_lossy().into_owned());
            }
            args.extend(["-NoExit".to_string(), "-Command".to_string(), POWERSHELL_INTEGRATION.to_string()]);
        }
        (ShellKind::Zsh | ShellKind::Bash, _) => args.push("-l".to_string()),
        (ShellKind::Fish, _) => args.push("--login".to_string()),
        _ => {}
    }

    let home = dirs::home_dir();
    let working_directory = working_directory.filter(|directory| directory.is_dir()).or(home);

    Command { program, args, working_directory, env }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_editors_have_their_own_requests() {
        assert_eq!(LineEditor::Zsh.sequence(EditorRequest::CompletionMenu), Some("\x1b[7774~"));
        assert_eq!(LineEditor::Zsh.sequence(EditorRequest::HistoryMenu), None);
        assert_eq!(LineEditor::Bash.sequence(EditorRequest::HistoryMenu), Some("\x1b[7776~"));
        assert_eq!(LineEditor::Bash.sequence(EditorRequest::CompletionMenu), LineEditor::Zsh.sequence(EditorRequest::CompletionMenu));
        assert_eq!(LineEditor::Bash.sequence(EditorRequest::CopySelection), None);
        for request in [
            EditorRequest::CompletionMenu,
            EditorRequest::MenuAnswer,
            EditorRequest::MouseEdit,
            EditorRequest::CopySelection,
            EditorRequest::HistoryMenu,
        ] {
            let sequence = LineEditor::PowerShell.sequence(request).expect("PowerShell answers every request");
            assert!(sequence.starts_with("\x1b[24;8~") && sequence.len() == "\x1b[24;8~".len() + 1);
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_always_offers_its_own_shells() {
        let shells: Vec<String> = available(Language::English).into_iter().map(|(value, _)| value).collect();
        assert!(shells.contains(&"powershell.exe".to_string()) && shells.contains(&"cmd.exe".to_string()));
    }

    #[test]
    fn recognises_shells_by_file_name() {
        assert_eq!(ShellKind::of("/bin/zsh"), ShellKind::Zsh);
        assert_eq!(ShellKind::of("-zsh"), ShellKind::Zsh);
        assert_eq!(ShellKind::of("/opt/homebrew/bin/fish"), ShellKind::Fish);
        assert_eq!(ShellKind::of("C:\\Program Files\\Git\\bin\\bash.exe"), ShellKind::Bash);
        assert_eq!(ShellKind::of("pwsh.exe"), ShellKind::PowerShell);
        assert_eq!(ShellKind::of("C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\PowerShell.exe"), ShellKind::PowerShell);
        assert_eq!(ShellKind::of("cmd.exe"), ShellKind::Cmd);
    }

    #[test]
    fn a_windows_shell_that_was_uninstalled_cannot_start() {
        let folder = std::env::temp_dir().join(format!("brisa-shells-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("bash.exe.folder")).unwrap();
        std::fs::write(folder.join("pwsh.exe"), b"").unwrap();
        let installed = folder.join("pwsh.exe").to_string_lossy().into_owned();
        let without_extension = folder.join("pwsh").to_string_lossy().into_owned();
        let removed = folder.join("bash.exe").to_string_lossy().into_owned();
        let folders = [PathBuf::new(), folder.clone()];
        assert!(windows_can_start(&installed, &folders) && windows_can_start(&without_extension, &folders));
        assert!(windows_can_start("pwsh.exe", &folders) && windows_can_start("pwsh", &folders));
        assert!(!windows_can_start(&removed, &folders) && !windows_can_start("bash.exe", &folders));
        assert!(!windows_can_start("bash.exe.folder", &folders) && !windows_can_start("pwsh.exe", &folders[..1]));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn finds_the_shared_shell_integration_in_development() {
        let resources = resources_directory().expect("resources directory");
        assert!(resources.join("zsh/brisa.zsh").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn zsh_launch_points_zdotdir_at_the_integration() {
        let config = Config { shell: "/bin/zsh".to_string(), ..Config::default() };
        if !Path::new("/bin/zsh").is_file() {
            return;
        }
        let options = launch(&config, None, "token");
        let zdotdir = options.env.get("ZDOTDIR").expect("ZDOTDIR");
        assert!(Path::new(zdotdir).join(".zshenv").is_file());
        assert_eq!(options.env.get("TERM_PROGRAM").map(String::as_str), Some("Brisa"));
        assert_eq!(options.env.get("BRISA_TOKEN").map(String::as_str), Some("token"));
        assert!(Path::new(options.env.get("BRISA_BIN").expect("BRISA_BIN")).join("brisa").is_file());
    }

    #[cfg(windows)]
    #[test]
    fn powershell_helper_writes_a_trusted_request() {
        let folder = std::env::temp_dir().join(format!("brisa-powershell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/shell/brisa.ps1");
        let commands = format!(
            "{POWERSHELL_INTEGRATION}; Set-Location -LiteralPath $env:TEMP; brisa ssh 'a$(calc)'; brisa split sideways; brisa run git status"
        );
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &commands])
            .env("BRISA_POWERSHELL", &script)
            .env("BRISA_REQUESTS_DIR", &folder)
            .env("BRISA_APP", r"C:\Windows\System32\whoami.exe")
            .output()
            .unwrap();
        let names: Vec<String> = std::fs::read_dir(&folder)
            .map(|entries| entries.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        assert_eq!(names.len(), 1, "{}", String::from_utf8_lossy(&output.stderr));
        let outcome = crate::requests::from_url(&format!("brisa://request/{}", names[0]), &folder);
        let crate::requests::Outcome::Open(request) = outcome else { panic!("{outcome:?}") };
        assert_eq!(request.action, "run");
        assert_eq!(request.command.as_deref(), Some("git status"));
        assert!(request.trusted);
        assert_eq!(request.directory, std::env::temp_dir().canonicalize().ok());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[cfg(windows)]
    #[test]
    fn powershell_messages_follow_the_app_language() {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/shell/brisa.ps1");
        let help = |language: &str| {
            let output = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", &format!("{POWERSHELL_INTEGRATION}; brisa --help")])
                .env("BRISA_POWERSHELL", &script)
                .env("BRISA_LANGUAGE", language)
                .output()
                .unwrap();
            String::from_utf8_lossy(&output.stdout).into_owned()
        };
        assert!(help("en").contains("brisa new-window [folder]"));
        assert!(help("es").contains("brisa new-window [carpeta]"));
        assert!(help("de").contains("brisa new-window [Ordner]"));
    }
}
