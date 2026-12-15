use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::emulator::{Point, Screen};
use crate::layout::{Axis, Node, PaneId};
use crate::saved_screen::{FORMAT_VERSION, Replay, SavedScreen};

pub const SAVED_LINES: usize = 3000;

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
    std::env::var_os("BRISA_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| dirs::data_dir().map(|directory| directory.join("Brisa")))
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

pub fn store(session: &Session) -> std::io::Result<()> {
    let path = session_path().ok_or_else(|| std::io::Error::other("no data folder"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string(session).map_err(std::io::Error::other)?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(temporary, path)
}

pub fn valid_scrollback_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|character| character.is_ascii_hexdigit() || character == '-')
}

pub fn clear_scrollback() {
    if let Some(directory) = scrollback_directory() {
        let _ = std::fs::remove_dir_all(directory);
    }
}

pub fn write_scrollback(id: &str, screen: &SavedScreen) {
    let Some(directory) = scrollback_directory() else { return };
    if !valid_scrollback_id(id) || std::fs::create_dir_all(&directory).is_err() {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700));
    }
    if let Ok(json) = serde_json::to_vec(screen) {
        let _ = std::fs::write(directory.join(format!("{id}.json")), json);
    }
}

pub enum SavedText {
    Plain(String),
    Screen(SavedScreen),
}

impl SavedText {
    pub fn replay(&self, spanish: bool) -> Replay {
        match self {
            SavedText::Plain(text) => Replay { text: restored_text(text, spanish), ..Replay::default() },
            SavedText::Screen(screen) => screen.replay(restored_note(spanish)),
        }
    }
}

pub fn read_scrollback(id: &str) -> Option<SavedText> {
    if !valid_scrollback_id(id) {
        return None;
    }
    let directory = scrollback_directory()?;
    if let Ok(json) = std::fs::read(directory.join(format!("{id}.json"))) {
        return parse_saved_screen(&json).map(SavedText::Screen);
    }
    let text = std::fs::read_to_string(directory.join(format!("{id}.txt"))).ok()?;
    (!text.is_empty()).then_some(SavedText::Plain(text))
}

fn parse_saved_screen(json: &[u8]) -> Option<SavedScreen> {
    serde_json::from_slice::<SavedScreen>(json).ok().filter(|screen| screen.version == FORMAT_VERSION && !screen.lines.is_empty())
}

fn restored_note(spanish: bool) -> &'static str {
    if spanish { "sesión restaurada" } else { "session restored" }
}

pub fn restored_text(saved: &str, spanish: bool) -> String {
    let safe: String = saved
        .chars()
        .filter(|character| *character == '\n' || (!character.is_control() && !('\u{80}'..='\u{9f}').contains(character)))
        .collect();
    let note = restored_note(spanish);
    format!("{}\r\n\x1b[2m── {note} ──\x1b[0m\r\n", safe.replace('\n', "\r\n"))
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
    Pane { directory: Option<PathBuf>, text: Option<SavedText>, font_size: Option<f32> },
    Split { axis: Axis, ratio: f32, first: Box<Restored>, second: Box<Restored> },
}

pub fn restore_node(node: &LayoutNode) -> Option<Restored> {
    match node {
        LayoutNode::Pane { directory, scrollback, font_size } => Some(Restored::Pane {
            directory: directory.as_ref().map(PathBuf::from).filter(|directory| directory.is_dir()),
            text: scrollback.as_deref().and_then(read_scrollback),
            font_size: font_size.map(|size| size as f32).filter(|size| (6.0..=72.0).contains(size)),
        }),
        LayoutNode::Split { side_by_side, children, ratios } => {
            let axis = if *side_by_side { Axis::Horizontal } else { Axis::Vertical };
            let weights: Vec<f64> = match ratios {
                Some(ratios) if ratios.len() == children.len() && ratios.iter().all(|ratio| *ratio > 0.0) => ratios.clone(),
                _ => vec![1.0; children.len()],
            };
            fold(axis, children, &weights)
        }
    }
}

fn fold(axis: Axis, children: &[LayoutNode], weights: &[f64]) -> Option<Restored> {
    match children {
        [] => None,
        [only] => restore_node(only),
        [first, rest @ ..] => {
            let total: f64 = weights.iter().sum();
            let ratio = (weights[0] / total) as f32;
            let first = restore_node(first);
            let second = fold(axis, rest, &weights[1..]);
            match (first, second) {
                (Some(first), Some(second)) => Some(Restored::Split { axis, ratio, first: Box::new(first), second: Box::new(second) }),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            }
        }
    }
}

pub fn first_font_size(node: &LayoutNode) -> Option<f64> {
    match node {
        LayoutNode::Pane { font_size, .. } => *font_size,
        LayoutNode::Split { children, .. } => children.iter().find_map(first_font_size),
    }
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

    const SWIFT_SESSION: &str = r#"{"windows":[{"frame":"{{296, 293}, {920, 580}}","tabNames":[null],"selectedTab":1,"tabColors":[null],"tabProfiles":[null],"tabs":[{"pane":{"directory":"/tmp"}},{"split":{"sideBySide":true,"children":[{"pane":{"directory":"/","fontSize":15}},{"pane":{}},{"pane":{"scrollback":"zz/../x"}}],"ratios":[2,1,1]}}]}]}"#;

    #[test]
    fn reads_the_swift_session_format() {
        let session: Session = serde_json::from_str(SWIFT_SESSION).unwrap();
        let window = &session.windows[0];
        assert_eq!(window.selected_tab, 1);
        assert_eq!(parse_frame(&window.frame), Some(Frame { x: 296.0, y: 293.0, width: 920.0, height: 580.0 }));
        assert_eq!(first_font_size(&window.tabs[1]), Some(15.0));
        let Some(Restored::Split { axis, ratio, second, .. }) = restore_node(&window.tabs[1]) else { panic!() };
        assert_eq!(axis, Axis::Horizontal);
        assert!((ratio - 0.5).abs() < 1e-6);
        let Restored::Split { ratio, .. } = *second else { panic!() };
        assert!((ratio - 0.5).abs() < 1e-6);
    }

    #[test]
    fn writes_what_the_swift_app_wrote() {
        let mut root = Node::Leaf(1);
        root.split(1, 2, Axis::Vertical);
        let node = save_node(&root, &mut |id| LayoutNode::Pane {
            directory: Some(format!("/p{id}")),
            font_size: None,
            scrollback: None,
        });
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
        assert!(matches!(restore_node(&pane(15.0)), Some(Restored::Pane { font_size: Some(15.0), .. })));
        assert!(matches!(restore_node(&pane(200.0)), Some(Restored::Pane { font_size: None, .. })));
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
        assert!(parse_saved_screen(br#"{"version":1,"lines":[]}"#).is_none());
        assert!(parse_saved_screen(b"plain text").is_none());
    }

    #[test]
    fn text_saved_by_older_versions_still_restores() {
        let replay = SavedText::Plain("ls\nfile".into()).replay(false);
        assert_eq!(replay.text, restored_text("ls\nfile", false));
        assert!(replay.blocks.is_empty());
        assert_eq!(replay.last_block, 0);
    }

    #[test]
    fn restored_text_drops_escape_sequences_and_marks_the_end() {
        let text = restored_text("ls\n\x1b[31mred\x07", true);
        assert!(text.starts_with("ls\r\n[31mred\r\n"));
        assert!(text.contains("sesión restaurada"));
    }
}
