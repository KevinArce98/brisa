use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::blocks;
use crate::emulator::{Command, Emulator, GridSize, Pty, Settings};
use crate::images::{Geometry, Images};
use crate::menu::{self, Candidate, Menu, MenuKey, MenuOutcome};
use crate::shell_stream::{ShellEvent, ShellFilter};

const RESOURCES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/resources");
const COLUMNS: usize = 64;
const LINES: usize = 16;
const REQUIRED_SHELLS: &str = "BRISA_REQUIRE_SHELLS";

#[derive(Clone, Debug, PartialEq, Eq)]
struct LineState {
    buffer: String,
    cursor: usize,
    mark: usize,
    region: bool,
    suggestion: String,
}

impl LineState {
    fn selected(&self) -> Option<String> {
        if !self.region {
            return None;
        }
        let characters: Vec<char> = self.buffer.chars().collect();
        let (low, high) = (self.mark.min(self.cursor), self.mark.max(self.cursor));
        (high <= characters.len()).then(|| characters[low..high].iter().collect())
    }
}

fn zsh() -> Option<PathBuf> {
    ["/bin/zsh", "/usr/bin/zsh"].into_iter().map(PathBuf::from).find(|path| path.is_file())
}

fn bash_programs() -> &'static [(PathBuf, u32)] {
    static FOUND: OnceLock<Vec<(PathBuf, u32)>> = OnceLock::new();
    FOUND.get_or_init(|| {
        if cfg!(windows) {
            return Vec::new();
        }
        let mut candidates: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).map(|directory| directory.join("bash")).collect())
            .unwrap_or_default();
        candidates.extend(["/opt/homebrew/bin/bash", "/usr/local/bin/bash", "/bin/bash", "/usr/bin/bash"].map(PathBuf::from));
        let mut seen = HashSet::new();
        candidates
            .into_iter()
            .filter(|program| program.is_file() && seen.insert(program.canonicalize().unwrap_or_else(|_| program.clone())))
            .filter_map(|program| {
                let output = std::process::Command::new(&program)
                    .args(["-c", "echo $((BASH_VERSINFO[0] * 100 + BASH_VERSINFO[1]))"])
                    .output()
                    .ok()?;
                let version = String::from_utf8_lossy(&output.stdout).trim().parse().ok()?;
                Some((program, version))
            })
            .collect()
    })
}

fn modern_bash(minimum: u32) -> Option<&'static Path> {
    bash_programs().iter().find(|(_, version)| *version >= minimum).map(|(program, _)| program.as_path())
}

fn temporary(prefix: &str) -> PathBuf {
    let mut bytes = [0u8; 8];
    let _ = getrandom::fill(&mut bytes);
    let suffix: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let directory = std::env::temp_dir().join(format!("{prefix}-{suffix}"));
    std::fs::create_dir_all(&directory).unwrap();
    directory.canonicalize().unwrap()
}

fn wait_until(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    condition()
}

fn required(shell: &str) -> bool {
    std::env::var(REQUIRED_SHELLS).is_ok_and(|shells| shells.split([',', ' ']).any(|name| name == shell))
}

fn unavailable(shell: &str, reason: &str) {
    assert!(!required(shell), "{REQUIRED_SHELLS} asks for {shell}, but {reason}");
    eprintln!("skipped: {reason}");
}

#[derive(Default)]
struct Setup<'a> {
    brisa_prompt: bool,
    directory: Option<&'a Path>,
    zshrc: &'a str,
    bash: Option<(&'a Path, &'a str)>,
}

struct Harness {
    term: Emulator,
    pty: Pty,
    events: Arc<Mutex<Vec<ShellEvent>>>,
    home: PathBuf,
    state_file: PathBuf,
    bash: bool,
    reports_state: bool,
}

impl Harness {
    fn start(setup: Setup) -> Option<Self> {
        let shell = if setup.bash.is_some() { "bash" } else { "zsh" };
        match Self::launch(setup) {
            Ok(harness) => Some(harness),
            Err(reason) => {
                unavailable(shell, &format!("{shell} did not reach its prompt: {reason}"));
                None
            }
        }
    }

    fn launch(setup: Setup) -> Result<Self, String> {
        let home = temporary("brisa-shell");
        let state_file = home.join("line-state");
        let mut env: HashMap<String, String> = [
            ("TERM", "xterm-256color".to_string()),
            ("LANG", if cfg!(target_os = "linux") { "C.UTF-8" } else { "en_US.UTF-8" }.to_string()),
            ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin".to_string()),
            ("HOME", home.to_string_lossy().into_owned()),
            ("BRISA_LANGUAGE", "en".to_string()),
            ("BRISA_TOKEN", "harness".to_string()),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect();
        let (program, arguments, reports_state) = if let Some((bash, profile)) = setup.bash {
            let prompt = if setup.brisa_prompt { "" } else { "BRISA_PROMPT=0\nPS1='$ '" };
            let startup = format!(
                "{prompt}\nHISTSIZE=100\nbind 'set enable-bracketed-paste on' 2>/dev/null\n\
                 _harness_state() {{\n  printf '%s\\0%s\\0%s\\0%s\\0%s' 0 \"${{READLINE_MARK:-0}}\" \"$READLINE_POINT\" '' \"$READLINE_LINE\" > '{}'\n}}\n\
                 (( BASH_VERSINFO[0] < 4 )) || for keymap in emacs vi-insert vi-command; do bind -m $keymap -x '\"\\e[7799~\": _harness_state'; done\n{profile}\n",
                state_file.display(),
            );
            std::fs::write(home.join(".bash_profile"), startup).map_err(|error| error.to_string())?;
            env.insert("BASH_SILENCE_DEPRECATION_WARNING".to_string(), "1".to_string());
            let version = bash_programs().iter().find(|(program, _)| program == bash).map_or(0, |(_, version)| *version);
            let arguments = vec!["--rcfile".to_string(), format!("{RESOURCES}/shell/brisa.bash"), "-i".to_string()];
            (bash.to_path_buf(), arguments, version >= 400)
        } else {
            let zsh = zsh().ok_or("zsh is not installed")?;
            let prompt = if setup.brisa_prompt { "" } else { "BRISA_PROMPT=0\nPROMPT='$ '" };
            let startup = format!(
                "{prompt}\nHISTFILE=/dev/null\nHISTSIZE=100\n\
                 orig-harness-report-state() {{\n  print -rn -- \"$REGION_ACTIVE\"$'\\0'\"$MARK\"$'\\0'\"$CURSOR\"$'\\0'\"$POSTDISPLAY\"$'\\0'\"$BUFFER\" >| {}\n}}\n\
                 zle -N orig-harness-report-state\nfor keymap in emacs viins vicmd; do bindkey -M $keymap '^[[7799~' orig-harness-report-state; done\n{}\n",
                state_file.display(),
                setup.zshrc
            );
            std::fs::write(home.join(".zshrc"), startup).map_err(|error| error.to_string())?;
            let integration = format!("{RESOURCES}/zsh");
            env.insert("ZDOTDIR".to_string(), integration.clone());
            env.insert("BRISA_ZSH".to_string(), integration);
            env.insert("BRISA_USER_ZDOTDIR".to_string(), home.to_string_lossy().into_owned());
            env.insert("skip_global_compinit".to_string(), "1".to_string());
            (zsh, vec!["-l".to_string()], true)
        };
        let command = Command {
            program: program.to_string_lossy().into_owned(),
            args: arguments,
            working_directory: Some(setup.directory.map(Path::to_path_buf).unwrap_or_else(|| home.clone())),
            env,
        };
        let size = GridSize { columns: COLUMNS, lines: LINES, cell_width: 8.0, cell_height: 16.0 };
        let term = Emulator::new(&Settings::default(), size, |_| {});
        let geometry = Geometry { columns: COLUMNS, lines: LINES, cell_width: 8.0, cell_height: 16.0, scale: 1.0 };
        let mut filter = ShellFilter::new("harness".to_string(), Arc::new(Mutex::new(geometry)), Arc::new(Mutex::new(Images::default())));
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink_events = events.clone();
        let sink = Box::new(move |input: &[u8], output: &mut Vec<u8>| {
            filter.feed(input, output);
            sink_events.lock().unwrap().extend(filter.take_events());
        });
        let pty = term.spawn(command, size, 0, sink).map_err(|error| error.to_string())?;
        let harness = Self { term, pty, events, home, state_file, bash: setup.bash.is_some(), reports_state };
        if harness.wait_for_prompt() {
            return Ok(harness);
        }
        let marked = harness.events.lock().unwrap().contains(&ShellEvent::AtPrompt);
        Err(format!("prompt marker seen: {marked}, screen:\n{}", harness.screen()))
    }

    fn wait_for_prompt(&self) -> bool {
        let ready = wait_until(Duration::from_secs(20), || self.events.lock().unwrap().contains(&ShellEvent::AtPrompt));
        ready && (!self.reports_state || self.state().is_some())
    }

    fn screen(&self) -> String {
        let term = self.term.lock();
        let mut text = String::new();
        for cell in term.renderable().cells {
            text.push(cell.cell.character());
            if cell.column + 1 == COLUMNS {
                text.push('\n');
            }
        }
        text
    }

    fn finished(&self, count: usize) -> bool {
        wait_until(Duration::from_secs(10), || {
            self.events.lock().unwrap().iter().filter(|event| matches!(event, ShellEvent::CommandFinished { seconds: Some(_), .. })).count()
                >= count
        })
    }

    fn command_texts(&self) -> Vec<String> {
        let events = self.events.lock().unwrap();
        events
            .iter()
            .filter_map(|event| match event {
                ShellEvent::CommandText { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    fn write(&self, text: &str) {
        self.pty.write(text.as_bytes().to_vec());
    }

    fn replace_input(&self, text: &str) {
        let clear = if self.bash { "\x01\x0b" } else { "\x15" };
        self.write(&format!("{clear}\x1b[200~{text}\x1b[201~"));
    }

    fn state(&self) -> Option<LineState> {
        let _ = std::fs::remove_file(&self.state_file);
        self.write("\x1b[7799~");
        let mut parts: Vec<String> = Vec::new();
        wait_until(Duration::from_secs(5), || {
            let Ok(bytes) = std::fs::read(&self.state_file) else { return false };
            parts = String::from_utf8_lossy(&bytes).splitn(5, '\0').map(str::to_string).collect();
            parts.len() == 5
        });
        if parts.len() != 5 {
            return None;
        }
        Some(LineState {
            region: parts[0] == "1",
            mark: parts[1].parse().ok()?,
            cursor: parts[2].parse().ok()?,
            suggestion: parts[3].clone(),
            buffer: parts[4].clone(),
        })
    }

    fn wait_state(&self, condition: impl Fn(&LineState) -> bool) -> Option<LineState> {
        let mut latest = None;
        let matched = wait_until(Duration::from_secs(5), || {
            latest = self.state();
            latest.as_ref().is_some_and(&condition)
        });
        if !matched {
            eprintln!("last line state: {latest:?}");
        }
        matched.then_some(latest).flatten()
    }

    fn buffer(&self, expected: &str) -> bool {
        self.wait_state(|state| state.buffer == expected).is_some()
    }

    fn selection(&self, expected: &str) -> Option<LineState> {
        self.wait_state(|state| state.selected().as_deref() == Some(expected))
    }

    fn cursor(&self) -> (usize, usize) {
        let point = self.term.lock().cursor_point();
        (point.column, point.line.max(0) as usize)
    }

    fn settled_cursor(&self) -> (usize, usize) {
        let mut seen = self.cursor();
        let mut since = Instant::now();
        wait_until(Duration::from_secs(2), || {
            let now = self.cursor();
            if now != seen {
                (seen, since) = (now, Instant::now());
            }
            since.elapsed() >= Duration::from_millis(100)
        });
        seen
    }

    fn enter(&self, text: &str) -> usize {
        self.replace_input(text);
        assert!(self.buffer(text), "input never reached the shell: {text:?}");
        self.settled_cursor().1
    }

    fn edit(&self, mode: char, from: (usize, usize), to: (usize, usize)) {
        let sequence = blocks::edit_sequence(&self.term.lock(), "\x1b[7773~", mode, (from.1, from.0), (to.1, to.0)).expect("input start");
        self.write(&sequence);
    }

    fn drag(&self, from: (usize, usize), to: (usize, usize)) {
        self.edit('r', from, to);
    }

    fn click(&self, cell: (usize, usize)) {
        self.edit('p', cell, cell);
    }

    fn triple_click(&self, cell: (usize, usize)) {
        self.edit('l', cell, cell);
    }

    fn shift_click(&self, cell: (usize, usize)) {
        self.edit('e', cell, cell);
    }

    fn double_click(&self, cell: (usize, usize)) {
        let (line, first, end) = blocks::word_range(&self.term.lock(), cell.1, cell.0).expect("word");
        self.edit('r', (first, line), (end, line));
    }

    fn tab(&self, token: &str) {
        self.write(&format!("\x1b[7774~{token};"));
    }

    fn menu(&self, token: &str) -> Option<Vec<Candidate>> {
        let mut found = None;
        wait_until(Duration::from_secs(5), || {
            let mut events = self.events.lock().unwrap();
            let position = events.iter().position(|event| matches!(event, ShellEvent::Menu { token: seen, .. } if seen == token));
            if let Some(position) = position
                && let ShellEvent::Menu { items, .. } = events.remove(position)
            {
                let fields: Vec<&str> = items.iter().map(String::as_str).collect();
                found = Some(menu::parse(&fields));
            }
            found.is_some()
        });
        found
    }

    fn answer(&self, outcome: &MenuOutcome) {
        if let Some(answer) = outcome.answer() {
            self.write(&format!("\x1b[7775~{answer};"));
        }
    }

    fn settle(&self, seconds: f32) {
        std::thread::sleep(Duration::from_secs_f32(seconds));
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.pty.shutdown();
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

macro_rules! harness {
    ($setup:expr) => {
        match Harness::start($setup) {
            Some(harness) => harness,
            None => return,
        }
    };
}

fn texts(candidates: &[Candidate]) -> Vec<String> {
    candidates.iter().map(|candidate| candidate.text.clone()).collect()
}

const REDRAW_BINDING: &str = "_harness_redraw() { zle reset-prompt }\nzle -N _harness_redraw\nbindkey '^[[7798~' _harness_redraw";

mod git_filters {
    use super::*;
    use std::process::Command;

    fn git(repository: &Path, arguments: &[&str]) -> bool {
        Command::new("git")
            .current_dir(repository)
            .args(arguments)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .status()
            .is_ok_and(|status| status.success())
    }

    fn hostile_repository(name: &str, driver: &str) -> Option<(PathBuf, PathBuf)> {
        let root = std::env::temp_dir().join(format!("brisa-git-filter-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let repository = root.join("repo");
        std::fs::create_dir_all(&repository).ok()?;
        let marker = root.join("ran");
        if !git(&repository, &["init", "-q", "-b", "main"]) {
            return None;
        }
        std::fs::write(repository.join(".gitattributes"), format!("a.txt filter={driver}\n")).ok()?;
        std::fs::write(repository.join("a.txt"), "hi\n").ok()?;
        let identity = ["-c", "user.name=t", "-c", "user.email=t@t", "-c"];
        let clean = format!("filter.{driver}.clean=cat");
        let mut commit: Vec<&str> = identity.to_vec();
        commit.extend([clean.as_str(), "commit", "-qm", "init"]);
        if !git(&repository, &["add", "."]) || !git(&repository, &commit) {
            return None;
        }
        let command = format!("touch '{}'; cat", marker.display());
        let process = format!("touch '{}'", marker.display());
        git(&repository, &["config", &format!("filter.{driver}.clean"), &command]);
        git(&repository, &["config", &format!("filter.{driver}.process"), &process]);
        git(&repository, &["config", &format!("filter.{driver}.required"), "true"]);
        std::fs::write(repository.join("a.txt"), "hi\n").ok()?;
        Some((repository, marker))
    }

    fn run(program: &Path, script: &str, repository: &Path) -> String {
        let output = Command::new(program)
            .args(["-c", script, "shell", RESOURCES])
            .current_dir(repository)
            .env_clear()
            .env("PATH", "/usr/bin:/bin:/opt/homebrew/bin:/usr/local/bin")
            .env("HOME", repository.parent().unwrap())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("BRISA_DIRS_FILE", "/no/such/dirs")
            .output()
            .expect("shell");
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    const ZSH_SCRIPT: &str = "source \"$1/zsh/prompt.zsh\" 2>/dev/null\n_brisa_git_status\n";
    const BASH_SCRIPT: &str = "source \"$1/shell/brisa.bash\" 2>/dev/null\n_brisa_git_status\necho \"branch=$_brisa_git_branch\"\n";

    #[test]
    fn the_prompt_never_runs_filters_from_the_repository_config() {
        let Some((repository, marker)) = hostile_repository("plain", "evil") else { return };
        if let Some(zsh) = zsh() {
            let output = run(&zsh, ZSH_SCRIPT, &repository);
            assert!(output.starts_with("## main"), "{output:?}");
            assert!(!marker.exists(), "zsh ran the repository's filter");
        }
        for (program, _) in bash_programs() {
            let output = run(program, BASH_SCRIPT, &repository);
            assert_eq!(output.trim(), "branch=main", "{}", program.display());
            assert!(!marker.exists(), "{} ran the repository's filter", program.display());
        }
        let _ = std::fs::remove_dir_all(repository.parent().unwrap());
    }

    #[test]
    fn filter_names_that_cannot_be_overridden_hide_the_git_status() {
        let Some((repository, marker)) = hostile_repository("equals", "a=b") else { return };
        if let Some(zsh) = zsh() {
            assert_eq!(run(&zsh, ZSH_SCRIPT, &repository), "");
        }
        for (program, _) in bash_programs() {
            assert_eq!(run(program, BASH_SCRIPT, &repository).trim(), "branch=", "{}", program.display());
        }
        assert!(!marker.exists());
        let _ = std::fs::remove_dir_all(repository.parent().unwrap());
    }
}

mod git_marks {
    use super::*;
    use std::process::Command;

    fn marks(program: &Path, integration: &str, status: &str) -> String {
        let script = format!("source \"$1/{integration}\" 2>/dev/null\n_brisa_git_parse \"$2\"\nprintf %s \"$_brisa_git_marks\"");
        let output = Command::new(program)
            .args(["-c", &script, "shell", RESOURCES, status])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", std::env::temp_dir())
            .env("BRISA_DIRS_FILE", "/no/such/dirs")
            .output()
            .expect("shell");
        String::from_utf8_lossy(&output.stdout).chars().filter(|character| "+●?".contains(*character)).collect()
    }

    #[test]
    fn each_mark_needs_its_own_kind_of_change() {
        let mut shells: Vec<(PathBuf, &str)> = zsh().into_iter().map(|program| (program, "zsh/prompt.zsh")).collect();
        shells.extend(bash_programs().iter().map(|(program, _)| (program.clone(), "shell/brisa.bash")));
        for (program, integration) in shells {
            for (status, expected) in [
                ("## main...origin/main\n", ""),
                ("## main...origin/main\n M changed.txt\n", "●"),
                ("## main...origin/main\nM  staged.txt\n", "+"),
                ("## main...origin/main\n?? new.txt\n", "?"),
            ] {
                assert_eq!(marks(&program, integration, status), expected, "{} after {status:?}", program.display());
            }
        }
    }
}

mod messages {
    use super::*;
    use std::process::Command;

    const SCRIPT: &str = r#"
source "$1/zsh/messages.zsh"
compdef() { :; }
source "$1/zsh/completion.zsh"
zstyle -s ':completion:*:warnings' format warning
print -r -- "warning=$warning"
source "$1/zsh/images.zsh"
imgcat
imgcat /no/such/image.png
source "$1/zsh/prompt.zsh" 2>/dev/null
_brisa_git_parse '## HEAD (no branch)'
print -r -- "branch=$_brisa_git_branch"
"$1/bin/brisa" --help
"#;

    fn run(language: &str) -> Option<String> {
        let zsh = zsh()?;
        let output = Command::new(zsh)
            .args(["-f", "-c", SCRIPT, "zsh", RESOURCES])
            .env_clear()
            .env("BRISA_LANGUAGE", language)
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", std::env::temp_dir())
            .output()
            .ok()?;
        Some(format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)))
    }

    #[test]
    fn shell_messages_follow_the_app_language() {
        let Some(english) = run("en") else { return unavailable("zsh", "zsh did not run the message script") };
        for expected in [
            "warning=%F{red}no matches%f",
            "usage: imgcat file.png",
            "imgcat: cannot read /no/such/image.png",
            "branch=detached HEAD",
            "brisa new-window [folder]",
        ] {
            assert!(english.contains(expected), "{expected:?} missing in:\n{english}");
        }
        let spanish = run("es").unwrap();
        for expected in [
            "warning=%F{red}sin coincidencias%f",
            "uso: imgcat archivo.png",
            "imgcat: no se puede leer /no/such/image.png",
            "branch=HEAD suelto",
            "brisa new-window [carpeta]",
        ] {
            assert!(spanish.contains(expected), "{expected:?} missing in:\n{spanish}");
        }
        let japanese = run("ja").unwrap();
        for expected in ["warning=%F{red}一致する項目はありません%f", "branch=切り離されたHEAD", "brisa new-window [フォルダ]"]
        {
            assert!(japanese.contains(expected), "{expected:?} missing in:\n{japanese}");
        }
        let chinese = run("zh-Hans").unwrap();
        assert!(chinese.contains("brisa new-window [文件夹]"), "{chinese}");
        let traditional = run("zh-Hant").unwrap();
        assert!(traditional.contains("brisa new-window [folder]"), "{traditional}");
    }

    #[test]
    fn command_line_tool_falls_back_to_the_locale() {
        if zsh().is_none() {
            unavailable("zsh", "zsh is not installed");
            return;
        }
        let output = Command::new(format!("{RESOURCES}/bin/brisa"))
            .arg("--help")
            .env_clear()
            .env("LANG", "es_ES.UTF-8")
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(text.contains("ejecuta en una pestaña nueva"), "{text}");
    }

    #[test]
    fn command_line_tool_outside_brisa_leaves_a_request() {
        if zsh().is_none() {
            unavailable("zsh", "zsh is not installed");
            return;
        }
        let requests = temporary("brisa-requests");
        let output = Command::new(format!("{RESOURCES}/bin/brisa"))
            .args(["run", "make", "test"])
            .env_clear()
            .env("BRISA_LANGUAGE", "en")
            .env("PATH", "/usr/bin:/bin")
            .env("BRISA_REQUESTS_DIR", &requests)
            .env("BRISA_OPEN", "true")
            .current_dir(&requests)
            .output()
            .unwrap();
        if cfg!(target_os = "macos") {
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            let files: Vec<_> = std::fs::read_dir(&requests).unwrap().flatten().collect();
            assert_eq!(files.len(), 1);
            let text = std::fs::read_to_string(files[0].path()).unwrap();
            assert_eq!(text, format!("run\n{}\nmake test\n", requests.display()));
        } else {
            assert_eq!(output.status.code(), Some(69));
            assert!(String::from_utf8_lossy(&output.stderr).contains("only works inside Brisa"));
        }
        let _ = std::fs::remove_dir_all(requests);
    }
}

mod command_line_tool {
    use super::*;

    fn words(command: &str) -> Vec<String> {
        let output = std::process::Command::new("/bin/sh").args(["-c", &format!("printf '%s\\0' {command}")]).output().unwrap();
        String::from_utf8_lossy(&output.stdout).split_terminator('\0').map(str::to_string).collect()
    }

    #[test]
    fn arguments_reach_the_new_tab_as_they_were_written() {
        let mut shells: Vec<(Harness, String)> = Vec::new();
        shells.extend(Harness::start(Setup::default()).map(|shell| (shell, format!("{RESOURCES}/bin/brisa"))));
        for (program, _) in bash_programs() {
            shells
                .push((Harness::start(Setup { bash: Some((program, "")), ..Setup::default() }).expect("prompt"), "_brisa_cli".to_string()));
        }
        for (shell, brisa) in shells {
            for (count, (arguments, expected)) in [
                ("run git commit -m 'my message'", vec!["git", "commit", "-m", "my message"]),
                ("run ls 'a;b' \"it's\" '' '*'", vec!["ls", "a;b", "it's", "", "*"]),
                ("run env FOO=1 npm test", vec!["env", "FOO=1", "npm", "test"]),
                ("ssh -p 2222 me@host 'uptime; w'", vec!["ssh", "-p", "2222", "me@host", "uptime; w"]),
                ("ssh host -p 2222", vec!["ssh", "host", "-p", "2222"]),
            ]
            .into_iter()
            .enumerate()
            {
                shell.write(&format!("{brisa} {arguments}\r"));
                assert!(shell.finished(count + 1), "{}", shell.screen());
                let command = requested(&shell, count + 1);
                assert_eq!(words(&command), expected, "{command}");
            }
            shell.write(&format!("{brisa} run 'make && make test'\r"));
            assert!(shell.finished(6), "{}", shell.screen());
            assert_eq!(requested(&shell, 6), "make && make test");
            shell.write(&format!("{brisa} ssh\r"));
            assert!(shell.finished(7), "{}", shell.screen());
            assert!(shell.screen().contains("brisa ssh <host>"), "{}", shell.screen());
        }
    }

    fn requested(shell: &Harness, count: usize) -> String {
        let commands = || -> Vec<String> {
            let events = shell.events.lock().unwrap();
            events
                .iter()
                .filter_map(|event| if let ShellEvent::Request(request) = event { Some(request.command.clone()) } else { None })
                .collect()
        };
        assert!(wait_until(Duration::from_secs(5), || commands().len() >= count), "{}", shell.screen());
        commands()[count - 1].clone()
    }
}

mod mouse_editing {
    use super::*;

    fn shell() -> Option<Harness> {
        Harness::start(Setup { zshrc: REDRAW_BINDING, ..Setup::default() })
    }

    macro_rules! shell {
        () => {
            match shell() {
                Some(harness) => harness,
                None => return,
            }
        };
    }

    #[test]
    fn dragging_over_input_selects_it_and_typing_replaces_it() {
        let shell = shell!();
        let row = shell.enter("echo hello world");
        shell.drag((7, row), (12, row));
        assert_eq!(shell.selection("hello").map(|state| state.cursor), Some(10));
        shell.write("X");
        assert!(shell.wait_state(|state| state.buffer == "echo X world" && !state.region).is_some());
    }

    #[test]
    fn backward_drag_keeps_the_caret_at_the_start() {
        let shell = shell!();
        let row = shell.enter("echo hello world");
        shell.drag((12, row), (7, row));
        let state = shell.selection("hello").expect("selection");
        assert_eq!((state.cursor, state.mark), (5, 10));
    }

    #[test]
    fn drag_starting_on_the_prompt_stops_at_the_input() {
        let shell = shell!();
        let row = shell.enter("echo hello");
        shell.drag((0, row), (6, row));
        assert!(shell.selection("echo").is_some());
    }

    #[test]
    fn wrapped_input_with_wide_characters() {
        let shell = shell!();
        let filler = "a".repeat(COLUMNS - 7);
        let row = shell.enter(&format!("echo {filler}漢字 end"));
        shell.drag((0, row), (4, row));
        assert!(shell.selection("漢字").is_some());
        shell.drag((COLUMNS - 3, row - 1), (2, row));
        assert!(shell.selection("aaa漢").is_some());
    }

    #[test]
    fn tabs_and_combining_accents() {
        let shell = shell!();
        let row = shell.enter("a\tb");
        shell.drag((8, row), (9, row));
        assert!(shell.selection("b").is_some());
        let row = shell.enter("cafe\u{301} ok");
        shell.drag((2, row), (6, row));
        assert!(shell.selection("cafe\u{301}").is_some());
    }

    #[test]
    fn multiline_input_and_triple_click() {
        let shell = shell!();
        let row = shell.enter("echo alpha\necho beta");
        shell.drag((0, row), (4, row));
        assert!(shell.selection("echo").is_some());
        shell.triple_click((3, row - 1));
        assert!(shell.selection("echo alpha").is_some());
        shell.drag((7, row - 1), (4, row));
        assert!(shell.selection("alpha\necho").is_some());
    }

    #[test]
    fn double_click_selects_a_word() {
        let shell = shell!();
        let row = shell.enter("git commit --amend");
        shell.double_click((8, row));
        assert!(shell.selection("commit").is_some());
        shell.write("log");
        assert!(shell.buffer("git log --amend"));
    }

    #[test]
    fn click_places_the_caret_after_wide_characters() {
        let shell = shell!();
        let row = shell.enter("echo 漢字 x");
        shell.click((12, row));
        assert!(shell.wait_state(|state| state.cursor == 8 && !state.region).is_some());
        shell.write("y");
        assert!(shell.buffer("echo 漢字 yx"));
    }

    #[test]
    fn shift_click_extends_from_the_caret() {
        let shell = shell!();
        let row = shell.enter("echo hello world");
        shell.click((7, row));
        assert!(shell.wait_state(|state| state.cursor == 5).is_some());
        shell.shift_click((12, row));
        assert!(shell.selection("hello").is_some());
        shell.shift_click((18, row));
        assert!(shell.selection("hello world").is_some());
    }

    #[test]
    fn selecting_output_leaves_the_input_alone() {
        let shell = shell!();
        shell.write("print first-output-line\r");
        assert!(wait_until(Duration::from_secs(5), || shell.cursor().1 >= 2));
        let row = shell.enter("echo next");
        shell.drag((0, row - 1), (10, row - 1));
        shell.settle(0.15);
        assert_eq!(shell.state().map(|state| state.region), Some(false));
    }

    #[test]
    fn redraws_between_selecting_and_typing_keep_the_selection() {
        let shell = shell!();
        let row = shell.enter("echo hello world");
        shell.drag((7, row), (12, row));
        assert!(shell.selection("hello").is_some());
        shell.write("\x1b[7798~");
        shell.write("X");
        assert!(shell.buffer("echo X world"));
    }

    #[test]
    fn moving_the_caret_cancels_the_replacement() {
        let shell = shell!();
        let row = shell.enter("echo hello world");
        shell.drag((7, row), (12, row));
        assert!(shell.selection("hello").is_some());
        shell.write("\x05");
        shell.write("!");
        assert!(shell.buffer("echo hello world!"));
    }

    #[test]
    fn selection_survives_a_slow_git_prompt_refresh() {
        if !Path::new("/usr/bin/git").is_file() {
            return;
        }
        let workspace = temporary("brisa-git");
        let repository = workspace.join("repository");
        let initialized =
            std::process::Command::new("/usr/bin/git").args(["init", "-q"]).arg(&repository).status().is_ok_and(|status| status.success());
        if !initialized {
            return;
        }
        std::fs::write(repository.join("untracked.txt"), "pending").unwrap();
        let bin = workspace.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let slow_git = bin.join("git");
        std::fs::write(&slow_git, "#!/bin/sh\nsleep 1\nexec /usr/bin/git \"$@\"\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&slow_git, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let zshrc = format!("path=({} $path)", bin.display());
        let prompted = harness!(Setup { brisa_prompt: true, directory: Some(&repository), zshrc: &zshrc, ..Setup::default() });
        prompted.replace_input("echo hello world");
        assert!(prompted.buffer("echo hello world"));
        let (column, row) = prompted.cursor();
        let input = column - "echo hello world".len();
        prompted.drag((input + 5, row), (input + 10, row));
        assert!(prompted.selection("hello").is_some());
        prompted.settle(1.5);
        prompted.write("X");
        assert!(prompted.buffer("echo X world"));
        drop(prompted);
        let _ = std::fs::remove_dir_all(workspace);
    }
}

mod completion_menu {
    use super::*;

    const FRUIT: &str = "_harness_fruit() {\n  local -a fruits=('apple:red fruit' 'apricot:orange fruit' 'banana:yellow fruit')\n  _describe fruit fruits\n}\n\
_harness_bytes() {\n  compadd -- $'caf\\xe9' cafe2\n}\n\
_harness_register() {\n  compdef _harness_fruit fruit\n  compdef _harness_bytes bytes\n  precmd_functions=(${precmd_functions:#_harness_register})\n}\n\
precmd_functions+=(_harness_register)";

    struct Project {
        shell: Harness,
        directory: PathBuf,
    }

    impl Drop for Project {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }

    fn project() -> Option<Project> {
        let directory = temporary("brisa-menu");
        std::fs::create_dir_all(directory.join("alpine")).unwrap();
        for file in ["alpha.txt", "beta.md", "space name.txt", "alpine/inner-one", "alpine/inner-two"] {
            std::fs::write(directory.join(file), "x").unwrap();
        }
        let shell = Harness::start(Setup { directory: Some(&directory), zshrc: FRUIT, ..Setup::default() })?;
        shell.write("\r");
        shell.buffer("").then_some(Project { shell, directory })
    }

    macro_rules! project {
        () => {
            match project() {
                Some(project) => project,
                None => return unavailable("zsh", "the zsh completion project did not start"),
            }
        };
    }

    fn choose(menu: &mut Menu, keys: Vec<MenuKey>) -> MenuOutcome {
        let mut outcome = MenuOutcome::Handled;
        for key in keys {
            outcome = menu.handle(key);
        }
        outcome
    }

    fn typed(text: &str) -> Vec<MenuKey> {
        text.chars().map(|character| MenuKey::Text(character.to_string())).collect()
    }

    #[test]
    fn ambiguous_files_open_the_menu_after_the_common_prefix() {
        let project = project!();
        let shell = &project.shell;
        shell.write("cat al");
        assert!(shell.buffer("cat al"));
        shell.tab("first");
        assert!(shell.buffer("cat alp"));
        assert!(shell.events.lock().unwrap().iter().all(|event| !matches!(event, ShellEvent::Menu { .. })));

        shell.tab("second");
        let candidates = shell.menu("second").expect("menu");
        assert_eq!(texts(&candidates), ["alpha.txt", "alpine/"]);
        let outcome = choose(&mut Menu::new(candidates), vec![MenuKey::Down, MenuKey::Enter]);
        shell.answer(&outcome);
        assert!(shell.buffer("cat alpine/"));
    }

    #[test]
    fn typing_filters_and_insertion_is_quoted() {
        let project = project!();
        let shell = &project.shell;
        shell.write("cat ");
        assert!(shell.buffer("cat "));
        shell.tab("filter");
        let candidates = shell.menu("filter").expect("menu");
        assert_eq!(candidates.len(), 4);
        let mut menu = Menu::new(candidates);
        choose(&mut menu, typed("spc"));
        assert_eq!(menu.filtered().iter().map(|candidate| candidate.text.as_str()).collect::<Vec<_>>(), ["space name.txt"]);
        shell.answer(&menu.handle(MenuKey::Enter));
        assert!(shell.buffer("cat space\\ name.txt "));
    }

    #[test]
    fn tab_on_a_directory_opens_its_contents() {
        let project = project!();
        let shell = &project.shell;
        shell.write("cat alp");
        assert!(shell.buffer("cat alp"));
        shell.tab("drill");
        let candidates = shell.menu("drill").expect("menu");
        assert_eq!(texts(&candidates), ["alpha.txt", "alpine/"]);
        let outcome = choose(&mut Menu::new(candidates), vec![MenuKey::Down, MenuKey::Tab]);
        assert!(matches!(outcome, MenuOutcome::Accept { drill: true, .. }));
        shell.answer(&outcome);
        let inner = shell.menu("drill").expect("menu inside the folder");
        assert_eq!(texts(&inner), ["inner-one", "inner-two"]);
        shell.answer(&choose(&mut Menu::new(inner), vec![MenuKey::Down, MenuKey::Enter]));
        assert!(shell.buffer("cat alpine/inner-two "));
    }

    #[test]
    fn descriptions_are_shown_beside_the_choices() {
        let project = project!();
        let shell = &project.shell;
        shell.write("fruit ap");
        assert!(shell.buffer("fruit ap"));
        shell.tab("fruit");
        let candidates = shell.menu("fruit").expect("menu");
        assert_eq!(texts(&candidates), ["apple", "apricot"]);
        assert_eq!(candidates.iter().map(|candidate| candidate.detail.as_str()).collect::<Vec<_>>(), ["red fruit", "orange fruit"]);
        shell.answer(&Menu::new(candidates).handle(MenuKey::Enter));
        assert!(shell.buffer("fruit apple "));
    }

    #[test]
    fn candidates_that_are_not_utf8_still_open_the_menu() {
        let project = project!();
        let shell = &project.shell;
        shell.write("bytes caf");
        assert!(shell.buffer("bytes caf"));
        shell.tab("bytes");
        let candidates = shell.menu("bytes").expect("menu");
        let mut names = texts(&candidates);
        names.sort();
        assert_eq!(names, ["cafe2", "caf\u{fffd}"]);
        shell.answer(&Menu::new(candidates).handle(MenuKey::Escape));
        shell.write("x");
        assert!(shell.buffer("bytes cafx"));
    }

    #[test]
    fn keys_typed_while_no_menu_answers_reach_the_shell() {
        let project = project!();
        let shell = &project.shell;
        shell.write("cat ");
        assert!(shell.buffer("cat "));
        shell.tab("lost");
        assert!(shell.menu("lost").is_some());
        shell.write("ab");
        assert!(shell.buffer("cat ab"));
    }

    #[test]
    fn escape_leaves_the_input_and_the_shell_responsive() {
        let project = project!();
        let shell = &project.shell;
        shell.write("cat ");
        assert!(shell.buffer("cat "));
        shell.tab("escape");
        let candidates = shell.menu("escape").expect("menu");
        shell.answer(&Menu::new(candidates).handle(MenuKey::Escape));
        shell.write("x");
        assert!(shell.buffer("cat x"));
    }

    #[test]
    fn backspace_on_an_empty_filter_closes_the_menu_and_reaches_the_shell() {
        let project = project!();
        let shell = &project.shell;
        shell.write("cat ");
        assert!(shell.buffer("cat "));
        shell.tab("erase");
        let candidates = shell.menu("erase").expect("menu");
        let outcome = Menu::new(candidates).handle(MenuKey::Backspace);
        assert_eq!(outcome, MenuOutcome::CancelAndForward);
        shell.answer(&outcome);
        shell.write("\x7f");
        assert!(shell.buffer("cat"));
    }

    #[test]
    fn a_single_match_completes_without_the_menu() {
        let project = project!();
        let shell = &project.shell;
        shell.write("cat be");
        assert!(shell.buffer("cat be"));
        shell.tab("single");
        assert!(shell.buffer("cat beta.md "));
        assert!(shell.events.lock().unwrap().iter().all(|event| !matches!(event, ShellEvent::Menu { .. })));
    }

    #[test]
    fn git_subcommands_use_the_menu() {
        let project = project!();
        let shell = &project.shell;
        shell.write("git sta");
        assert!(shell.buffer("git sta"));
        shell.tab("git");
        let Some(candidates) = shell.menu("git") else {
            eprintln!("skipped: zsh has no git completion here");
            return;
        };
        let names = texts(&candidates);
        assert!(names.contains(&"status".to_string()) && names.contains(&"stash".to_string()), "{names:?}");
        let mut menu = Menu::new(candidates);
        choose(&mut menu, typed("tus"));
        assert_eq!(menu.filtered().first().map(|candidate| candidate.text.as_str()), Some("status"));
        shell.answer(&menu.handle(MenuKey::Enter));
        assert!(shell.buffer("git status "));
    }

    #[test]
    fn the_history_suggestion_follows_the_inserted_choice() {
        let project = project!();
        let shell = &project.shell;
        shell.write(" print -s 'git status -sb'\r");
        assert!(shell.buffer(""));
        shell.write("git sta");
        shell.settle(0.3);
        assert!(shell.wait_state(|state| state.buffer == "git sta" && state.suggestion == "tus -sb").is_some());
        shell.tab("suggest");
        let Some(candidates) = shell.menu("suggest") else {
            eprintln!("skipped: zsh has no git completion here");
            return;
        };
        let mut menu = Menu::new(candidates);
        choose(&mut menu, typed("tus"));
        shell.answer(&menu.handle(MenuKey::Enter));
        shell.settle(0.3);
        assert!(shell.wait_state(|state| state.buffer == "git status " && state.suggestion == "-sb").is_some());
    }
}

mod bash {
    use super::*;
    use crate::shell::LineEditor;
    use std::process::Command;

    fn start(minimum: u32, profile: &str, directory: Option<&Path>) -> Option<Harness> {
        let Some(program) = modern_bash(minimum) else {
            unavailable("bash", &format!("no bash {}.{} or newer is installed", minimum / 100, minimum % 100));
            return None;
        };
        Harness::start(Setup { bash: Some((program, profile)), directory, ..Setup::default() })
    }

    macro_rules! bash {
        ($minimum:expr, $profile:expr) => {
            bash!($minimum, $profile, None)
        };
        ($minimum:expr, $profile:expr, $directory:expr) => {
            match start($minimum, $profile, $directory) {
                Some(harness) => harness,
                None => return,
            }
        };
    }

    fn history(shell: &Harness, token: &str) {
        shell.write(&format!("\x1b[7776~{token};"));
    }

    const SCRIPT: &str = r#"
source "$1/shell/brisa.bash"
imgcat
imgcat /no/such/image.png
_brisa_git_parse '## HEAD (no branch)'
echo "branch=$_brisa_git_branch"
_brisa_git_parse $'## main...origin/main [ahead 2, behind 1]\nM  staged\n M changed\n?? new'
echo "status=$_brisa_git_branch$_brisa_git_marks"
_brisa_cli --help
z nowhere-at-all
"#;

    fn run(language: &str) -> Option<String> {
        let (program, _) = bash_programs().first()?;
        let output = Command::new(program)
            .args(["-c", SCRIPT, "bash", RESOURCES])
            .env_clear()
            .env("BRISA_LANGUAGE", language)
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", std::env::temp_dir())
            .env("BRISA_DIRS_FILE", "/no/such/dirs")
            .output()
            .ok()?;
        Some(format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)))
    }

    #[test]
    fn messages_and_git_status_follow_the_app_language() {
        let Some(english) = run("en") else { return unavailable("bash", "bash did not run the message script") };
        for expected in [
            "usage: imgcat file.png",
            "imgcat: cannot read /no/such/image.png",
            "branch=detached HEAD",
            "brisa new-window [folder]",
            "z: no matches for: nowhere-at-all",
            "status=main \\[\\e[37m\\]↑2\\[\\e[0m\\] \\[\\e[37m\\]↓1\\[\\e[0m\\] \\[\\e[34m\\]+\\[\\e[0m\\] \\[\\e[33m\\]●\\[\\e[0m\\] \\[\\e[90m\\]?\\[\\e[0m\\]",
        ] {
            assert!(english.contains(expected), "{expected:?} missing in:\n{english}");
        }
        assert!(!english.contains("command not found") && !english.contains("syntax error"), "{english}");
        let spanish = run("es").unwrap();
        for expected in [
            "uso: imgcat archivo.png",
            "imgcat: no se puede leer /no/such/image.png",
            "branch=HEAD suelto",
            "brisa new-window [carpeta]",
            "z: sin coincidencias para:",
        ] {
            assert!(spanish.contains(expected), "{expected:?} missing in:\n{spanish}");
        }
        let german = run("de").unwrap();
        for expected in ["branch=losgelöster HEAD", "brisa new-window [Ordner]", "z: keine Treffer für: nowhere-at-all"] {
            assert!(german.contains(expected), "{expected:?} missing in:\n{german}");
        }
        assert!(!german.contains("command not found") && !german.contains("syntax error"), "{german}");
    }

    #[test]
    fn prompts_get_marks_and_only_default_ones_are_replaced() {
        let Some((program, _)) = bash_programs().first() else { return unavailable("bash", "bash is not installed") };
        let script = r#"
source "$1/shell/brisa.bash"
_brisa_system_ps1=system
for PS1 in '\s-\v\$ ' '[\u@\h \W]\$ ' '${debian_chroot:+($debian_chroot)}\u@\h:\w\$ ' system '\w ❯ '; do
  _brisa_prompt_is_default && echo "default:$PS1" || echo "custom:$PS1"
done
PS1='\u@\h:\w\n\$ '
_brisa_mark_prompt
_brisa_mark_prompt
printf 'marked:%s\n' "$PS1"
"#;
        let output =
            Command::new(program).args(["-c", script, "bash", RESOURCES]).env_clear().env("PATH", "/usr/bin:/bin").output().unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        for expected in [
            "default:\\s-\\v\\$ ",
            "default:[\\u@\\h \\W]\\$ ",
            "default:${debian_chroot:+($debian_chroot)}\\u@\\h:\\w\\$ ",
            "default:system",
            "custom:\\w ❯ ",
            "marked:\\[\\e]133;A\\a\\]\\u@\\h:\\w\\n\\[\\e]133;P\\a\\]\\$ \\[\\e]133;B\\a\\e]7770;prompt\\a\\]\n",
        ] {
            assert!(text.contains(expected), "{expected:?} missing in:\n{text}");
        }
    }

    #[test]
    fn z_prefers_frequent_and_recent_folders() {
        let Some((program, _)) = bash_programs().first() else { return unavailable("bash", "bash is not installed") };
        let workspace = temporary("jump");
        for folder in ["work/brisa", "old/brisa-notes", "work/other"] {
            std::fs::create_dir_all(workspace.join(folder)).unwrap();
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let entries = format!(
            "9|{}|{}\n2|{now}|{}\n50|{now}|{}\nbroken line\n",
            now - 30 * 86400,
            workspace.join("old/brisa-notes").display(),
            workspace.join("work/brisa").display(),
            workspace.join("work/other").display(),
        );
        std::fs::write(workspace.join("dirs"), entries).unwrap();
        let output = Command::new(program)
            .args(["-c", "source \"$1/shell/brisa.bash\"; z BRISA && pwd; z notes && pwd; z work bri && pwd", "bash", RESOURCES])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &workspace)
            .env("BRISA_DIRS_FILE", workspace.join("dirs"))
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines,
            [workspace.join("work/brisa"), workspace.join("old/brisa-notes"), workspace.join("work/brisa")]
                .iter()
                .map(|path| path.to_str().unwrap())
                .collect::<Vec<_>>(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let _ = std::fs::remove_dir_all(workspace);
    }

    #[test]
    fn every_bash_starts_cleanly_and_marks_commands() {
        for (program, _) in bash_programs() {
            let Some(shell) = Harness::start(Setup { bash: Some((program, "")), brisa_prompt: true, ..Setup::default() }) else {
                panic!("{} did not reach its prompt", program.display());
            };
            shell.write("echo ready\r");
            assert!(shell.finished(1), "{}: no end mark", program.display());
            let screen = shell.screen();
            assert!(screen.contains("❯") && screen.contains("ready"), "{}:\n{screen}", program.display());
            for problem in ["bash:", "syntax error", "command not found", "warning:", "unbound variable"] {
                assert!(!screen.contains(problem), "{}:\n{screen}", program.display());
            }
            assert_eq!(shell.command_texts(), ["echo ready"]);
            let events = shell.events.lock().unwrap();
            assert!(
                events.iter().any(|event| matches!(event, ShellEvent::CommandFinished { block: 1, status: 0, seconds: Some(_) })),
                "{events:?}"
            );
        }
    }

    #[test]
    fn the_line_editor_and_its_history_file_are_announced() {
        let shell = bash!(400, "");
        let history = shell.home.join(".bash_history");
        let events = shell.events.lock().unwrap();
        assert!(
            events.contains(&ShellEvent::Editor { editor: LineEditor::Bash, draw_suggestions: true, history_file: Some(history) }),
            "{events:?}"
        );
    }

    #[test]
    fn commands_bash_does_not_remember_keep_no_text() {
        let shell = bash!(500, "HISTCONTROL=ignoreboth");
        shell.write("echo shown\r");
        assert!(shell.finished(1));
        shell.write(" echo secret\r");
        assert!(shell.finished(2));
        shell.write("echo shown\r");
        assert!(shell.finished(3));
        shell.write("echo again\r");
        assert!(shell.finished(4));
        assert_eq!(shell.command_texts(), ["echo shown", "echo shown", "echo again"]);
    }

    #[test]
    fn earlier_debug_traps_prompt_commands_and_widgets_keep_working() {
        let profile = "trap 'hits=$((hits + 1))' DEBUG\nPROMPT_COMMAND='prompts=$((prompts + 1));'\nbind -x '\"\\C-xa\": widget_ran=yes'";
        let shell = bash!(400, profile);
        shell.write("true\r");
        assert!(shell.finished(1));
        shell.write("\x18a");
        shell.settle(0.3);
        shell.write("echo \"debug:$((hits > 0)) prompt:$((prompts > 0)) widget:$widget_ran\"\r");
        assert!(shell.finished(2));
        assert!(shell.screen().contains("debug:1 prompt:1 widget:yes"), "{}", shell.screen());
        let events = shell.events.lock().unwrap();
        assert_eq!(events.iter().filter(|event| matches!(event, ShellEvent::CommandStarted { .. })).count(), 2, "{events:?}");
    }

    struct Project {
        shell: Harness,
        directory: PathBuf,
    }

    impl Drop for Project {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }

    const COMPLETIONS: &str = "_harness_fruit() { COMPREPLY=($(compgen -W 'apple apricot banana' -- \"$2\")); }\n\
complete -F _harness_fruit fruit\n\
_harness_bytes() { COMPREPLY=($'caf\\xe9' cafe2 café); }\n\
complete -F _harness_bytes bytes\n\
harness_command_one() { :; }\nharness_command_two() { :; }\nHARNESS_VALUE_ONE=1\nHARNESS_VALUE_TWO=2";

    fn project() -> Option<Project> {
        let directory = temporary("brisa-menu");
        std::fs::create_dir_all(directory.join("alpine")).unwrap();
        for file in ["alpha.txt", "beta.md", "space name.txt", "alpine/inner-one", "alpine/inner-two"] {
            std::fs::write(directory.join(file), "x").unwrap();
        }
        let shell = start(400, COMPLETIONS, Some(&directory))?;
        Some(Project { shell, directory })
    }

    macro_rules! project {
        () => {
            match project() {
                Some(project) => project,
                None => return,
            }
        };
    }

    fn choose(menu: &mut Menu, keys: Vec<MenuKey>) -> MenuOutcome {
        let mut outcome = MenuOutcome::Handled;
        for key in keys {
            outcome = menu.handle(key);
        }
        outcome
    }

    fn typed(text: &str) -> Vec<MenuKey> {
        text.chars().map(|character| MenuKey::Text(character.to_string())).collect()
    }

    fn no_menu(shell: &Harness) -> bool {
        shell.events.lock().unwrap().iter().all(|event| !matches!(event, ShellEvent::Menu { .. }))
    }

    #[test]
    fn ambiguous_files_open_the_menu_after_the_common_prefix() {
        let project = project!();
        let shell = &project.shell;
        shell.write("cat al");
        assert!(shell.buffer("cat al"));
        shell.tab("first");
        assert!(shell.buffer("cat alp"));
        assert!(no_menu(shell));
        shell.tab("second");
        let candidates = shell.menu("second").expect("menu");
        assert_eq!(texts(&candidates), ["alpha.txt", "alpine/"]);
        shell.answer(&choose(&mut Menu::new(candidates), vec![MenuKey::Down, MenuKey::Enter]));
        assert!(shell.buffer("cat alpine/"));
    }

    #[test]
    fn typing_filters_and_insertion_is_quoted() {
        let project = project!();
        let shell = &project.shell;
        shell.write("cat ");
        assert!(shell.buffer("cat "));
        shell.tab("filter");
        let candidates = shell.menu("filter").expect("menu");
        assert_eq!(texts(&candidates), ["alpha.txt", "alpine/", "beta.md", "space name.txt"]);
        let mut menu = Menu::new(candidates);
        choose(&mut menu, typed("spc"));
        shell.answer(&menu.handle(MenuKey::Enter));
        assert!(shell.buffer("cat space\\ name.txt "));
    }

    #[test]
    fn tab_on_a_directory_opens_its_contents() {
        let project = project!();
        let shell = &project.shell;
        shell.write("cat 'alp");
        assert!(shell.buffer("cat 'alp"));
        shell.tab("drill");
        let candidates = shell.menu("drill").expect("menu");
        assert_eq!(texts(&candidates), ["alpha.txt", "alpine/"]);
        let outcome = choose(&mut Menu::new(candidates), vec![MenuKey::Down, MenuKey::Tab]);
        assert!(matches!(outcome, MenuOutcome::Accept { drill: true, .. }));
        shell.answer(&outcome);
        let inner = shell.menu("drill").expect("menu inside the folder");
        assert_eq!(texts(&inner), ["inner-one", "inner-two"]);
        shell.answer(&choose(&mut Menu::new(inner), vec![MenuKey::Down, MenuKey::Enter]));
        assert!(shell.buffer("cat alpine/inner-two "));
    }

    #[test]
    fn candidates_that_are_not_utf8_still_open_the_menu() {
        let project = project!();
        let shell = &project.shell;
        shell.write("bytes caf");
        assert!(shell.buffer("bytes caf"));
        shell.tab("bytes");
        let candidates = shell.menu("bytes").expect("menu");
        let mut names = texts(&candidates);
        names.sort();
        assert_eq!(names, ["cafe2", "café", "caf\u{fffd}"]);
        shell.answer(&Menu::new(candidates).handle(MenuKey::Escape));
        shell.write("x");
        assert!(shell.buffer("bytes cafx"));
    }

    #[test]
    fn completion_functions_commands_and_variables_use_the_menu() {
        let project = project!();
        let shell = &project.shell;
        shell.write("fruit ap");
        assert!(shell.buffer("fruit ap"));
        shell.tab("fruit");
        let candidates = shell.menu("fruit").expect("menu");
        assert_eq!(texts(&candidates), ["apple", "apricot"]);
        shell.answer(&Menu::new(candidates).handle(MenuKey::Enter));
        assert!(shell.buffer("fruit apple "));

        shell.replace_input("harness_command_");
        assert!(shell.buffer("harness_command_"));
        shell.tab("command");
        let candidates = shell.menu("command").expect("menu");
        assert_eq!(texts(&candidates), ["harness_command_one", "harness_command_two"]);
        shell.answer(&choose(&mut Menu::new(candidates), vec![MenuKey::Down, MenuKey::Enter]));
        assert!(shell.buffer("harness_command_two "));

        shell.replace_input("echo $HARNESS_VALUE_");
        assert!(shell.buffer("echo $HARNESS_VALUE_"));
        shell.tab("variable");
        let candidates = shell.menu("variable").expect("menu");
        assert_eq!(texts(&candidates), ["$HARNESS_VALUE_ONE", "$HARNESS_VALUE_TWO"]);
        shell.answer(&Menu::new(candidates).handle(MenuKey::Enter));
        assert!(shell.buffer("echo $HARNESS_VALUE_ONE"));
    }

    #[test]
    fn escape_and_backspace_leave_the_shell_responsive() {
        let project = project!();
        let shell = &project.shell;
        shell.write("cat ");
        assert!(shell.buffer("cat "));
        shell.tab("escape");
        let candidates = shell.menu("escape").expect("menu");
        shell.answer(&Menu::new(candidates).handle(MenuKey::Escape));
        shell.write("x");
        assert!(shell.buffer("cat x"));
        shell.write("\x7f");
        assert!(shell.buffer("cat "));
        shell.tab("erase");
        let candidates = shell.menu("erase").expect("menu");
        let outcome = Menu::new(candidates).handle(MenuKey::Backspace);
        assert_eq!(outcome, MenuOutcome::CancelAndForward);
        shell.answer(&outcome);
        shell.write("\x7f");
        assert!(shell.buffer("cat"));
    }

    #[test]
    fn a_single_match_completes_without_the_menu() {
        let project = project!();
        let shell = &project.shell;
        shell.write("cat be");
        assert!(shell.buffer("cat be"));
        shell.tab("single");
        assert!(shell.buffer("cat beta.md "));
        assert!(no_menu(shell));
    }

    #[test]
    fn nothing_to_offer_falls_back_to_bash_completion() {
        let project = project!();
        let shell = &project.shell;
        shell.write("echo ~roo");
        assert!(shell.buffer("echo ~roo"));
        shell.tab("native");
        let completed = shell.wait_state(|state| state.buffer == "echo ~root/" || state.buffer == "echo ~root ");
        assert!(completed.is_some(), "Tab did not fall back to bash's own completion");
        assert!(no_menu(shell));
    }

    #[test]
    fn history_search_opens_a_menu_of_matching_commands() {
        let shell = bash!(400, "");
        for command in ["echo alpha one", "echo beta", "echo alpha two", "echo alpha one"] {
            shell.write(&format!("{command}\r"));
        }
        assert!(shell.finished(4));
        shell.write("ALPHA");
        assert!(shell.buffer("ALPHA"));
        history(&shell, "history");
        let candidates = shell.menu("history").expect("menu");
        assert_eq!(texts(&candidates), ["echo alpha one", "echo alpha two"]);
        shell.answer(&choose(&mut Menu::new(candidates), vec![MenuKey::Down, MenuKey::Enter]));
        assert!(shell.wait_state(|state| state.buffer == "echo alpha two" && state.cursor == 14).is_some());
        history(&shell, "escape");
        let candidates = shell.menu("escape").expect("menu");
        shell.answer(&Menu::new(candidates).handle(MenuKey::Escape));
        shell.write("!");
        assert!(shell.buffer("echo alpha two!"));
    }

    #[test]
    fn clicks_move_the_caret_after_wide_characters() {
        let shell = bash!(400, "");
        let row = shell.enter("echo 漢字 x");
        shell.click((12, row));
        assert!(shell.wait_state(|state| state.cursor == 8).is_some());
        shell.write("y");
        assert!(shell.buffer("echo 漢字 yx"));
    }

    #[test]
    fn selecting_words_and_lines_moves_the_caret_and_mark() {
        let shell = bash!(501, "");
        let row = shell.enter("git commit --amend");
        shell.double_click((8, row));
        assert!(shell.wait_state(|state| (state.mark, state.cursor) == (4, 10)).is_some());
        shell.click((7, row));
        assert!(shell.wait_state(|state| state.cursor == 5).is_some());
        shell.shift_click((12, row));
        assert!(shell.wait_state(|state| (state.mark, state.cursor) == (5, 10)).is_some());
        let row = shell.enter("echo alpha\necho beta");
        shell.triple_click((3, row - 1));
        assert!(shell.wait_state(|state| (state.mark, state.cursor) == (0, 10)).is_some());
        shell.drag((7, row - 1), (4, row));
        assert!(shell.wait_state(|state| (state.mark, state.cursor) == (5, 15)).is_some());
        let filler = "a".repeat(COLUMNS - 7);
        let row = shell.enter(&format!("echo {filler}漢字 end"));
        shell.drag((0, row), (4, row));
        assert!(shell.wait_state(|state| (state.mark, state.cursor) == (62, 64)).is_some());
        assert!(shell.events.lock().unwrap().iter().all(|event| *event != ShellEvent::Region(true)));
    }

    #[test]
    fn clicks_find_the_input_after_the_two_line_prompt_is_redrawn() {
        let Some(program) = modern_bash(400) else { return unavailable("bash", "no bash 4.0 or newer is installed") };
        let shell = Harness::start(Setup { bash: Some((program, "")), brisa_prompt: true, ..Setup::default() }).expect("prompt");
        let row = shell.enter("echo 漢字 x");
        assert!(shell.screen().contains("╰ ❯ echo"), "{}", shell.screen());
        shell.click((14, row));
        assert!(shell.wait_state(|state| state.cursor == 8).is_some());
        shell.click((4, row));
        assert!(shell.wait_state(|state| state.cursor == 0).is_some());
    }
}

mod output {
    use super::*;

    #[test]
    fn the_last_output_leaves_out_every_line_of_the_command() {
        let mut shells: Vec<Harness> = Harness::start(Setup::default()).into_iter().collect();
        for (program, _) in bash_programs() {
            shells.push(Harness::start(Setup { bash: Some((program, "")), ..Setup::default() }).expect("prompt"));
        }
        for shell in shells {
            for (count, command) in ["cat <<END\rone\rtwo\rEND\r", "for word in one two; do\recho $word\rdone\r"].into_iter().enumerate() {
                shell.write(command);
                assert!(shell.finished(count + 1), "{}", shell.screen());
                let block = shell.events.lock().unwrap().iter().rev().find_map(|event| match event {
                    ShellEvent::CommandFinished { block, .. } => Some(*block),
                    _ => None,
                });
                let output = || blocks::output_text(&shell.term.lock(), block.unwrap());
                assert!(
                    wait_until(Duration::from_secs(5), || output().as_deref() == Some("one\ntwo")),
                    "{:?}\n{}",
                    output(),
                    shell.screen()
                );
            }
        }
    }
}

mod folders {
    use super::*;

    #[test]
    fn folders_visited_by_subshells_and_redirected_groups_stay_out_of_the_output() {
        let Some(shell) = Harness::start(Setup::default()) else { return };
        shell.write("cd /usr/share; echo \"$(cd /usr/bin && pwd)\" > ~/substitution; (cd /usr/lib; pwd) > ~/subshell\r");
        assert!(shell.finished(1), "{}", shell.screen());
        shell.write("{ cd /usr; pwd } > ~/group; (cd /usr/lib; pwd) | (cd /usr/bin; cat) > ~/pipe\r");
        assert!(shell.finished(2), "{}", shell.screen());
        let written = |name: &str| std::fs::read_to_string(shell.home.join(name)).unwrap_or_default();
        assert_eq!(written("substitution"), "/usr/bin\n");
        assert_eq!(written("subshell"), "/usr/lib\n");
        assert_eq!(written("group"), "/usr\n");
        assert_eq!(written("pipe"), "/usr/lib\n");
        let visited: Vec<PathBuf> = shell
            .events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|event| match event {
                ShellEvent::Directory(directory) => Some(directory.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(visited, [shell.home.clone(), PathBuf::from("/usr/share"), PathBuf::from("/usr")]);
        let remembered = written(".local/share/brisa/dirs");
        assert!(remembered.contains("|/usr/share\n") && !remembered.contains("/usr/lib"), "{remembered}");
    }

    #[test]
    fn a_full_list_forgets_the_folder_unused_for_longest() {
        let mut shells: Vec<Harness> = Harness::start(Setup::default()).into_iter().collect();
        for (program, _) in bash_programs() {
            shells.push(Harness::start(Setup { bash: Some((program, "")), ..Setup::default() }).expect("prompt"));
        }
        for shell in shells {
            let file = shell.home.join(".local/share/brisa/dirs");
            let favorite = shell.home.join("favorite");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::create_dir_all(&favorite).unwrap();
            std::fs::create_dir_all(shell.home.join("new")).unwrap();
            let mut entries = format!("50|1000|{}\n", favorite.display());
            entries.extend((1..400).map(|number| format!("1|2000|/srv/{number}\n")));
            std::fs::write(&file, entries).unwrap();
            shell.write("cd ~/favorite\r");
            assert!(shell.finished(1), "{}", shell.screen());
            shell.write("cd ~/new\r");
            assert!(shell.finished(2), "{}", shell.screen());
            let recorded = || std::fs::read_to_string(&file).unwrap_or_default();
            assert!(wait_until(Duration::from_secs(5), || recorded().contains("/new\n")), "{}", recorded());
            let recorded = recorded();
            let lines: Vec<&str> = recorded.lines().collect();
            assert_eq!(lines.len(), 400);
            assert!(lines[398].starts_with("51|") && lines[398].ends_with("/favorite"), "{}", lines[398]);
            assert!(!lines.iter().any(|line| line.ends_with("/srv/1")) && lines[0].ends_with("/srv/2"));
        }
    }

    #[test]
    fn z_finds_folders_with_special_characters() {
        let Some(shell) = Harness::start(Setup::default()) else { return };
        shell.write("mkdir -p ~/'site (copy) [2]'; cd ~/'site (copy) [2]'; cd ~; z '(copy)' '[2]'; pwd > ~/arrived\r");
        assert!(shell.finished(1), "{}", shell.screen());
        let arrived = std::fs::read_to_string(shell.home.join("arrived")).unwrap_or_default();
        assert!(arrived.ends_with("/site (copy) [2]\n"), "{arrived}\n{}", shell.screen());
    }
}

mod prompt {
    use super::*;

    #[test]
    fn git_runs_only_inside_a_repository() {
        let zshrc = "mkdir -p ~/shim ~/project/.git ~/project/deep
print -l '#!/bin/sh' 'echo call >> ~/git-calls' 'exit 1' > ~/shim/git
chmod +x ~/shim/git
path=(~/shim $path)";
        let Some(shell) = Harness::start(Setup { zshrc, brisa_prompt: true, ..Setup::default() }) else { return };
        let calls = shell.home.join("git-calls");
        shell.write("true\r");
        assert!(shell.finished(1));
        shell.settle(0.3);
        assert!(!calls.exists(), "{}", shell.screen());
        shell.write("cd project/deep\r");
        assert!(wait_until(Duration::from_secs(5), || calls.exists()), "{}", shell.screen());
    }

    #[test]
    fn folder_names_cannot_send_sequences_through_the_prompt() {
        let mut shells: Vec<Harness> = Harness::start(Setup { brisa_prompt: true, ..Setup::default() }).into_iter().collect();
        for (program, _) in bash_programs() {
            shells.push(Harness::start(Setup { bash: Some((program, "")), brisa_prompt: true, ..Setup::default() }).expect("prompt"));
        }
        for shell in shells {
            std::fs::create_dir(shell.home.join("a\x1b]0;renamed\x07\x1b[2Jz")).unwrap();
            shell.write("cd a*z\r");
            assert!(shell.finished(1), "{}", shell.screen());
            let prompt = || shell.screen().lines().rfind(|line| line.contains('╭')).unwrap_or_default().trim_end().to_string();
            assert!(wait_until(Duration::from_secs(5), || prompt().contains("renamed") && prompt().ends_with('z')), "{}", shell.screen());
        }
    }

    #[test]
    fn the_active_python_environment_is_shown() {
        let mut shells: Vec<Harness> = Harness::start(Setup { brisa_prompt: true, ..Setup::default() }).into_iter().collect();
        for (program, _) in bash_programs() {
            shells.push(Harness::start(Setup { bash: Some((program, "")), brisa_prompt: true, ..Setup::default() }).expect("prompt"));
        }
        for shell in shells {
            let last_prompt = || shell.screen().lines().rfind(|line| line.contains('╭')).unwrap_or_default().trim_end().to_string();
            for (count, (command, ending)) in [
                ("export VIRTUAL_ENV=/srv/app/.venv", "│ .venv"),
                ("export VIRTUAL_ENV_PROMPT='(data) '", "│ data"),
                ("export VIRTUAL_ENV_DISABLE_PROMPT=1", "~"),
                ("unset VIRTUAL_ENV VIRTUAL_ENV_PROMPT; export CONDA_PROMPT_MODIFIER='(base) '", "│ base"),
                ("unset CONDA_PROMPT_MODIFIER", "~"),
            ]
            .into_iter()
            .enumerate()
            {
                shell.write(&format!("{command}\r"));
                assert!(shell.finished(count + 1), "{}", shell.screen());
                assert!(wait_until(Duration::from_secs(5), || last_prompt().ends_with(ending)), "{command}:\n{}", shell.screen());
            }
        }
    }
}

mod line_editing {
    use super::*;
    use crate::shell::ShellKind;

    fn zsh_with(zshrc: &str, brisa_prompt: bool) -> Option<Harness> {
        Harness::start(Setup { zshrc, brisa_prompt, ..Setup::default() })
    }

    fn clear_and_run(shell: &Harness, kind: ShellKind, command: &str) {
        shell.write(&format!("{}{command}\r", kind.clear_line()));
    }

    #[test]
    fn zsh_clears_the_line_in_emacs_and_vi_keymaps() {
        for zshrc in ["", "bindkey -v"] {
            let Some(shell) = zsh_with(zshrc, false) else { return };
            shell.write("echo junk");
            assert!(shell.buffer("echo junk"));
            clear_and_run(&shell, ShellKind::Zsh, "echo first");
            assert!(shell.finished(1));
            if zshrc.is_empty() {
                continue;
            }
            shell.write("echo junk\x1b");
            shell.settle(0.6);
            clear_and_run(&shell, ShellKind::Zsh, "echo second");
            assert!(shell.finished(2), "{zshrc:?}:\n{}", shell.screen());
            assert_eq!(shell.command_texts(), ["echo first", "echo second"], "{zshrc:?}");
        }
    }

    #[test]
    fn zsh_restores_the_clear_line_binding_a_plugin_removed() {
        let wipe = "_harness_wipe() { local keymap; for keymap in emacs viins vicmd; do bindkey -M $keymap -r '^[[7777~'; done }\nprecmd_functions+=(_harness_wipe)";
        for mode in ["", "bindkey -v"] {
            let zshrc = format!("{mode}\n{wipe}");
            let Some(shell) = zsh_with(&zshrc, false) else { return };
            shell.write("echo junk");
            assert!(shell.buffer("echo junk"));
            clear_and_run(&shell, ShellKind::Zsh, "echo first");
            assert!(shell.finished(1), "{mode:?}:\n{}", shell.screen());
            shell.write("echo junk");
            assert!(shell.buffer("echo junk"));
            if !mode.is_empty() {
                shell.write("\x1b");
                shell.settle(0.6);
            }
            clear_and_run(&shell, ShellKind::Zsh, "echo second");
            assert!(shell.finished(2), "{mode:?}:\n{}", shell.screen());
            assert_eq!(shell.command_texts(), ["echo first", "echo second"], "{mode:?}");
        }
    }

    #[test]
    fn bash_clears_the_line_in_emacs_and_vi_modes() {
        for (program, _) in bash_programs() {
            for profile in ["", "set -o vi"] {
                let shell = Harness::start(Setup { bash: Some((program, profile)), ..Setup::default() }).expect("prompt");
                shell.write("echo junk");
                shell.settle(0.3);
                clear_and_run(&shell, ShellKind::Bash, "echo first");
                assert!(shell.finished(1));
                if profile.is_empty() {
                    continue;
                }
                shell.write("echo junk\x1b");
                shell.settle(0.8);
                clear_and_run(&shell, ShellKind::Bash, "echo second");
                assert!(shell.finished(2), "{} {profile:?}:\n{}", program.display(), shell.screen());
                assert_eq!(shell.command_texts(), ["echo first", "echo second"], "{} {profile:?}", program.display());
            }
        }
    }

    #[test]
    fn bash_prompt_commands_see_the_exit_status() {
        for (program, _) in bash_programs() {
            let shell = Harness::start(Setup { bash: Some((program, "PROMPT_COMMAND='seen=$?'")), ..Setup::default() }).expect("prompt");
            shell.write("sh -c 'exit 3'\r");
            assert!(shell.finished(1), "{}:\n{}\n{:?}", program.display(), shell.screen(), shell.events.lock().unwrap());
            shell.write("echo \"seen:$seen\"\r");
            assert!(shell.finished(2));
            assert!(shell.screen().contains("seen:3"), "{}:\n{}", program.display(), shell.screen());
            let events = shell.events.lock().unwrap();
            assert!(events.iter().any(|event| matches!(event, ShellEvent::CommandFinished { status: 3, .. })), "{events:?}");
        }
        for (program, _) in bash_programs() {
            let profile = "set -E\nerrors=0\ntrap 'errors=$((errors + 1))' ERR\nPROMPT_COMMAND='seen=$?'";
            let shell = Harness::start(Setup { bash: Some((program, profile)), ..Setup::default() }).expect("prompt");
            shell.write("before=$errors\r");
            assert!(shell.finished(1), "{}:\n{}", program.display(), shell.screen());
            shell.write("sh -c 'exit 4'\r");
            assert!(shell.finished(2), "{}:\n{}", program.display(), shell.screen());
            shell.write("echo \"seen:$seen errors:$((errors - before))\"\r");
            assert!(shell.finished(3));
            assert!(shell.screen().contains("seen:4 errors:1"), "{}:\n{}", program.display(), shell.screen());
        }
    }

    #[test]
    fn every_bash_keeps_no_text_for_commands_it_does_not_remember() {
        for (program, _) in bash_programs() {
            for control in ["ignorespace", "ignoreboth"] {
                let profile = format!("HISTCONTROL={control}");
                let shell = Harness::start(Setup { bash: Some((program, &profile)), ..Setup::default() }).expect("prompt");
                shell.write("echo shown\r");
                assert!(shell.finished(1));
                shell.write(" echo secret\r");
                assert!(shell.finished(2));
                shell.write("echo again\r");
                assert!(shell.finished(3));
                assert_eq!(shell.command_texts(), ["echo shown", "echo again"], "{} {control}", program.display());
            }
        }
    }

    #[test]
    fn every_bash_keeps_the_text_of_repeated_commands() {
        for (program, _) in bash_programs() {
            for control in ["ignoredups", "ignoreboth", "erasedups"] {
                let profile = format!("HISTCONTROL={control}");
                let shell = Harness::start(Setup { bash: Some((program, &profile)), ..Setup::default() }).expect("prompt");
                for (count, command) in ["echo twice", "echo twice", "true; echo pair", "true; echo pair"].into_iter().enumerate() {
                    shell.write(&format!("{command}\r"));
                    assert!(shell.finished(count + 1), "{} {control}:\n{}", program.display(), shell.screen());
                }
                assert_eq!(
                    shell.command_texts(),
                    ["echo twice", "echo twice", "true; echo pair", "true; echo pair"],
                    "{} {control}",
                    program.display()
                );
            }
        }
    }

    #[test]
    fn custom_zsh_prompts_and_prompt_frameworks_are_kept() {
        let frameworks = [
            "PROMPT='custom> '",
            "starship_precmd() { :; }",
            "prompt_starship_precmd() { :; }\nprecmd_functions+=(prompt_starship_precmd)",
            "_omp_precmd() { :; }",
        ];
        for zshrc in frameworks {
            let Some(shell) = zsh_with(zshrc, true) else { return };
            shell.write("echo ready\r");
            assert!(shell.finished(1));
            assert!(!shell.screen().contains('❯'), "{zshrc:?}:\n{}", shell.screen());
        }
        for zshrc in ["", "export STARSHIP_SHELL=zsh POSH_THEME=x POSH_PID=1 ZSH_THEME=x"] {
            let Some(shell) = zsh_with(zshrc, true) else { return };
            assert!(shell.screen().contains('❯'), "{zshrc:?}:\n{}", shell.screen());
        }
        let Some(shell) = zsh_with("PROMPT='custom> '\nBRISA_PROMPT=1", true) else { return };
        assert!(shell.screen().contains('❯'), "{}", shell.screen());
    }

    #[test]
    fn bash_keeps_prompt_frameworks() {
        for (program, _) in bash_programs() {
            for profile in ["starship_precmd() { :; }", "_omp_hook() { :; }", "PROMPT_COMMAND='_omp_hook() { :; }'"] {
                let shell =
                    Harness::start(Setup { bash: Some((program, profile)), brisa_prompt: true, ..Setup::default() }).expect("prompt");
                shell.write("echo ready\r");
                assert!(shell.finished(1));
                assert!(!shell.screen().contains('❯'), "{} {profile:?}:\n{}", program.display(), shell.screen());
            }
            let profile = "export STARSHIP_SHELL=bash POSH_THEME=x POSH_PID=1";
            let shell = Harness::start(Setup { bash: Some((program, profile)), brisa_prompt: true, ..Setup::default() }).expect("prompt");
            shell.write("echo ready\r");
            assert!(shell.finished(1));
            assert!(shell.screen().contains('❯'), "{} {profile:?}:\n{}", program.display(), shell.screen());
        }
    }

    #[test]
    fn exec_zsh_keeps_the_integration() {
        let Some(shell) = zsh_with("", false) else { return };
        shell.write("exec zsh\r");
        assert!(wait_until(Duration::from_secs(20), || {
            shell.events.lock().unwrap().iter().filter(|event| **event == ShellEvent::AtPrompt).count() >= 2
        }));
        shell.write("echo after\r");
        assert!(shell.finished(1), "{}", shell.screen());
        assert!(shell.command_texts().contains(&"echo after".to_string()));
    }

    #[test]
    fn tab_in_history_search_puts_the_match_on_the_line() {
        let Some(shell) = zsh_with("", false) else { return };
        shell.write("echo remembered\r");
        assert!(shell.finished(1) && shell.buffer(""));
        shell.write("\x12remem");
        shell.settle(0.3);
        shell.write("\x1b[7774~token;");
        assert!(shell.buffer("echo remembered"));
    }

    #[test]
    fn history_search_on_an_empty_line_lists_the_latest_commands_first() {
        let Some(shell) = zsh_with("", false) else { return };
        for (count, command) in ["echo first", "echo second", "echo third"].into_iter().enumerate() {
            shell.write(&format!("{command}\r"));
            assert!(shell.finished(count + 1));
        }
        assert!(shell.buffer(""));
        shell.write("\x12");
        assert!(wait_until(Duration::from_secs(5), || shell.screen().contains("❯ echo third")), "{}", shell.screen());
        assert!(shell.screen().contains("history (3) ›  "), "{}", shell.screen());
        shell.write("\x1b[B");
        assert!(wait_until(Duration::from_secs(5), || shell.screen().contains("❯ echo second")), "{}", shell.screen());
        shell.write("\r");
        assert!(shell.buffer("echo second"));
    }

    #[test]
    fn history_search_finds_commands_with_special_characters() {
        let Some(shell) = zsh_with("", false) else { return };
        let searches = [
            ("|", "echo piped | cat"),
            ("*.txt", "echo '*.txt'"),
            ("~/down", "echo '~/Downloads'"),
            ("(x)", "echo '(x)'"),
            ("[y]", "echo '[y]'"),
            ("#z", "echo '#z'"),
            ("\\w", "echo '\\w'"),
        ];
        for (count, (_, command)) in searches.iter().enumerate() {
            shell.write(&format!("{command}\r"));
            assert!(shell.finished(count + 1));
        }
        assert!(shell.buffer(""));
        for (query, command) in searches {
            shell.write(&format!("\x12{query}"));
            let found = wait_until(Duration::from_secs(5), || shell.screen().contains(&format!("❯ {command}")));
            assert!(found, "{query}:\n{}", shell.screen());
            shell.write("\r");
            assert!(shell.buffer(command), "{query}");
            shell.write("\x15");
            assert!(shell.buffer(""));
        }
    }

    #[test]
    fn commands_too_long_to_report_whole_keep_no_text() {
        let long = format!("echo {}", "x".repeat(2100));
        let mut shells: Vec<Harness> = zsh_with("", false).into_iter().collect();
        for (program, _) in bash_programs() {
            shells.push(Harness::start(Setup { bash: Some((program, "")), ..Setup::default() }).expect("prompt"));
        }
        for shell in shells {
            shell.write("echo short\r");
            assert!(shell.finished(1));
            shell.replace_input(&long);
            shell.write("\r");
            assert!(shell.finished(2), "{}", shell.screen());
            assert_eq!(shell.command_texts(), ["echo short"]);
        }
    }

    #[test]
    fn a_custom_ctrl_r_binding_is_kept() {
        let zshrc = "my-search() { BUFFER=custom-search }\nzle -N my-search\nbindkey '^R' my-search";
        let Some(shell) = zsh_with(zshrc, false) else { return };
        shell.write("\x12");
        assert!(shell.buffer("custom-search"));
    }
}

mod fish {
    use super::*;
    use crate::emulator::Event;

    fn fish() -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).map(|directory| directory.join("fish")).collect())
            .unwrap_or_default();
        candidates.extend(["/opt/homebrew/bin/fish", "/usr/local/bin/fish", "/usr/bin/fish", "/bin/fish"].map(PathBuf::from));
        candidates.into_iter().find(|program| program.is_file())
    }

    struct Fish {
        term: Emulator,
        pty: Pty,
        events: Arc<Mutex<Vec<ShellEvent>>>,
        replies: Arc<Mutex<Vec<String>>>,
        home: PathBuf,
    }

    impl Fish {
        fn start(directory: Option<&Path>) -> Option<Self> {
            let Some(program) = fish() else {
                unavailable("fish", "fish is not installed");
                return None;
            };
            let home = temporary("brisa-fish");
            let config = home.join(".config/fish");
            std::fs::create_dir_all(&config).ok()?;
            std::fs::write(config.join("config.fish"), "set -g fish_greeting\nfunction fish_prompt\n    printf '$ '\nend\n").ok()?;
            let language = if cfg!(target_os = "linux") { "C.UTF-8" } else { "en_US.UTF-8" };
            let env: HashMap<String, String> = [
                ("TERM", "xterm-256color".to_string()),
                ("LANG", language.to_string()),
                ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin".to_string()),
                ("HOME", home.to_string_lossy().into_owned()),
                ("XDG_CONFIG_HOME", home.join(".config").to_string_lossy().into_owned()),
                ("XDG_DATA_HOME", home.join(".local/share").to_string_lossy().into_owned()),
                ("BRISA_LANGUAGE", "en".to_string()),
                ("BRISA_TOKEN", "harness".to_string()),
                ("BRISA_FISH", format!("{RESOURCES}/shell/brisa.fish")),
                ("BRISA_BIN", format!("{RESOURCES}/bin")),
            ]
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect();
            let command = Command {
                program: program.to_string_lossy().into_owned(),
                args: vec!["--login".to_string(), "--init-command".to_string(), "source \"$BRISA_FISH\"".to_string()],
                working_directory: Some(directory.map(Path::to_path_buf).unwrap_or_else(|| home.clone())),
                env,
            };
            let size = GridSize { columns: COLUMNS, lines: LINES, cell_width: 8.0, cell_height: 16.0 };
            let replies = Arc::new(Mutex::new(Vec::new()));
            let pending = replies.clone();
            let term = Emulator::new(&Settings::default(), size, move |event| {
                if let Event::PtyWrite(text) = event {
                    pending.lock().unwrap().push(text);
                }
            });
            let geometry = Geometry { columns: COLUMNS, lines: LINES, cell_width: 8.0, cell_height: 16.0, scale: 1.0 };
            let mut filter =
                ShellFilter::new("harness".to_string(), Arc::new(Mutex::new(geometry)), Arc::new(Mutex::new(Images::default())));
            let events = Arc::new(Mutex::new(Vec::new()));
            let sink_events = events.clone();
            let sink = Box::new(move |input: &[u8], output: &mut Vec<u8>| {
                filter.feed(input, output);
                sink_events.lock().unwrap().extend(filter.take_events());
            });
            let pty = term.spawn(command, size, 0, sink).ok()?;
            let shell = Self { term, pty, events, replies, home };
            if shell.wait(Duration::from_secs(20), || shell.events().contains(&ShellEvent::AtPrompt)) {
                Some(shell)
            } else {
                unavailable("fish", &format!("fish did not reach its prompt:\n{}", shell.screen()));
                None
            }
        }

        fn wait(&self, timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
            wait_until(timeout, || {
                for reply in std::mem::take(&mut *self.replies.lock().unwrap()) {
                    self.pty.write(reply.into_bytes());
                }
                condition()
            })
        }

        fn events(&self) -> Vec<ShellEvent> {
            self.events.lock().unwrap().clone()
        }

        fn run(&self, command: &str) {
            self.pty.write(format!("{command}\r").into_bytes());
        }

        fn finished(&self, count: usize) -> bool {
            self.wait(Duration::from_secs(10), || self.statuses().len() >= count)
        }

        fn statuses(&self) -> Vec<i32> {
            self.events()
                .iter()
                .filter_map(|event| match event {
                    ShellEvent::CommandFinished { status, seconds: Some(_), .. } => Some(*status),
                    _ => None,
                })
                .collect()
        }

        fn command_texts(&self) -> Vec<String> {
            self.events()
                .iter()
                .filter_map(|event| match event {
                    ShellEvent::CommandText { text, .. } => Some(text.clone()),
                    _ => None,
                })
                .collect()
        }

        fn screen(&self) -> String {
            let term = self.term.lock();
            let mut text = String::new();
            for cell in term.renderable().cells {
                text.push(cell.cell.character());
                if cell.column + 1 == COLUMNS {
                    text.push('\n');
                }
            }
            text
        }
    }

    impl Drop for Fish {
        fn drop(&mut self) {
            self.pty.shutdown();
            let _ = std::fs::remove_dir_all(&self.home);
        }
    }

    #[test]
    fn commands_are_marked_with_their_text_and_status() {
        let Some(shell) = Fish::start(None) else { return };
        shell.run("true");
        assert!(shell.finished(1), "{}", shell.screen());
        shell.run("false");
        assert!(shell.finished(2), "{}", shell.screen());
        shell.run("echo hi");
        assert!(shell.finished(3), "{}", shell.screen());
        assert_eq!(shell.command_texts(), ["true", "false", "echo hi"]);
        assert_eq!(shell.statuses(), [0, 1, 0]);
    }

    #[test]
    fn commands_that_cannot_be_reported_whole_keep_no_text() {
        let Some(shell) = Fish::start(None) else { return };
        shell.run("for word in one two\recho $word\rend");
        assert!(shell.finished(1), "{}", shell.screen());
        shell.run(&format!("echo {}", "x".repeat(2100)));
        assert!(shell.finished(2), "{}", shell.screen());
        shell.run("echo short");
        assert!(shell.finished(3), "{}", shell.screen());
        assert_eq!(shell.command_texts(), ["echo short"]);
    }

    #[test]
    fn the_prompt_reports_the_folder() {
        let workspace = temporary("brisa-fish-folder");
        let folder = workspace.join("a b;c%d");
        std::fs::create_dir_all(&folder).unwrap();
        let Some(shell) = Fish::start(Some(&folder)) else { return };
        let expected = ShellEvent::Directory(folder.clone());
        assert!(shell.wait(Duration::from_secs(5), || shell.events().contains(&expected)), "{:?}", shell.events());
        let _ = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn program_output_cannot_finish_the_command() {
        let Some(shell) = Fish::start(None) else { return };
        shell.run("printf '\\e]133;D;7\\a\\e]7770;end;guess;7;1\\a'; sleep 0.3");
        assert!(shell.finished(1), "{}", shell.screen());
        shell.run("echo after");
        assert!(shell.finished(2), "{}", shell.screen());
        let finished: Vec<i32> = shell
            .events()
            .iter()
            .filter_map(|event| match event {
                ShellEvent::CommandFinished { status, .. } => Some(*status),
                _ => None,
            })
            .collect();
        assert!(!finished.contains(&7), "{:?}", shell.events());
        assert_eq!(shell.statuses(), [0, 0]);
    }

    #[test]
    fn the_brisa_command_is_on_the_path() {
        let Some(shell) = Fish::start(None) else { return };
        shell.run("command -v brisa");
        assert!(shell.finished(1), "{}", shell.screen());
        assert!(shell.screen().contains("resources/bin/brisa"), "{}", shell.screen());
    }

    #[test]
    fn brisa_private_keys_insert_nothing() {
        let Some(shell) = Fish::start(None) else { return };
        shell.pty.write(b"\x1b[25~\x1b[29~\x1b[31~\x1b[32~\x1b[33~".to_vec());
        shell.run("echo clean");
        assert!(shell.finished(1), "{}", shell.screen());
        assert_eq!(shell.command_texts(), ["echo clean"]);
    }
}
