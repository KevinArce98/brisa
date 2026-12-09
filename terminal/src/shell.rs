use std::collections::HashMap;
use std::path::{Path, PathBuf};

use alacritty_terminal::tty::{Options, Shell};

use crate::config::Config;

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
    /// Only readline-style shells understand Ctrl+E/Ctrl+U; PSReadLine on Windows
    /// would insert them as literal ^E^U, so PowerShell gets Escape (RevertLine)
    /// and shells Brisa does not know get nothing.
    pub fn clear_line(self) -> &'static str {
        match self {
            Self::Bash => "\x01\x0b",
            Self::Zsh | Self::Fish => "\x05\x15",
            Self::PowerShell | Self::Cmd | Self::Other => "",
        }
    }
}

const POWERSHELL_INTEGRATION: &str = "try { . ([ScriptBlock]::Create([IO.File]::ReadAllText($env:BRISA_POWERSHELL))) } catch {}";

pub fn resources_directory() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("BRISA_RESOURCES") {
        return Some(PathBuf::from(path));
    }
    let executable = std::env::current_exe().ok()?;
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
    if let Ok(shell) = std::env::var("SHELL") {
        if Path::new(&shell).is_file() {
            return shell;
        }
    }
    for fallback in ["/bin/zsh", "/usr/bin/zsh", "/bin/bash", "/bin/sh"] {
        if Path::new(fallback).is_file() {
            return fallback.to_string();
        }
    }
    "/bin/sh".to_string()
}

fn executable_in_path(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|directory| directory.join(name).is_file()))
        .unwrap_or(false)
}

fn program(config: &Config) -> String {
    if config.shell.trim().is_empty() || !cfg!(windows) && !Path::new(&config.shell).is_file() {
        default_shell()
    } else {
        config.shell.clone()
    }
}

pub fn kind(config: &Config) -> ShellKind {
    ShellKind::of(&program(config))
}

pub fn launch(config: &Config, working_directory: Option<PathBuf>, token: &str) -> Options {
    let program = program(config);
    let kind = ShellKind::of(&program);
    let mut env = HashMap::new();
    env.insert("TERM".to_string(), "xterm-256color".to_string());
    env.insert("COLORTERM".to_string(), "truecolor".to_string());
    env.insert("TERM_PROGRAM".to_string(), "Brisa".to_string());
    env.insert("TERM_PROGRAM_VERSION".to_string(), env!("CARGO_PKG_VERSION").to_string());
    env.insert("BRISA_LANGUAGE".to_string(), config.resolved_language().to_string());
    env.insert("BRISA_TOKEN".to_string(), token.to_string());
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
            args.extend([
                "--login".to_string(),
                "--init-command".to_string(),
                "source \"$BRISA_FISH\"".to_string(),
            ]);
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
    let working_directory = working_directory
        .filter(|directory| directory.is_dir())
        .or(home);

    Options {
        shell: Some(Shell::new(program, args)),
        working_directory,
        drain_on_exit: false,
        env,
        #[cfg(windows)]
        escape_args: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
