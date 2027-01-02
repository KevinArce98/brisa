use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::blocks;
use crate::emulator::{Command, Emulator, GridSize, Pty, Settings};
use crate::images::{Geometry, Images};
use crate::menu::{self, Candidate, Menu, MenuKey, MenuOutcome};
use crate::shell::{EditorRequest, LineEditor, POWERSHELL_INTEGRATION};
use crate::shell_stream::{ShellEvent, ShellFilter};

const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/resources/shell/brisa.ps1");
const REQUIRED_SHELLS: &str = "BRISA_REQUIRE_SHELLS";
const COLUMNS: usize = 64;
const LINES: usize = 16;
const REPORT_STATE: &str = "\x1b[23;8~";
const CLEAR_LINE: &str = "\x1b[1;5F\x1b[1;5H";

const HARNESS: &str = r#"
Set-PSReadLineOption -HistorySavePath $env:HARNESS_HISTORY -BellStyle None
Set-PSReadLineKeyHandler -Chord 'Ctrl+Alt+Shift+F11' -ScriptBlock {
    $buffer = $null
    $cursor = 0
    [Microsoft.PowerShell.PSConsoleReadLine]::GetBufferState([ref]$buffer, [ref]$cursor)
    $count = __brisaSelectionCount
    $region = if ($count -gt 0) { 1 } else { 0 }
    if ($count -gt 0) { [void](__brisaSelectionCount ($count + 1)) }
    $state = "$region`0$(__brisaMark)`0$cursor`0`0$buffer"
    [IO.File]::WriteAllText("$env:HARNESS_STATE.tmp", $state)
    Move-Item -LiteralPath "$env:HARNESS_STATE.tmp" -Destination $env:HARNESS_STATE -Force
}
"#;

#[derive(Clone, Debug, PartialEq, Eq)]
struct LineState {
    buffer: String,
    cursor: usize,
    mark: usize,
    region: bool,
}

impl LineState {
    fn selected(&self) -> Option<String> {
        if !self.region {
            return None;
        }
        let units: Vec<u16> = self.buffer.encode_utf16().collect();
        let (low, high) = (self.mark.min(self.cursor), self.mark.max(self.cursor));
        (high <= units.len()).then(|| String::from_utf16_lossy(&units[low..high]))
    }
}

fn powershell() -> Option<&'static Path> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let directories: Vec<PathBuf> = std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default();
            let in_path = |name: &str| directories.iter().map(|directory| directory.join(name)).find(|program| program.is_file());
            let system = std::env::var_os("SystemRoot")
                .map(|root| PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
                .filter(|program| program.is_file());
            in_path("pwsh.exe").or_else(|| in_path("powershell.exe")).or(system)
        })
        .as_deref()
}

fn temporary(prefix: &str) -> PathBuf {
    let mut bytes = [0u8; 8];
    let _ = getrandom::fill(&mut bytes);
    let suffix: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let directory = std::env::temp_dir().join(format!("{prefix}-{suffix}"));
    std::fs::create_dir_all(&directory).unwrap();
    plain_path(directory.canonicalize().unwrap())
}

fn unavailable(reason: &str) {
    let required = std::env::var(REQUIRED_SHELLS).is_ok_and(|shells| shells.split([',', ' ']).any(|name| name == "powershell"));
    assert!(!required, "{REQUIRED_SHELLS} asks for powershell, but {reason}");
    eprintln!("skipped: {reason}");
}

fn plain_path(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(plain) if !plain.starts_with("UNC\\") => PathBuf::from(plain),
        _ => path,
    }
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

fn quoted(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', "''"))
}

const SHELLS_AT_ONCE: usize = 4;

static RUNNING: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

struct Slot;

impl Slot {
    fn take() -> Self {
        let (count, freed) = &RUNNING;
        let mut running = freed.wait_while(count.lock().unwrap(), |running| *running >= SHELLS_AT_ONCE).unwrap();
        *running += 1;
        Slot
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let (count, freed) = &RUNNING;
        *count.lock().unwrap() -= 1;
        freed.notify_one();
    }
}

#[derive(Default)]
struct Setup<'a> {
    brisa_prompt: bool,
    directory: Option<&'a Path>,
    profile: &'a str,
}

struct Harness {
    term: Emulator,
    pty: Pty,
    events: Arc<Mutex<Vec<ShellEvent>>>,
    home: PathBuf,
    state_file: PathBuf,
    folders: Vec<PathBuf>,
    _slot: Slot,
}

impl Harness {
    fn start(setup: Setup) -> Option<Self> {
        let Some(program) = powershell() else {
            unavailable("PowerShell is not installed");
            return None;
        };
        let slot = Slot::take();
        let home = temporary("brisa-powershell");
        let state_file = home.join("line-state");
        let harness = home.join("harness.ps1");
        std::fs::write(&harness, format!("{HARNESS}\n{}\n", setup.profile)).ok()?;
        let env: HashMap<String, String> = [
            ("TERM", "xterm-256color".to_string()),
            ("BRISA_LANGUAGE", "en".to_string()),
            ("BRISA_TOKEN", "harness".to_string()),
            ("BRISA_POWERSHELL", SCRIPT.replace('/', "\\")),
            ("BRISA_DIRS_FILE", home.join("dirs").display().to_string()),
            ("BRISA_PROMPT", if setup.brisa_prompt { "1" } else { "0" }.to_string()),
            ("HARNESS_STATE", state_file.display().to_string()),
            ("HARNESS_HISTORY", home.join("history.txt").display().to_string()),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect();
        let prompt = if setup.brisa_prompt { "" } else { "function global:prompt { '$ ' }; " };
        let command = format!("{prompt}{POWERSHELL_INTEGRATION}; . ([ScriptBlock]::Create([IO.File]::ReadAllText({})))", quoted(&harness));
        let command = Command {
            program: program.to_string_lossy().into_owned(),
            args: vec!["-NoLogo".to_string(), "-NoProfile".to_string(), "-NoExit".to_string(), "-Command".to_string(), command],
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
        let pty = term.spawn(command, size, 0, sink).ok()?;
        let folders = vec![home.clone()];
        let harness = Self { term, pty, events, home, state_file, folders, _slot: slot };
        if harness.wait_for_prompt() {
            Some(harness)
        } else {
            unavailable(&format!("{} did not reach its prompt:\n{}", program.display(), harness.screen()));
            None
        }
    }

    fn owning(mut self, folder: PathBuf) -> Self {
        self.folders.push(folder);
        self
    }

    fn wait_for_prompt(&self) -> bool {
        let ready = wait_until(Duration::from_secs(30), || self.events.lock().unwrap().contains(&ShellEvent::AtPrompt));
        ready && self.state().is_some()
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
        wait_until(Duration::from_secs(15), || {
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

    fn request(&self, request: EditorRequest) -> &'static str {
        LineEditor::PowerShell.sequence(request).expect("PowerShell answers every request")
    }

    fn run(&self, command: &str) {
        self.write(&format!("{command}\r"));
    }

    fn state(&self) -> Option<LineState> {
        let _ = std::fs::remove_file(&self.state_file);
        self.write(REPORT_STATE);
        let mut parts: Vec<String> = Vec::new();
        wait_until(Duration::from_secs(5), || {
            let Ok(bytes) = std::fs::read(&self.state_file) else { return false };
            parts = String::from_utf8_lossy(&bytes).splitn(5, '\0').map(str::to_string).collect();
            parts.len() == 5
        });
        if parts.len() != 5 {
            return None;
        }
        Some(LineState { region: parts[0] == "1", mark: parts[1].parse().ok()?, cursor: parts[2].parse().ok()?, buffer: parts[4].clone() })
    }

    fn wait_state(&self, condition: impl Fn(&LineState) -> bool) -> Option<LineState> {
        let mut latest = None;
        let matched = wait_until(Duration::from_secs(8), || {
            latest = self.state();
            latest.as_ref().is_some_and(&condition)
        });
        if !matched {
            eprintln!("last line state: {latest:?}\n{}", self.screen());
        }
        matched.then_some(latest).flatten()
    }

    fn buffer(&self, expected: &str) -> bool {
        self.wait_state(|state| state.buffer == expected).is_some()
    }

    fn selection(&self, expected: &str) -> Option<LineState> {
        self.wait_state(|state| state.selected().as_deref() == Some(expected))
    }

    fn highlighted(&self, row: usize) -> String {
        let term = self.term.lock();
        let cells: Vec<_> = term.renderable().cells.filter(|cell| cell.line == row).collect();
        let normal = cells.last().map(|cell| format!("{:?}", cell.cell.background())).unwrap_or_default();
        cells.iter().filter(|cell| format!("{:?}", cell.cell.background()) != normal).map(|cell| cell.cell.character()).collect()
    }

    fn highlights(&self, row: usize, expected: &str) -> bool {
        let shown = wait_until(Duration::from_secs(5), || self.highlighted(row) == expected);
        if !shown {
            eprintln!("highlighted on row {row}: {:?}\n{}", self.highlighted(row), self.screen());
        }
        shown
    }

    fn cursor(&self) -> (usize, usize) {
        let point = self.term.lock().cursor_point();
        (point.column, point.line.max(0) as usize)
    }

    fn enter(&self, text: &str) -> usize {
        self.write(&format!("{CLEAR_LINE}{text}"));
        assert!(self.buffer(text), "input never reached the shell: {text:?}");
        let drawn = wait_until(Duration::from_secs(5), || blocks::input_ending_at_cursor(&self.term.lock()).as_deref() == Some(text));
        assert!(drawn, "input never reached the screen: {text:?}\n{}", self.screen());
        self.cursor().1
    }

    fn edit(&self, mode: char, from: (usize, usize), to: (usize, usize)) {
        let prefix = self.request(EditorRequest::MouseEdit);
        let sequence = blocks::edit_sequence(&self.term.lock(), prefix, mode, (from.1, from.0), (to.1, to.0)).expect("input start");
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
        self.write(&format!("{}{token};", self.request(EditorRequest::CompletionMenu)));
    }

    fn history(&self, token: &str) {
        self.write(&format!("{}{token};", self.request(EditorRequest::HistoryMenu)));
    }

    fn menu(&self, token: &str) -> Option<Vec<Candidate>> {
        let mut found = None;
        wait_until(Duration::from_secs(20), || {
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
        if found.is_none() {
            eprintln!("no menu for {token}:\n{}", self.screen());
        }
        found
    }

    fn no_menu(&self) -> bool {
        self.events.lock().unwrap().iter().all(|event| !matches!(event, ShellEvent::Menu { .. }))
    }

    fn answer(&self, outcome: &MenuOutcome) {
        if let Some(answer) = outcome.answer() {
            self.write(&format!("{}{answer};", self.request(EditorRequest::MenuAnswer)));
        }
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.pty.shutdown();
        for folder in &self.folders {
            wait_until(Duration::from_secs(5), || std::fs::remove_dir_all(folder).is_ok() || !folder.exists());
        }
    }
}

macro_rules! shell {
    ($setup:expr) => {
        match Harness::start($setup) {
            Some(harness) => harness,
            None => return,
        }
    };
    () => {
        shell!(Setup::default())
    };
}

fn texts(candidates: &[Candidate]) -> Vec<String> {
    candidates.iter().map(|candidate| candidate.text.clone()).collect()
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

mod commands {
    use super::*;

    #[test]
    fn commands_are_marked_with_their_text_and_status() {
        let shell = shell!();
        shell.run("echo ready");
        assert!(shell.finished(1), "{}", shell.screen());
        shell.run("cmd /c exit 3");
        assert!(shell.finished(2), "{}", shell.screen());
        assert_eq!(shell.command_texts(), ["echo ready", "cmd /c exit 3"]);
        let events = shell.events.lock().unwrap();
        assert!(
            events.iter().any(|event| matches!(event, ShellEvent::CommandFinished { block: 1, status: 0, seconds: Some(_) })),
            "{events:?}"
        );
        assert!(
            events.iter().any(|event| matches!(event, ShellEvent::CommandFinished { block: 2, status: 3, seconds: Some(_) })),
            "{events:?}"
        );
    }

    #[test]
    fn the_line_editor_and_its_history_file_are_announced() {
        let shell = shell!();
        let history = shell.home.join("history.txt");
        let events = shell.events.lock().unwrap();
        let announced = events.iter().find_map(|event| match event {
            ShellEvent::Editor { editor, history_file, .. } => Some((*editor, history_file.clone())),
            _ => None,
        });
        assert_eq!(announced, Some((LineEditor::PowerShell, Some(history))), "{events:?}");
    }
}

mod mouse_editing {
    use super::*;

    #[test]
    fn dragging_over_input_selects_it_and_typing_replaces_it() {
        let shell = shell!();
        let row = shell.enter("echo hello world");
        shell.drag((7, row), (12, row));
        assert_eq!(shell.selection("hello").map(|state| state.cursor), Some(10));
        assert!(shell.highlights(row, "hello"));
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
        assert!(shell.highlights(row, "hello"));
    }

    #[test]
    fn drag_starting_on_the_prompt_stops_at_the_input() {
        let shell = shell!();
        let row = shell.enter("echo hello");
        shell.drag((0, row), (6, row));
        assert!(shell.selection("echo").is_some());
    }

    #[test]
    fn double_and_triple_clicks_select_a_word_and_the_line() {
        let shell = shell!();
        let row = shell.enter("git commit --amend");
        shell.double_click((8, row));
        assert!(shell.selection("commit").is_some());
        assert!(shell.highlights(row, "commit"));
        shell.write("log");
        assert!(shell.buffer("git log --amend"));
        shell.triple_click((3, row));
        assert!(shell.selection("git log --amend").is_some());
        assert!(shell.highlights(row, "git log --amend"));
    }

    #[test]
    fn a_click_then_a_double_click_highlights_the_whole_word() {
        let shell = shell!();
        let row = shell.enter("echo hola x");
        shell.click((7, row));
        shell.double_click((7, row));
        assert!(shell.selection("hola").is_some());
        assert!(shell.highlights(row, "hola"));
    }

    #[test]
    fn clicking_after_a_selection_clears_its_highlight() {
        let shell = shell!();
        let row = shell.enter("echo hola x");
        shell.double_click((7, row));
        assert!(shell.highlights(row, "hola"));
        shell.click((12, row));
        assert!(shell.wait_state(|state| state.cursor == 10 && !state.region).is_some());
        assert!(shell.highlights(row, ""));
    }

    #[test]
    fn moving_the_caret_with_a_key_clears_the_highlight() {
        let shell = shell!();
        let row = shell.enter("echo hola x");
        shell.double_click((7, row));
        assert!(shell.highlights(row, "hola"));
        shell.write("[F");
        assert!(shell.wait_state(|state| state.cursor == 11 && !state.region).is_some());
        assert!(shell.highlights(row, ""));
    }

    #[test]
    fn click_places_the_caret_and_shift_click_extends_from_it() {
        let shell = shell!();
        let row = shell.enter("echo hello world");
        shell.click((7, row));
        assert!(shell.wait_state(|state| state.cursor == 5 && !state.region).is_some());
        shell.shift_click((12, row));
        assert!(shell.selection("hello").is_some());
        shell.shift_click((18, row));
        assert!(shell.selection("hello world").is_some());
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
    fn clicking_the_second_half_of_an_emoji_keeps_it_whole() {
        let shell = shell!();
        let row = shell.enter("echo 😀 x");
        shell.click((8, row));
        assert!(shell.wait_state(|state| state.cursor == 5 && !state.region).is_some());
        shell.write("y");
        assert!(shell.buffer("echo y😀 x"));
    }

    #[test]
    fn moving_the_caret_cancels_the_replacement() {
        let shell = shell!();
        let row = shell.enter("echo hello world");
        shell.drag((7, row), (12, row));
        assert!(shell.selection("hello").is_some());
        shell.write("\x1b[F!");
        assert!(shell.buffer("echo hello world!"));
    }

    #[test]
    fn selecting_output_leaves_the_input_alone() {
        let shell = shell!();
        shell.run("echo first-output-line");
        assert!(shell.finished(1));
        let row = shell.enter("echo next");
        shell.drag((0, row - 1), (10, row - 1));
        assert!(shell.events.lock().unwrap().iter().all(|event| *event != ShellEvent::Region(true)));
        assert_eq!(shell.state().map(|state| (state.region, state.buffer)), Some((false, "echo next".to_string())));
    }
}

mod completion_menu {
    use super::*;

    struct Project {
        shell: Harness,
    }

    fn project() -> Option<Project> {
        let directory = temporary("brisa-menu");
        std::fs::create_dir_all(directory.join("alpine")).unwrap();
        for file in ["alpha.txt", "beta.md", "space name.txt", "alpine/inner-one", "alpine/inner-two"] {
            std::fs::write(directory.join(file), "x").unwrap();
        }
        let shell = Harness::start(Setup { directory: Some(&directory), ..Setup::default() })?;
        Some(Project { shell: shell.owning(directory) })
    }

    macro_rules! project {
        () => {
            match project() {
                Some(project) => project,
                None => return,
            }
        };
    }

    #[test]
    fn ambiguous_files_open_the_menu() {
        let project = project!();
        let shell = &project.shell;
        shell.write("cat al");
        assert!(shell.buffer("cat al"));
        shell.tab("files");
        let candidates = shell.menu("files").expect("menu");
        assert_eq!(texts(&candidates), ["alpha.txt", r"alpine\"]);
        shell.answer(&choose(&mut Menu::new(candidates), vec![MenuKey::Down, MenuKey::Enter]));
        assert!(shell.buffer(r"cat .\alpine"));
    }

    #[test]
    fn typing_filters_and_insertion_is_quoted() {
        let project = project!();
        let shell = &project.shell;
        shell.write("cat ");
        assert!(shell.buffer("cat "));
        shell.tab("filter");
        let candidates = shell.menu("filter").expect("menu");
        assert_eq!(texts(&candidates), ["alpha.txt", r"alpine\", "beta.md", "space name.txt"]);
        let mut menu = Menu::new(candidates);
        choose(&mut menu, typed("spc"));
        assert_eq!(menu.filtered().iter().map(|candidate| candidate.text.as_str()).collect::<Vec<_>>(), ["space name.txt"]);
        shell.answer(&menu.handle(MenuKey::Enter));
        assert!(shell.buffer("cat '.\\space name.txt'"));
    }

    #[test]
    fn tab_on_a_directory_opens_its_contents() {
        let project = project!();
        let shell = &project.shell;
        shell.write("cat alp");
        assert!(shell.buffer("cat alp"));
        shell.tab("drill");
        let candidates = shell.menu("drill").expect("menu");
        assert_eq!(texts(&candidates), ["alpha.txt", r"alpine\"]);
        let outcome = choose(&mut Menu::new(candidates), vec![MenuKey::Down, MenuKey::Tab]);
        assert!(matches!(outcome, MenuOutcome::Accept { drill: true, .. }));
        shell.answer(&outcome);
        let inner = shell.menu("drill").expect("menu inside the folder");
        assert_eq!(texts(&inner), ["inner-one", "inner-two"]);
        shell.answer(&choose(&mut Menu::new(inner), vec![MenuKey::Down, MenuKey::Enter]));
        assert!(shell.buffer("cat .\\alpine\\inner-two"));
    }

    #[test]
    fn parameters_are_offered_with_their_type() {
        let project = project!();
        let shell = &project.shell;
        shell.write("Select-Object -Ex");
        assert!(shell.buffer("Select-Object -Ex"));
        shell.tab("params");
        let candidates = shell.menu("params").expect("menu");
        assert_eq!(texts(&candidates), ["-ExcludeProperty", "-ExpandProperty"]);
        assert!(candidates.iter().all(|candidate| candidate.kind == menu::Kind::Option && !candidate.detail.is_empty()), "{candidates:?}");
        shell.answer(&choose(&mut Menu::new(candidates), vec![MenuKey::Down, MenuKey::Enter]));
        assert!(shell.buffer("Select-Object -ExpandProperty"));
    }

    #[test]
    fn a_single_match_completes_without_the_menu() {
        let project = project!();
        let shell = &project.shell;
        shell.write("cat be");
        assert!(shell.buffer("cat be"));
        shell.tab("single");
        assert!(shell.buffer("cat .\\beta.md"));
        assert!(shell.no_menu());
    }

    #[test]
    fn requests_typed_ahead_while_a_command_runs_are_still_handled() {
        let project = project!();
        let shell = &project.shell;
        shell.run("Start-Sleep -Milliseconds 1500");
        shell.write("cat al");
        shell.tab("ahead");
        let candidates = shell.menu("ahead").expect("menu");
        assert_eq!(texts(&candidates), ["alpha.txt", r"alpine\"]);
        shell.answer(&Menu::new(candidates).handle(MenuKey::Enter));
        assert!(shell.buffer(r"cat .\alpha.txt"));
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
}

mod history {
    use super::*;

    #[test]
    fn history_search_opens_a_menu_of_matching_commands() {
        let shell = shell!();
        for command in ["echo alpha one", "echo beta", "echo alpha two", "echo alpha one"] {
            shell.run(command);
        }
        assert!(shell.finished(4));
        shell.write("ALPHA");
        assert!(shell.buffer("ALPHA"));
        shell.history("history");
        let candidates = shell.menu("history").expect("menu");
        assert_eq!(texts(&candidates), ["echo alpha one", "echo alpha two"]);
        shell.answer(&choose(&mut Menu::new(candidates), vec![MenuKey::Down, MenuKey::Enter]));
        assert!(shell.wait_state(|state| state.buffer == "echo alpha two" && state.cursor == 14).is_some());
        shell.history("escape");
        let candidates = shell.menu("escape").expect("menu");
        shell.answer(&Menu::new(candidates).handle(MenuKey::Escape));
        shell.write("!");
        assert!(shell.buffer("echo alpha two!"));
    }

    #[test]
    fn suggestions_come_from_the_announced_history_file() {
        let shell = shell!();
        shell.run("echo alpha one");
        assert!(shell.finished(1));
        let history_file = shell
            .events
            .lock()
            .unwrap()
            .iter()
            .find_map(|event| match event {
                ShellEvent::Editor { history_file, .. } => history_file.clone(),
                _ => None,
            })
            .expect("history file");
        let mut history = Vec::new();
        assert!(wait_until(Duration::from_secs(5), || {
            history = crate::sources::history_from(&history_file);
            history.iter().any(|line| line == "echo alpha one")
        }));
        let typed = "echo al";
        shell.write(&format!("{CLEAR_LINE}{typed}"));
        assert!(shell.buffer(typed));
        let rest = blocks::suggestion_for(typed, history.iter().map(String::as_str)).expect("suggestion");
        assert_eq!(rest, "pha one");
        shell.write(&rest);
        assert!(shell.buffer("echo alpha one"));
    }
}

mod prompt {
    use super::*;

    #[test]
    fn the_brisa_prompt_reports_the_folder_and_clicks_find_the_input() {
        let shell = shell!(Setup { brisa_prompt: true, ..Setup::default() });
        assert!(shell.events.lock().unwrap().contains(&ShellEvent::Directory(shell.home.clone())), "{:?}", shell.events.lock().unwrap());
        let row = shell.enter("echo hello x");
        assert!(wait_until(Duration::from_secs(5), || shell.screen().contains("╰ ❯ echo hello x")), "{}", shell.screen());
        assert!(shell.screen().contains("╭ ~"), "{}", shell.screen());
        shell.click((9, row));
        assert!(shell.wait_state(|state| state.cursor == 5).is_some());
        shell.click((2, row));
        assert!(shell.wait_state(|state| state.cursor == 0).is_some());
    }

    #[test]
    fn the_brisa_prompt_shows_the_git_branch_and_a_failed_status() {
        let Some(git) = std::env::var_os("PATH")
            .and_then(|path| std::env::split_paths(&path).map(|directory| directory.join("git.exe")).find(|git| git.is_file()))
        else {
            return;
        };
        let repository = temporary("brisa-git");
        let initialized = std::process::Command::new(git)
            .args(["init", "-q", "-b", "trunk"])
            .arg(&repository)
            .status()
            .is_ok_and(|status| status.success());
        if !initialized {
            return;
        }
        std::fs::write(repository.join("untracked.txt"), "pending").unwrap();
        let shell = shell!(Setup { brisa_prompt: true, directory: Some(&repository), ..Setup::default() }).owning(repository.clone());
        assert!(wait_until(Duration::from_secs(5), || shell.screen().contains("trunk ?")), "{}", shell.screen());
        shell.run("cmd /c exit 4");
        assert!(shell.finished(1));
        assert!(shell.events.lock().unwrap().iter().any(|event| matches!(event, ShellEvent::CommandFinished { status: 4, .. })));
    }
}

mod jumping {
    use super::*;

    #[test]
    fn z_prefers_frequent_and_recent_folders() {
        let workspace = temporary("jump");
        let shell = shell!().owning(workspace.clone());
        for folder in ["work/brisa", "old/brisa-notes", "work/other"] {
            std::fs::create_dir_all(workspace.join(folder)).unwrap();
        }
        let folder = |name: &str| plain_path(workspace.join(name).canonicalize().unwrap());
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let entries = format!(
            "9|{}|{}\n2|{now}|{}\n50|{now}|{}\nbroken line\n",
            now - 30 * 86400,
            folder("old/brisa-notes").display(),
            folder("work/brisa").display(),
            folder("work/other").display(),
        );
        std::fs::write(shell.home.join("dirs"), entries).unwrap();
        for (command, expected) in [("z BRISA", "work/brisa"), ("z notes", "old/brisa-notes"), ("z work bri", "work/brisa")] {
            let count = shell.events.lock().unwrap().len();
            shell.run(command);
            let target = ShellEvent::Directory(folder(expected));
            assert!(
                wait_until(Duration::from_secs(10), || shell.events.lock().unwrap()[count..].contains(&target)),
                "{command}: {:?}",
                &shell.events.lock().unwrap()[count..]
            );
        }
        shell.run("z nowhere-at-all");
        assert!(wait_until(Duration::from_secs(10), || shell.screen().contains("z: no matches for: nowhere-at-all")), "{}", shell.screen());
        let recorded = std::fs::read_to_string(shell.home.join("dirs")).unwrap();
        assert!(recorded.lines().last().is_some_and(|line| line.ends_with(&*folder("work/brisa").to_string_lossy())), "{recorded}");
        assert!(
            recorded.lines().any(|line| line.starts_with("4|") && line.ends_with(&*folder("work/brisa").to_string_lossy())),
            "{recorded}"
        );
    }
}

mod messages {
    use super::*;

    fn run(language: &str) -> Option<String> {
        let program = powershell()?;
        let output = std::process::Command::new(program)
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!(
                "{POWERSHELL_INTEGRATION}; imgcat; imgcat C:\\no\\such\\image.png; z nowhere-at-all; brisa --help; brisa run make test"
            ))
            .env("BRISA_LANGUAGE", language)
            .env("BRISA_POWERSHELL", SCRIPT.replace('/', "\\"))
            .env("BRISA_DIRS_FILE", "C:\\no\\such\\dirs")
            .env_remove("BRISA_APP")
            .env_remove("BRISA_REQUESTS_DIR")
            .output()
            .ok()?;
        Some(format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)))
    }

    #[test]
    fn messages_follow_the_app_language() {
        let Some(english) = run("en") else { return unavailable("PowerShell did not run the message script") };
        for expected in [
            "usage: imgcat file.png",
            "imgcat: cannot read C:\\no\\such\\image.png",
            "z: no matches for: nowhere-at-all",
            "brisa new-window [folder]",
            "brisa: this command only works inside Brisa",
        ] {
            assert!(english.contains(expected), "{expected:?} missing in:\n{english}");
        }
        let spanish = run("es").unwrap();
        for expected in [
            "uso: imgcat archivo.png",
            "imgcat: no se puede leer C:\\no\\such\\image.png",
            "z: sin coincidencias para: nowhere-at-all",
            "brisa new-window [carpeta]",
            "brisa: este comando solo funciona dentro de Brisa",
        ] {
            assert!(spanish.contains(expected), "{expected:?} missing in:\n{spanish}");
        }
    }

    #[test]
    fn the_brisa_command_keeps_the_words_of_the_command_line() {
        let Some(program) = powershell() else { return unavailable("PowerShell is not installed") };
        let output = std::process::Command::new(program)
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!(
                "{POWERSHELL_INTEGRATION}; __brisaQuoted git, commit, -m, 'my message'; __brisaQuoted ssh, me@host, -p, 2222, \"it's; w\"; __brisaQuoted 'C:\\My Tools\\x.exe', a; __brisaQuoted ssh, 'a$(calc)'"
            ))
            .env("BRISA_POWERSHELL", SCRIPT.replace('/', "\\"))
            .env("BRISA_DIRS_FILE", "C:\\no\\such\\dirs")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        for expected in ["git commit -m 'my message'", "ssh 'me@host' -p 2222 'it''s; w'", "& 'C:\\My Tools\\x.exe' a", "ssh 'a$(calc)'"] {
            assert!(
                text.lines().any(|line| line.trim_end() == expected),
                "{expected:?} missing in:\n{text}{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    fn the_brisa_command_runs_inside_the_shell() {
        let shell = shell!();
        shell.run("brisa --help");
        assert!(shell.finished(1));
        assert!(wait_until(Duration::from_secs(5), || shell.screen().contains("brisa new-window [folder]")), "{}", shell.screen());
    }
}
