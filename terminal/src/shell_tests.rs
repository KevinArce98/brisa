use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::tty::{self, Options, Shell};

use crate::blocks;
use crate::images::{Geometry, ImageStore};
use crate::menu::{self, Candidate, Menu, MenuKey, MenuOutcome};
use crate::shell_stream::{FilteredPty, ShellEvent, ShellFilter};
use crate::terminal::GridSize;

const RESOURCES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/resources");
const COLUMNS: usize = 64;
const LINES: usize = 16;

#[derive(Clone)]
struct Quiet;

impl EventListener for Quiet {}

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

#[derive(Default)]
struct Setup<'a> {
    brisa_prompt: bool,
    directory: Option<&'a Path>,
    zshrc: &'a str,
}

struct Harness {
    term: Arc<FairMutex<Term<Quiet>>>,
    sender: EventLoopSender,
    events: Arc<Mutex<Vec<ShellEvent>>>,
    home: PathBuf,
    state_file: PathBuf,
}

impl Harness {
    fn start(setup: Setup) -> Option<Self> {
        let zsh = zsh()?;
        let home = temporary("brisa-shell");
        let state_file = home.join("line-state");
        let prompt = if setup.brisa_prompt { "" } else { "BRISA_PROMPT=0\nPROMPT='$ '" };
        let startup = format!(
            "{prompt}\nHISTFILE=/dev/null\nHISTSIZE=100\n\
             orig-harness-report-state() {{\n  print -rn -- \"$REGION_ACTIVE\"$'\\0'\"$MARK\"$'\\0'\"$CURSOR\"$'\\0'\"$POSTDISPLAY\"$'\\0'\"$BUFFER\" >| {}\n}}\n\
             zle -N orig-harness-report-state\nbindkey '^[[7799~' orig-harness-report-state\n{}\n",
            state_file.display(),
            setup.zshrc
        );
        std::fs::write(home.join(".zshrc"), startup).ok()?;

        let integration = format!("{RESOURCES}/zsh");
        let env: HashMap<String, String> = [
            ("TERM", "xterm-256color".to_string()),
            ("LANG", "en_US.UTF-8".to_string()),
            ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin".to_string()),
            ("HOME", home.to_string_lossy().into_owned()),
            ("ZDOTDIR", integration.clone()),
            ("BRISA_ZSH", integration),
            ("BRISA_USER_ZDOTDIR", home.to_string_lossy().into_owned()),
            ("BRISA_LANGUAGE", "en".to_string()),
            ("BRISA_TOKEN", "harness".to_string()),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect();
        let options = Options {
            shell: Some(Shell::new(zsh.to_string_lossy().into_owned(), vec!["-l".to_string()])),
            working_directory: Some(setup.directory.map(Path::to_path_buf).unwrap_or_else(|| home.clone())),
            drain_on_exit: false,
            env,
        };
        let size = GridSize { columns: COLUMNS, lines: LINES, cell_width: 8.0, cell_height: 16.0 };
        let window = WindowSize { num_lines: LINES as u16, num_cols: COLUMNS as u16, cell_width: 8, cell_height: 16 };
        let term = Arc::new(FairMutex::new(Term::new(Config::default(), &size, Quiet)));
        let pty = tty::new(&options, window, 0).ok()?;
        let geometry = Geometry { columns: COLUMNS, lines: LINES, cell_width: 8.0, cell_height: 16.0, scale: 1.0 };
        let filter = ShellFilter::new(
            "harness".to_string(),
            Arc::new(Mutex::new(geometry)),
            Arc::new(Mutex::new(ImageStore::default())),
        );
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink_events = events.clone();
        let sink = Box::new(move |batch: Vec<ShellEvent>| sink_events.lock().unwrap().extend(batch));
        let pty = FilteredPty::new(pty, filter, sink);
        let event_loop = EventLoop::new(term.clone(), Quiet, pty, false, false).ok()?;
        let sender = event_loop.channel();
        event_loop.spawn();
        let harness = Self { term, sender, events, home, state_file };
        harness.wait_for_prompt().then_some(harness)
    }

    fn wait_for_prompt(&self) -> bool {
        let ready = wait_until(Duration::from_secs(10), || {
            self.events.lock().unwrap().iter().any(|event| *event == ShellEvent::AtPrompt)
        });
        ready && self.state().is_some()
    }

    fn write(&self, text: &str) {
        let _ = self.sender.send(Msg::Input(text.as_bytes().to_vec().into()));
    }

    fn replace_input(&self, text: &str) {
        self.write(&format!("\x15\x1b[200~{text}\x1b[201~"));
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
        let term = self.term.lock();
        let point = term.grid().cursor.point;
        (point.column.0, point.line.0.max(0) as usize)
    }

    fn enter(&self, text: &str) -> usize {
        self.replace_input(text);
        assert!(self.buffer(text), "input never reached zsh: {text:?}");
        self.cursor().1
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
            if let Some(position) = position {
                if let ShellEvent::Menu { items, .. } = events.remove(position) {
                    let fields: Vec<&str> = items.iter().map(String::as_str).collect();
                    found = Some(menu::parse(&fields));
                }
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
        let _ = self.sender.send(Msg::Shutdown);
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

macro_rules! harness {
    ($setup:expr) => {
        match Harness::start($setup) {
            Some(harness) => harness,
            None => {
                eprintln!("skipped: zsh did not reach its prompt");
                return;
            }
        }
    };
}

fn texts(candidates: &[Candidate]) -> Vec<String> {
    candidates.iter().map(|candidate| candidate.text.clone()).collect()
}

const REDRAW_BINDING: &str = "_harness_redraw() { zle reset-prompt }\nzle -N _harness_redraw\nbindkey '^[[7798~' _harness_redraw";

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
        let Some(english) = run("en") else { return };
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
    }

    #[test]
    fn command_line_tool_falls_back_to_the_locale() {
        if zsh().is_none() {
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

mod mouse_editing {
    use super::*;

    fn shell() -> Option<Harness> {
        Harness::start(Setup { zshrc: REDRAW_BINDING, ..Setup::default() })
    }

    macro_rules! shell {
        () => {
            match shell() {
                Some(harness) => harness,
                None => {
                    eprintln!("skipped: zsh did not reach its prompt");
                    return;
                }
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
        let initialized = std::process::Command::new("/usr/bin/git")
            .args(["init", "-q"])
            .arg(&repository)
            .status()
            .is_ok_and(|status| status.success());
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
        let prompted = harness!(Setup { brisa_prompt: true, directory: Some(&repository), zshrc: &zshrc });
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
_harness_register() {\n  compdef _harness_fruit fruit\n  precmd_functions=(${precmd_functions:#_harness_register})\n}\n\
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
                None => {
                    eprintln!("skipped: zsh did not reach its prompt");
                    return;
                }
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
