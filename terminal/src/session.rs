use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::blocks::Block;
use crate::emulator::{Emulator, Point, Screen};
use crate::i18n::Language;
use crate::layout::{Axis, Node, PaneId};
use crate::saved_screen::{FORMAT_VERSION, Replay, SavedScreen, restored_note};

pub const SAVED_LINES: usize = 3000;
pub const RESTORED_WINDOW_LIMIT: usize = 32;
pub const WINDOW_PANE_LIMIT: usize = 64;
pub const RESTORED_PANE_LIMIT: usize = 256;
const SPLIT_DEPTH_LIMIT: usize = WINDOW_PANE_LIMIT;
const OLDEST_FORMAT_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LayoutNode {
    #[serde(rename_all = "camelCase")]
    Pane {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        directory: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        font_size: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scrollback: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Split {
        side_by_side: bool,
        children: Vec<LayoutNode>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ratios: Option<Vec<f64>>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionWindow {
    pub frame: String,
    pub tabs: Vec<LayoutNode>,
    pub selected_tab: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_names: Option<Vec<Option<String>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_colors: Option<Vec<Option<String>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_profiles: Option<Vec<Option<String>>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub windows: Vec<SessionWindow>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn format_frame(frame: Frame) -> String {
    format!("{{{{{}, {}}}, {{{}, {}}}}}", frame.x.round(), frame.y.round(), frame.width.round(), frame.height.round())
}

pub fn parse_frame(text: &str) -> Option<Frame> {
    let numbers: Vec<f64> = text
        .split(|character: char| !(character.is_ascii_digit() || character == '.' || character == '-'))
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse().ok())
        .collect();
    match numbers.as_slice() {
        [x, y, width, height] if *width > 0.0 && *height > 0.0 => Some(Frame { x: *x, y: *y, width: *width, height: *height }),
        _ => None,
    }
}

pub fn data_directory() -> Option<PathBuf> {
    std::env::var_os("BRISA_DATA_DIR").map(PathBuf::from).or_else(|| dirs::data_dir().map(|directory| directory.join("Brisa")))
}

fn directory() -> Option<PathBuf> {
    data_directory()
}

fn session_path() -> Option<PathBuf> {
    directory().map(|directory| directory.join("session.json"))
}

pub fn scrollback_directory() -> Option<PathBuf> {
    directory().map(|directory| directory.join("scrollback"))
}

pub fn load() -> Option<Session> {
    let text = std::fs::read_to_string(session_path()?).ok()?;
    serde_json::from_str(&text).ok()
}

pub(crate) fn create_private_directory(directory: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(directory)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub(crate) fn write_private_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut temporary_name = path.file_name().ok_or_else(|| std::io::Error::other("no file name"))?.to_os_string();
    temporary_name.push(".tmp");
    let temporary = path.with_file_name(temporary_name);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options.open(&temporary).and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_all()
    });
    if let Err(error) = written.and_then(|_| std::fs::rename(&temporary, path)) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

fn store_in(directory: &Path, session: &Session) -> std::io::Result<()> {
    create_private_directory(directory)?;
    let text = serde_json::to_string(session).map_err(std::io::Error::other)?;
    write_private_atomically(&directory.join("session.json"), text.as_bytes())
}

pub fn valid_scrollback_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|character| character.is_ascii_hexdigit() || character == '-')
}

fn referenced_scrollback(session: &Session) -> HashSet<String> {
    fn collect(node: &LayoutNode, ids: &mut HashSet<String>) {
        match node {
            LayoutNode::Pane { scrollback, .. } => ids.extend(scrollback.iter().cloned()),
            LayoutNode::Split { children, .. } => children.iter().for_each(|child| collect(child, ids)),
        }
    }
    let mut ids = HashSet::new();
    session.windows.iter().flat_map(|window| &window.tabs).for_each(|tab| collect(tab, &mut ids));
    ids
}

pub fn remove_saved_text() {
    let Some(directory) = scrollback_directory() else { return };
    remove_unreferenced_in(&directory, &HashSet::new());
}

fn remove_unreferenced_in(directory: &Path, referenced: &HashSet<String>) {
    let Ok(entries) = std::fs::read_dir(directory) else { return };
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        let name = entry.file_name();
        let kept = name.to_str().is_some_and(|name| {
            [".json", ".txt"].iter().any(|extension| name.strip_suffix(extension).is_some_and(|id| referenced.contains(id)))
        });
        if !kept {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn write_scrollback_in(directory: &Path, id: &str, json: &[u8]) -> bool {
    valid_scrollback_id(id)
        && create_private_directory(directory).is_ok()
        && write_private_atomically(&directory.join(format!("{id}.json")), json).is_ok()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scrollback {
    pub file: String,
    pub fingerprint: Option<u64>,
}

pub struct PaneText {
    pub pane: PaneId,
    pub term: Emulator,
    pub blocks: BTreeMap<u64, Block>,
    pub new_file: String,
    pub previous: Option<Scrollback>,
}

// A session about to be written. Its panes point at the new files of `texts`, and
// writing it replaces the ones that did not change or could not be saved.
pub struct PendingSession {
    pub session: Session,
    pub texts: Vec<PaneText>,
}

pub type WrittenTexts = HashMap<PaneId, Option<Scrollback>>;

impl PendingSession {
    pub fn write(self) -> std::io::Result<WrittenTexts> {
        self.write_in(&data_directory().ok_or_else(|| std::io::Error::other("no data folder"))?)
    }

    fn write_in(mut self, directory: &Path) -> std::io::Result<WrittenTexts> {
        let scrollback = directory.join("scrollback");
        let mut written = WrittenTexts::new();
        let mut files: HashMap<String, Option<String>> = HashMap::new();
        for PaneText { pane, term, blocks, new_file, previous } in self.texts {
            let screen = crate::saved_screen::capture(&term.lock(), &blocks);
            let saved = screen.and_then(|screen| {
                let Ok(json) = serde_json::to_vec(&screen) else { return previous };
                let mut hasher = std::hash::DefaultHasher::new();
                json.hash(&mut hasher);
                let fingerprint = Some(hasher.finish());
                if previous.as_ref().is_some_and(|previous| previous.fingerprint == fingerprint)
                    || !write_scrollback_in(&scrollback, &new_file, &json)
                {
                    return previous;
                }
                Some(Scrollback { file: new_file.clone(), fingerprint })
            });
            files.insert(new_file, saved.as_ref().map(|saved| saved.file.clone()));
            written.insert(pane, saved);
        }
        self.session.windows.iter_mut().flat_map(|window| &mut window.tabs).for_each(|tab| replace_files(tab, &files));
        if let Err(error) = store_in(directory, &self.session) {
            for file in files.keys() {
                let _ = std::fs::remove_file(scrollback.join(format!("{file}.json")));
            }
            return Err(error);
        }
        remove_unreferenced_in(&scrollback, &referenced_scrollback(&self.session));
        Ok(written)
    }
}

fn replace_files(node: &mut LayoutNode, files: &HashMap<String, Option<String>>) {
    match node {
        LayoutNode::Pane { scrollback, .. } => {
            if let Some(file) = scrollback.as_ref().and_then(|file| files.get(file)) {
                *scrollback = file.clone();
            }
        }
        LayoutNode::Split { children, .. } => children.iter_mut().for_each(|child| replace_files(child, files)),
    }
}

#[derive(Debug, Default)]
pub struct SessionMemory {
    pub scrollback: HashMap<PaneId, Scrollback>,
    kept_when_last_window_closed: bool,
    has_stored_windows: bool,
    shown_frames: HashMap<u64, Frame>,
}

impl SessionMemory {
    pub fn last_window_closing(&mut self, closed_by_hand: bool) {
        self.kept_when_last_window_closed = closed_by_hand;
    }

    pub fn should_store(&mut self, window_count: usize) -> bool {
        if window_count > 0 {
            self.kept_when_last_window_closed = false;
            self.has_stored_windows = true;
            return true;
        }
        self.has_stored_windows && !self.kept_when_last_window_closed
    }

    pub fn waits_to_be_reopened(&self) -> bool {
        self.kept_when_last_window_closed
    }

    pub fn frame_to_save(&mut self, window: u64, frame: Frame) -> Frame {
        if frame.width > 0.0 && frame.height > 0.0 {
            self.shown_frames.insert(window, frame);
            return frame;
        }
        self.shown_frames.get(&window).copied().unwrap_or(frame)
    }
}

pub enum SavedText {
    Plain(String),
    Screen(SavedScreen),
}

impl SavedText {
    pub fn replay(&self, language: Language) -> Replay {
        match self {
            SavedText::Plain(text) => Replay { text: restored_text(text, language), ..Replay::default() },
            SavedText::Screen(screen) => screen.replay(language.tr("session restored")),
        }
    }
}

pub fn read_scrollback(id: &str) -> Option<SavedText> {
    read_scrollback_in(&scrollback_directory()?, id)
}

fn read_scrollback_in(directory: &Path, id: &str) -> Option<SavedText> {
    if !valid_scrollback_id(id) {
        return None;
    }
    if let Ok(json) = std::fs::read(directory.join(format!("{id}.json"))) {
        return parse_saved_screen(&json).map(SavedText::Screen);
    }
    let text = std::fs::read_to_string(directory.join(format!("{id}.txt"))).ok()?;
    (!text.is_empty()).then_some(SavedText::Plain(text))
}

#[derive(Deserialize)]
struct FormatVersion {
    version: u32,
}

fn parse_saved_screen(json: &[u8]) -> Option<SavedScreen> {
    let FormatVersion { version } = serde_json::from_slice(json).ok()?;
    if !(OLDEST_FORMAT_VERSION..=FORMAT_VERSION).contains(&version) {
        return None;
    }
    serde_json::from_slice::<SavedScreen>(json).ok().filter(|screen| !screen.lines.is_empty())
}

pub fn restored_text(saved: &str, language: Language) -> String {
    let safe: String = saved
        .chars()
        .filter(|character| *character == '\n' || (!character.is_control() && !('\u{80}'..='\u{9f}').contains(character)))
        .collect();
    format!("{}\r\n{}", safe.replace('\n', "\r\n"), restored_note(language.tr("session restored")))
}

pub fn screen_text(term: &Screen) -> Option<String> {
    if term.mode().alt_screen {
        return None;
    }
    let bottom = term.bottommost_line();
    let top = (bottom - SAVED_LINES as i32 + 1).max(term.topmost_line());
    let text = term.text(Point::new(top, 0), Point::new(bottom, term.last_column()));
    let mut lines: Vec<&str> = text.split('\n').collect();
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    let text = lines.join("\n");
    (!text.trim().is_empty()).then_some(text)
}

pub enum Restored {
    Pane { directory: Option<PathBuf>, text: Option<SavedText>, scrollback: Option<String>, font_size: Option<f32> },
    Split { axis: Axis, ratio: f32, first: Box<Restored>, second: Box<Restored> },
}

pub struct RestoreLimits {
    pub panes: usize,
    pub read_text: bool,
}

pub fn restore_node(node: &LayoutNode, limits: &mut RestoreLimits) -> Option<Restored> {
    restore_at_depth(node, 0, limits)
}

fn restore_at_depth(node: &LayoutNode, depth: usize, limits: &mut RestoreLimits) -> Option<Restored> {
    match node {
        LayoutNode::Pane { directory, scrollback, font_size } => {
            limits.panes = limits.panes.checked_sub(1)?;
            let scrollback = scrollback.as_ref().filter(|_| limits.read_text);
            let text = scrollback.map(String::as_str).and_then(read_scrollback);
            Some(Restored::Pane {
                directory: directory.as_ref().map(PathBuf::from).filter(|directory| directory.is_dir()),
                scrollback: scrollback.filter(|_| text.is_some()).cloned(),
                text,
                font_size: font_size.map(|size| size as f32).filter(|size| (6.0..=72.0).contains(size)),
            })
        }
        LayoutNode::Split { side_by_side, children, ratios } => {
            if depth >= SPLIT_DEPTH_LIMIT {
                return None;
            }
            let axis = if *side_by_side { Axis::Horizontal } else { Axis::Vertical };
            let usable_ratios = ratios
                .as_ref()
                .filter(|ratios| ratios.len() == children.len() && ratios.iter().all(|ratio| ratio.is_finite() && *ratio > 0.0));
            let mut restored: Vec<(Restored, f64)> = Vec::new();
            for (index, child) in children.iter().enumerate() {
                if limits.panes == 0 {
                    break;
                }
                let weight = usable_ratios.map_or(1.0, |ratios| ratios[index]);
                if let Some(child) = restore_at_depth(child, depth + 1, limits) {
                    restored.push((child, weight));
                }
            }
            join_children(axis, restored)
        }
    }
}

fn join_children(axis: Axis, children: Vec<(Restored, f64)>) -> Option<Restored> {
    let mut from_last = children.into_iter().rev();
    let (mut joined, mut joined_weight) = from_last.next()?;
    for (child, weight) in from_last {
        let total = weight + joined_weight;
        joined = Restored::Split { axis, ratio: (weight / total) as f32, first: Box::new(child), second: Box::new(joined) };
        joined_weight = total;
    }
    Some(joined)
}

pub fn first_font_size(node: &LayoutNode) -> Option<f64> {
    fn search(node: &LayoutNode, depth: usize) -> Option<f64> {
        match node {
            LayoutNode::Pane { font_size, .. } => *font_size,
            LayoutNode::Split { children, .. } if depth < SPLIT_DEPTH_LIMIT => children.iter().find_map(|child| search(child, depth + 1)),
            LayoutNode::Split { .. } => None,
        }
    }
    search(node, 0)
}

pub fn save_node(node: &Node, pane: &mut dyn FnMut(PaneId) -> LayoutNode) -> LayoutNode {
    match node {
        Node::Leaf(id) => pane(*id),
        Node::Split { axis, ratio, first, second } => LayoutNode::Split {
            side_by_side: *axis == Axis::Horizontal,
            children: vec![save_node(first, pane), save_node(second, pane)],
            ratios: Some(vec![*ratio as f64, 1.0 - *ratio as f64]),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_text() -> RestoreLimits {
        RestoreLimits { panes: WINDOW_PANE_LIMIT, read_text: false }
    }

    fn empty_pane() -> LayoutNode {
        LayoutNode::Pane { directory: None, font_size: None, scrollback: None }
    }

    fn count_panes(restored: &Restored) -> usize {
        match restored {
            Restored::Pane { .. } => 1,
            Restored::Split { first, second, .. } => count_panes(first) + count_panes(second),
        }
    }

    fn test_directory(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!("brisa-session-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        directory
    }

    fn one_line_screen(text: &str) -> SavedScreen {
        SavedScreen {
            version: FORMAT_VERSION,
            lines: vec![crate::saved_screen::SavedLine { runs: vec![(0, text.into())], wraps: false }],
            ..SavedScreen::default()
        }
    }

    #[test]
    fn scrollback_files_round_trip_privately_and_unreferenced_ones_are_removed() {
        let directory = test_directory("files").join("scrollback");
        let json = |text: &str| serde_json::to_vec(&one_line_screen(text)).unwrap();
        assert!(write_scrollback_in(&directory, "aa11", &json("kept")));
        assert!(write_scrollback_in(&directory, "bb22", &json("dropped")));
        assert!(!write_scrollback_in(&directory, "../escape", &json("no")));
        std::fs::write(directory.join("cc33.txt"), "legacy text").unwrap();
        std::fs::write(directory.join("aa11.json.tmp"), "half written").unwrap();
        let Some(SavedText::Screen(screen)) = read_scrollback_in(&directory, "aa11") else { panic!() };
        assert_eq!(screen, one_line_screen("kept"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&directory), 0o700);
            assert_eq!(mode(&directory.join("aa11.json")), 0o600);
        }
        let referenced: HashSet<String> = ["aa11".to_string(), "cc33".to_string()].into();
        remove_unreferenced_in(&directory, &referenced);
        let mut left: Vec<String> =
            std::fs::read_dir(&directory).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["aa11.json", "cc33.txt"]);
        assert!(matches!(read_scrollback_in(&directory, "cc33"), Some(SavedText::Plain(text)) if text == "legacy text"));
        let _ = std::fs::remove_dir_all(directory.parent().unwrap());
    }

    #[test]
    fn saving_again_writes_only_the_text_that_changed() {
        let directory = test_directory("again");
        let (first, second) = (Emulator::headless(20, 4), Emulator::headless(20, 4));
        first.feed(b"first pane");
        second.feed(b"second pane");
        let save = |names: [&str; 2], known: &WrittenTexts| {
            let pane = |file: &str| LayoutNode::Pane { directory: None, font_size: None, scrollback: Some(file.into()) };
            let tab = LayoutNode::Split { side_by_side: true, children: names.map(pane).into(), ratios: None };
            let window = SessionWindow {
                frame: String::new(),
                tabs: vec![tab],
                selected_tab: 0,
                tab_names: None,
                tab_colors: None,
                tab_profiles: None,
            };
            let texts = [(1, &first), (2, &second)].into_iter().zip(names).map(|((pane, term), name)| PaneText {
                pane,
                term: term.clone(),
                blocks: BTreeMap::new(),
                new_file: name.to_string(),
                previous: known.get(&pane).cloned().flatten(),
            });
            PendingSession { session: Session { windows: vec![window] }, texts: texts.collect() }.write_in(&directory).unwrap()
        };
        let stored = || -> Vec<String> {
            let session: Session = serde_json::from_str(&std::fs::read_to_string(directory.join("session.json")).unwrap()).unwrap();
            let mut files: Vec<String> = referenced_scrollback(&session).into_iter().collect();
            files.sort();
            let mut on_disk: Vec<String> = std::fs::read_dir(directory.join("scrollback"))
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap().replace(".json", ""))
                .collect();
            on_disk.sort();
            assert_eq!(files, on_disk);
            files
        };
        let written = save(["a1", "b1"], &WrittenTexts::new());
        assert_eq!(stored(), ["a1", "b1"]);
        first.feed(b" with more text");
        let written = save(["a2", "b2"], &written);
        assert_eq!(stored(), ["a2", "b1"]);
        second.feed(b"\x1bc");
        let written = save(["a3", "b3"], &written);
        assert_eq!(stored(), ["a2"]);
        assert_eq!(written[&2], None);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn referenced_scrollback_lists_every_pane_file() {
        let pane = |id: &str| LayoutNode::Pane { directory: None, font_size: None, scrollback: Some(id.into()) };
        let tab = LayoutNode::Split { side_by_side: true, children: vec![pane("a1"), empty_pane(), pane("b2")], ratios: None };
        let window = SessionWindow {
            frame: String::new(),
            tabs: vec![tab, pane("c3")],
            selected_tab: 0,
            tab_names: None,
            tab_colors: None,
            tab_profiles: None,
        };
        let ids = referenced_scrollback(&Session { windows: vec![window] });
        assert_eq!(ids, ["a1", "b2", "c3"].map(String::from).into());
    }

    #[test]
    fn closing_the_last_window_by_hand_keeps_the_session() {
        let mut memory = SessionMemory::default();
        assert!(memory.should_store(1));
        memory.last_window_closing(true);
        assert!(!memory.should_store(0));
        assert!(!memory.should_store(0));
        assert!(memory.should_store(1));
        assert!(memory.should_store(0));
    }

    #[test]
    fn a_window_whose_shells_all_exited_is_not_restored() {
        let mut memory = SessionMemory::default();
        assert!(memory.should_store(1));
        memory.last_window_closing(true);
        memory.last_window_closing(false);
        assert!(memory.should_store(0));
    }

    #[test]
    fn a_launch_that_never_showed_a_tab_leaves_the_saved_session_alone() {
        let mut memory = SessionMemory::default();
        assert!(!memory.should_store(0));
        memory.last_window_closing(false);
        assert!(!memory.should_store(0));
    }

    #[test]
    fn a_session_kept_when_its_last_window_closed_waits_to_be_reopened() {
        let mut memory = SessionMemory::default();
        assert!(!memory.waits_to_be_reopened());
        assert!(memory.should_store(1));
        memory.last_window_closing(true);
        assert!(memory.waits_to_be_reopened());
        assert!(memory.should_store(1));
        assert!(!memory.waits_to_be_reopened());
    }

    #[test]
    fn a_minimized_window_is_saved_where_it_was() {
        let mut memory = SessionMemory::default();
        let shown = Frame { x: 40.0, y: 60.0, width: 920.0, height: 580.0 };
        let minimized = Frame { x: -32000.0, y: -32000.0, width: 0.0, height: 0.0 };
        assert_eq!(memory.frame_to_save(1, minimized), minimized);
        assert_eq!(memory.frame_to_save(1, shown), shown);
        assert_eq!(memory.frame_to_save(1, minimized), shown);
        assert_eq!(memory.frame_to_save(2, minimized), minimized);
    }

    #[test]
    fn hostile_layouts_restore_a_bounded_number_of_panes() {
        let wide = LayoutNode::Split { side_by_side: true, children: vec![empty_pane(); 100_000], ratios: None };
        let mut limits = no_text();
        let restored = restore_node(&wide, &mut limits).unwrap();
        assert_eq!(count_panes(&restored), WINDOW_PANE_LIMIT);
        assert_eq!(limits.panes, 0);
        assert!(restore_node(&empty_pane(), &mut limits).is_none());

        let mut deep = empty_pane();
        for _ in 0..1000 {
            deep = LayoutNode::Split { side_by_side: false, children: vec![empty_pane(), deep], ratios: Some(vec![f64::INFINITY, 1.0]) };
        }
        let restored = restore_node(&deep, &mut RestoreLimits { panes: 1000, read_text: false }).unwrap();
        assert_eq!(count_panes(&restored), SPLIT_DEPTH_LIMIT);
        assert_eq!(first_font_size(&deep), None);
    }

    const SWIFT_SESSION: &str = r#"{"windows":[{"frame":"{{296, 293}, {920, 580}}","tabNames":[null],"selectedTab":1,"tabColors":[null],"tabProfiles":[null],"tabs":[{"pane":{"directory":"/tmp"}},{"split":{"sideBySide":true,"children":[{"pane":{"directory":"/","fontSize":15}},{"pane":{}},{"pane":{"scrollback":"zz/../x"}}],"ratios":[2,1,1]}}]}]}"#;

    #[test]
    fn reads_the_swift_session_format() {
        let session: Session = serde_json::from_str(SWIFT_SESSION).unwrap();
        let window = &session.windows[0];
        assert_eq!(window.selected_tab, 1);
        assert_eq!(parse_frame(&window.frame), Some(Frame { x: 296.0, y: 293.0, width: 920.0, height: 580.0 }));
        assert_eq!(first_font_size(&window.tabs[1]), Some(15.0));
        let Some(Restored::Split { axis, ratio, second, .. }) = restore_node(&window.tabs[1], &mut no_text()) else { panic!() };
        assert_eq!(axis, Axis::Horizontal);
        assert!((ratio - 0.5).abs() < 1e-6);
        let Restored::Split { ratio, .. } = *second else { panic!() };
        assert!((ratio - 0.5).abs() < 1e-6);
    }

    #[test]
    fn writes_what_the_swift_app_wrote() {
        let mut root = Node::Leaf(1);
        root.split(1, 2, Axis::Vertical);
        let node = save_node(&root, &mut |id| LayoutNode::Pane { directory: Some(format!("/p{id}")), font_size: None, scrollback: None });
        let json = serde_json::to_string(&node).unwrap();
        assert_eq!(
            json,
            r#"{"split":{"sideBySide":false,"children":[{"pane":{"directory":"/p1"}},{"pane":{"directory":"/p2"}}],"ratios":[0.5,0.5]}}"#
        );
        assert_eq!(format_frame(Frame { x: 10.4, y: 20.0, width: 800.0, height: 600.0 }), "{{10, 20}, {800, 600}}");
    }

    #[test]
    fn panes_keep_their_own_text_size() {
        let pane = |size: f64| LayoutNode::Pane { directory: None, font_size: Some(size), scrollback: None };
        assert!(matches!(restore_node(&pane(15.0), &mut no_text()), Some(Restored::Pane { font_size: Some(15.0), .. })));
        assert!(matches!(restore_node(&pane(200.0), &mut no_text()), Some(Restored::Pane { font_size: None, .. })));
    }

    #[test]
    fn scrollback_ids_cannot_escape_the_folder() {
        assert!(valid_scrollback_id("1F2E-AB"));
        assert!(!valid_scrollback_id("../secrets"));
        assert!(!valid_scrollback_id(""));
    }

    #[test]
    fn saved_screens_from_another_version_are_ignored() {
        assert!(parse_saved_screen(br#"{"version":1,"lines":[{"runs":[[0,"hi"]]}]}"#).is_some());
        assert!(parse_saved_screen(br#"{"version":2,"lines":[{"runs":[[0,"hi"]]}]}"#).is_none());
        assert!(parse_saved_screen(br#"{"version":99,"lines":"a different shape"}"#).is_none());
        assert!(parse_saved_screen(br#"{"version":0,"lines":[{"runs":[[0,"hi"]]}]}"#).is_none());
        assert!(parse_saved_screen(br#"{"lines":[{"runs":[[0,"hi"]]}]}"#).is_none());
        assert!(parse_saved_screen(br#"{"version":1,"lines":[]}"#).is_none());
        assert!(parse_saved_screen(b"plain text").is_none());
        assert!(parse_saved_screen(br#"{"version":1,"styles":[{"block":3}],"lines":[{"runs":[[0,"hi"]]}],"blocks":[{"id":3}]}"#).is_some());
    }

    #[test]
    fn text_saved_by_older_versions_still_restores() {
        let replay = SavedText::Plain("ls\nfile".into()).replay(Language::English);
        assert_eq!(replay.text, restored_text("ls\nfile", Language::English));
        assert!(replay.blocks.is_empty());
        assert_eq!(replay.last_block, 0);
    }

    #[test]
    fn restored_text_drops_escape_sequences_and_marks_the_end() {
        let text = restored_text("ls\n\x1b[31mred\x07", Language::Spanish);
        assert!(text.starts_with("ls\r\n[31mred\r\n"));
        assert!(text.contains("sesión restaurada"));
    }
}
