use std::borrow::Cow;
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::blocks::{BLOCK_LIMIT, Block};
use crate::emulator::{Cell, Color, Point, Screen, Underline};
use crate::session::SAVED_LINES;
use crate::shell_stream::{BLOCK_URI, parse_block_uri};

pub const FORMAT_VERSION: u32 = 1;

const CLOSE_LINK: &str = "\x1b]8;;\x07";
const RESTORED_URI: &str = "brisa:restored";
const LINK_LENGTH_LIMIT: usize = 2048;
const SAVED_LINK_SCHEMES: [&str; 4] = ["http://", "https://", "file://", "mailto:"];

pub fn savable_link(uri: &str) -> bool {
    uri.len() <= LINK_LENGTH_LIMIT
        && SAVED_LINK_SCHEMES
            .iter()
            .any(|scheme| uri.len() > scheme.len() && uri.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme)))
        && !uri.chars().any(char::is_control)
}

pub fn restored_note(note: &str) -> String {
    let note: String = note.chars().filter(|character| !character.is_control()).collect();
    format!("\x1b]8;;{RESTORED_URI}\x07\x1b[2m── {note} ──\x1b[0m{CLOSE_LINK}\r\n")
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum CellLink {
    None,
    Block(u64),
    Saved(u32),
    RestoredNote,
}

fn classify_link(uri: Option<&str>, links: &mut Vec<String>, numbers: &mut HashMap<String, u32>) -> CellLink {
    let Some(uri) = uri else { return CellLink::None };
    if uri == RESTORED_URI {
        return CellLink::RestoredNote;
    }
    if let Some(block) = parse_block_uri(uri) {
        return CellLink::Block(block);
    }
    if !savable_link(uri) {
        return CellLink::None;
    }
    if let Some(number) = numbers.get(uri) {
        return CellLink::Saved(*number);
    }
    let number = links.len() as u32;
    links.push(uri.to_string());
    numbers.insert(uri.to_string(), number);
    CellLink::Saved(number)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SavedColor {
    Indexed(u8),
    Rgb([u8; 3]),
}

impl SavedColor {
    fn from_color(color: Color) -> Option<Self> {
        match color {
            Color::Indexed(index) => u8::try_from(index).ok().map(SavedColor::Indexed),
            Color::Rgb(rgb) => Some(SavedColor::Rgb([rgb.r, rgb.g, rgb.b])),
        }
    }

    fn sgr(self, code: u8) -> String {
        match self {
            SavedColor::Indexed(index) => format!("{code};5;{index}"),
            SavedColor::Rgb([r, g, b]) => format!("{code};2;{r};{g};{b}"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground: Option<SavedColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<SavedColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline_color: Option<SavedColor>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub attributes: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<u32>,
}

impl SavedStyle {
    pub const BOLD: u16 = 1;
    pub const DIM: u16 = 1 << 1;
    pub const ITALIC: u16 = 1 << 2;
    pub const UNDERLINE: u16 = 1 << 3;
    pub const DOUBLE_UNDERLINE: u16 = 1 << 4;
    pub const INVERSE: u16 = 1 << 5;
    pub const HIDDEN: u16 = 1 << 6;
    pub const STRIKEOUT: u16 = 1 << 7;
    pub const CURLY_UNDERLINE: u16 = 1 << 8;
    pub const DOTTED_UNDERLINE: u16 = 1 << 9;
    pub const DASHED_UNDERLINE: u16 = 1 << 10;

    const SGR_ATTRIBUTES: [(u16, &'static str); 11] = [
        (Self::BOLD, "1"),
        (Self::DIM, "2"),
        (Self::ITALIC, "3"),
        (Self::UNDERLINE, "4"),
        (Self::DOUBLE_UNDERLINE, "4:2"),
        (Self::CURLY_UNDERLINE, "4:3"),
        (Self::DOTTED_UNDERLINE, "4:4"),
        (Self::DASHED_UNDERLINE, "4:5"),
        (Self::INVERSE, "7"),
        (Self::HIDDEN, "8"),
        (Self::STRIKEOUT, "9"),
    ];

    fn of(cell: &Cell, link: CellLink) -> Self {
        let attributes = [
            (cell.bold(), Self::BOLD),
            (cell.dim(), Self::DIM),
            (cell.italic(), Self::ITALIC),
            (cell.underline() == Underline::Single, Self::UNDERLINE),
            (cell.underline() == Underline::Double, Self::DOUBLE_UNDERLINE),
            (cell.underline() == Underline::Curly, Self::CURLY_UNDERLINE),
            (cell.underline() == Underline::Dotted, Self::DOTTED_UNDERLINE),
            (cell.underline() == Underline::Dashed, Self::DASHED_UNDERLINE),
            (cell.inverse(), Self::INVERSE),
            (cell.hidden(), Self::HIDDEN),
            (cell.strikeout(), Self::STRIKEOUT),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .fold(0, |attributes, (_, flag)| attributes | flag);
        Self {
            foreground: SavedColor::from_color(cell.foreground()),
            background: SavedColor::from_color(cell.background()),
            underline_color: cell.underline_color().and_then(SavedColor::from_color),
            attributes,
            block: match link {
                CellLink::Block(block) => Some(block),
                _ => None,
            },
            link: match link {
                CellLink::Saved(number) => Some(number),
                _ => None,
            },
        }
    }

    fn sgr(&self) -> String {
        let mut codes = vec!["0".to_string()];
        codes.extend(Self::SGR_ATTRIBUTES.iter().filter(|(flag, _)| self.attributes & *flag != 0).map(|(_, code)| code.to_string()));
        for (code, color) in [(38, self.foreground), (48, self.background), (58, self.underline_color)] {
            if let Some(color) = color {
                codes.push(color.sgr(code));
            }
        }
        format!("\x1b[{}m", codes.join(";"))
    }
}

fn is_zero(value: &u16) -> bool {
    *value == 0
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedLine {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<(usize, String)>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wraps: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedBlock {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedScreen {
    pub version: u32,
    #[serde(default)]
    pub styles: Vec<SavedStyle>,
    #[serde(default)]
    pub lines: Vec<SavedLine>,
    #[serde(default)]
    pub blocks: Vec<SavedBlock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Replay {
    pub text: String,
    pub blocks: BTreeMap<u64, Block>,
    pub last_block: u64,
}

pub fn capture(term: &Screen, known: &BTreeMap<u64, Block>) -> Option<SavedScreen> {
    let bottom = term.bottommost_line();
    let top = (bottom - SAVED_LINES as i32 + 1).max(term.primary_topmost_line());
    let columns = term.columns();
    let mut screen = SavedScreen { version: FORMAT_VERSION, ..SavedScreen::default() };
    let mut style_numbers: HashMap<SavedStyle, usize> = HashMap::new();
    let mut block_ids = BTreeSet::new();
    let mut link_numbers: HashMap<String, u32> = HashMap::new();
    let mut last_uri: Option<Cow<str>> = None;
    let mut last_link = CellLink::None;
    let mut cells: Vec<Cell> = Vec::with_capacity(columns);
    'lines: for line in top..=bottom {
        let wraps = term.primary_wraps(line);
        cells.clear();
        cells.extend((0..columns).map(|column| term.primary_cell(Point::new(line, column))));
        let end = if wraps { cells.len() } else { cells.iter().rposition(|cell| !is_padding(cell)).map_or(0, |last| last + 1) };
        let mut runs: Vec<(usize, String)> = Vec::new();
        for cell in cells[..end].iter().filter(|cell| !cell.is_spacer()) {
            let uri = cell.hyperlink_uri();
            if uri != last_uri {
                last_link = classify_link(uri.as_deref(), &mut screen.links, &mut link_numbers);
                last_uri = uri;
            }
            if last_link == CellLink::RestoredNote {
                continue 'lines;
            }
            let style = SavedStyle::of(cell, last_link);
            block_ids.extend(style.block);
            let number = *style_numbers.entry(style).or_insert_with(|| {
                screen.styles.push(style);
                screen.styles.len() - 1
            });
            match runs.last_mut() {
                Some((last, text)) if *last == number => push_cell(text, cell),
                _ => {
                    let mut text = String::new();
                    push_cell(&mut text, cell);
                    runs.push((number, text));
                }
            }
        }
        screen.lines.push(SavedLine { runs, wraps });
    }
    while screen.lines.last().is_some_and(|line| line.runs.is_empty() && !line.wraps) {
        screen.lines.pop();
    }
    if screen.lines.is_empty() {
        return None;
    }
    screen.blocks = block_ids
        .into_iter()
        .map(|id| {
            let block = known.get(&id);
            SavedBlock { id, command: block.and_then(|block| block.command.clone()), status: block.and_then(|block| block.status) }
        })
        .collect();
    Some(screen)
}

fn is_padding(cell: &Cell) -> bool {
    cell.is_blank() && !cell.inverse() && !cell.underlined() && !cell.strikeout() && SavedColor::from_color(cell.background()).is_none()
}

fn push_cell(text: &mut String, cell: &Cell) {
    text.push(cell.character());
    text.extend(cell.zerowidth());
}

#[derive(Clone, Copy, PartialEq)]
enum OpenLink {
    Block(u64),
    Saved(usize),
}

fn printable_command(command: &str) -> String {
    command.chars().filter(|character| !character.is_control() || matches!(character, '\n' | '\t')).collect()
}

impl SavedScreen {
    fn link_sequence(&self, link: Option<OpenLink>) -> String {
        match link {
            Some(OpenLink::Block(block)) => format!("\x1b]8;id=brisa-block-{block};{BLOCK_URI}{block}\x07"),
            Some(OpenLink::Saved(number)) => format!("\x1b]8;;{}\x07", self.links[number]),
            None => CLOSE_LINK.to_string(),
        }
    }

    pub fn replay(&self, note: &str) -> Replay {
        let mut numbers: HashMap<u64, u64> = HashMap::new();
        let mut blocks = BTreeMap::new();
        for saved in &self.blocks {
            let next = numbers.len() as u64 + 1;
            let Entry::Vacant(entry) = numbers.entry(saved.id) else { continue };
            let number = *entry.insert(next);
            if saved.command.is_some() || saved.status.is_some() {
                blocks.insert(number, Block { command: saved.command.as_deref().map(printable_command), status: saved.status });
            }
        }
        while blocks.len() > BLOCK_LIMIT {
            blocks.pop_first();
        }
        let plain = SavedStyle::default();
        let usable_links: Vec<bool> = self.links.iter().map(|link| savable_link(link)).collect();
        let mut text = String::new();
        let mut open_link = None;
        let lines = &self.lines[self.lines.len().saturating_sub(SAVED_LINES)..];
        for line in lines {
            for (number, run) in &line.runs {
                let style = self.styles.get(*number).unwrap_or(&plain);
                let link = style.block.and_then(|id| numbers.get(&id).copied()).map(OpenLink::Block).or_else(|| {
                    style.link.map(|link| link as usize).filter(|link| usable_links.get(*link) == Some(&true)).map(OpenLink::Saved)
                });
                if link != open_link {
                    text.push_str(&self.link_sequence(link));
                    open_link = link;
                }
                text.push_str(&style.sgr());
                text.extend(run.chars().filter(|character| !character.is_control()));
            }
            text.push_str("\x1b[0m");
            if !line.wraps {
                text.push_str("\r\n");
            }
        }
        if open_link.is_some() {
            text.push_str(CLOSE_LINK);
        }
        if lines.last().is_some_and(|line| line.wraps) {
            text.push_str("\r\n");
        }
        text.push_str(&restored_note(note));
        Replay { text, blocks, last_block: numbers.len() as u64 }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::blocks::{RowKind, classify};
    use crate::emulator::{Emulator, Rgb};
    use crate::images::{Geometry, ImageStore};
    use crate::shell_stream::ShellFilter;

    fn filter(columns: usize, lines: usize) -> ShellFilter {
        let geometry = Geometry { columns, lines, cell_width: 10.0, cell_height: 20.0, scale: 1.0 };
        ShellFilter::new("t".into(), Arc::new(Mutex::new(geometry)), Arc::new(Mutex::new(ImageStore::default())))
    }

    fn shell_terminal(filter: &mut ShellFilter, term: &Emulator, script: &[u8]) {
        let mut filtered = Vec::new();
        filter.feed(script, &mut filtered);
        term.feed(&filtered);
    }

    fn round_trip(screen: &SavedScreen) -> SavedScreen {
        serde_json::from_str(&serde_json::to_string(screen).unwrap()).unwrap()
    }

    fn row_text(term: &Emulator, line: i32) -> String {
        let screen = term.lock();
        screen.text(Point::new(line, 0), Point::new(line, screen.last_column())).trim_end().to_string()
    }

    const SESSION: &[u8] = b"\x1b]133;A\x07~ $ \x1b]133;B\x07false\r\n\x1b]133;C\x07oops\r\nmore\r\n\x1b]133;D;1\x07\x1b]133;A\x07~ $ \x1b]133;B\x07echo hi\r\n\x1b]133;C\x07hi\r\n\x1b]133;D;0\x07\x1b]133;A\x07~ $ \x1b]133;B\x07";

    #[test]
    fn colors_and_attributes_come_back() {
        let term = Emulator::headless(30, 4);
        term.feed(
            b"\x1b[1;31mred\x1b[0m \x1b[3;4:2;38;2;1;2;3;48;5;200mrgb\x1b[0m \x1b[7;9mx\x1b[0m \x1b[4:3mc\x1b[4:4md\x1b[4:5me\x1b[0m",
        );
        let screen = round_trip(&capture(&term.lock(), &BTreeMap::new()).unwrap());
        let restored = Emulator::headless(30, 4);
        restored.feed(screen.replay("restored").text.as_bytes());
        let restored = restored.lock();
        let red = restored.cell(Point::new(0, 0));
        assert_eq!((red.character(), red.foreground(), red.bold()), ('r', Color::Indexed(1), true));
        let rgb = restored.cell(Point::new(0, 4));
        assert_eq!(rgb.foreground(), Color::Rgb(Rgb { r: 1, g: 2, b: 3 }));
        assert_eq!(rgb.background(), Color::Indexed(200));
        assert!(rgb.italic() && rgb.underline() == Underline::Double && !rgb.bold());
        let marked = restored.cell(Point::new(0, 8));
        assert!(marked.inverse() && marked.strikeout());
        let styles: Vec<Underline> = (10..13).map(|column| restored.cell(Point::new(0, column)).underline()).collect();
        assert_eq!(styles, [Underline::Curly, Underline::Dotted, Underline::Dashed]);
        assert!(!restored.cell(Point::new(0, 3)).bold());
    }

    #[test]
    fn soft_wrapped_lines_reflow_at_the_new_width() {
        let term = Emulator::headless(10, 4);
        term.feed(b"abcdefghijklmno\r\nnext");
        let screen = capture(&term.lock(), &BTreeMap::new()).unwrap();
        assert!(screen.lines[0].wraps);
        let restored = Emulator::headless(20, 4);
        restored.feed(screen.replay("restored").text.as_bytes());
        assert_eq!(row_text(&restored, 0), "abcdefghijklmno");
        assert_eq!(row_text(&restored, 1), "next");
        assert_eq!(row_text(&restored, 2), "── restored ──");
    }

    #[test]
    fn wide_characters_and_accents_are_kept() {
        let term = Emulator::headless(10, 3);
        term.feed("日本 e\u{301}".as_bytes());
        let screen = capture(&term.lock(), &BTreeMap::new()).unwrap();
        let restored = Emulator::headless(20, 3);
        restored.feed(screen.replay("restored").text.as_bytes());
        assert_eq!(row_text(&restored, 0), "日本 e\u{301}");
    }

    #[test]
    fn commands_keep_their_blocks_and_failures() {
        let mut shell = filter(20, 8);
        shell.resume_after(6);
        let term = Emulator::headless(20, 8);
        shell_terminal(&mut shell, &term, SESSION);
        let mut known = BTreeMap::new();
        known.insert(7, Block { command: Some("false".into()), status: Some(1) });
        known.insert(8, Block { command: Some("echo hi".into()), status: Some(0) });
        let screen = round_trip(&capture(&term.lock(), &known).unwrap());
        assert_eq!(screen.blocks.iter().map(|block| block.id).collect::<Vec<_>>(), [7, 8, 9]);

        let replay = screen.replay("restored");
        assert_eq!(replay.last_block, 3);
        assert_eq!(replay.blocks.get(&1), Some(&Block { command: Some("false".into()), status: Some(1) }));
        assert_eq!(replay.blocks.get(&2), Some(&Block { command: Some("echo hi".into()), status: Some(0) }));
        assert_eq!(replay.blocks.get(&3), None);

        let restored = Emulator::headless(20, 10);
        restored.feed(replay.text.as_bytes());
        let mut next = filter(20, 10);
        next.resume_after(replay.last_block);
        shell_terminal(&mut next, &restored, b"\x1b]133;A\x07~ $ \x1b]133;B\x07");
        let kinds: Vec<RowKind> = classify(&restored.lock(), 0, 7).into_iter().map(|(_, kind)| kind).collect();
        assert_eq!(
            kinds,
            [
                RowKind::Prompt(1),
                RowKind::Output(1),
                RowKind::Output(1),
                RowKind::Prompt(2),
                RowKind::Output(2),
                RowKind::Prompt(3),
                RowKind::Output(3),
                RowKind::Prompt(4),
            ]
        );
    }

    #[test]
    fn saved_files_cannot_inject_escape_sequences() {
        let screen = SavedScreen {
            version: FORMAT_VERSION,
            styles: vec![SavedStyle { block: Some(5), ..SavedStyle::default() }],
            lines: vec![SavedLine { runs: vec![(0, "a\x1b]52;c;eA==\x07b".into()), (9, "\u{9b}c".into())], wraps: false }],
            blocks: vec![SavedBlock { id: 5, command: Some("ls\x1b[2J\nmake\t-j".into()), status: Some(0) }],
            links: Vec::new(),
        };
        let replay = screen.replay("restored");
        assert!(!replay.text.contains("\x1b]52"));
        assert!(!replay.text.contains('\u{9b}'));
        assert_eq!(replay.blocks[&1].command.as_deref(), Some("ls[2J\nmake\t-j"));
        let restored = Emulator::headless(30, 3);
        restored.feed(replay.text.as_bytes());
        assert_eq!(row_text(&restored, 0), "a]52;c;eA==bc");
    }

    fn line_text(line: &SavedLine) -> String {
        line.runs.iter().map(|(_, text)| text.as_str()).collect()
    }

    #[test]
    fn the_shell_screen_under_a_full_screen_program_is_saved() {
        let term = Emulator::headless(10, 3);
        term.feed(b"hello\r\n$ vim\r\n\x1b[?1049hvim buffer");
        assert!(term.lock().mode().alt_screen);
        let screen = capture(&term.lock(), &BTreeMap::new()).unwrap();
        let texts: Vec<String> = screen.lines.iter().map(line_text).collect();
        assert_eq!(texts, ["hello", "$ vim"]);
    }

    #[test]
    fn only_the_alternate_screen_is_not_saved_when_nothing_is_under_it() {
        let term = Emulator::headless(10, 3);
        term.feed(b"\x1b[?1049hvim");
        assert_eq!(capture(&term.lock(), &BTreeMap::new()), None);
    }

    #[test]
    fn restoring_at_a_narrower_width_rewraps_the_text() {
        let term = Emulator::headless(20, 4);
        term.feed(b"abcdefghijklmnopqrs\r\nnext");
        let screen = capture(&term.lock(), &BTreeMap::new()).unwrap();
        let restored = Emulator::headless(8, 8);
        restored.feed(screen.replay("restored").text.as_bytes());
        let rows: Vec<String> = (0..4).map(|line| row_text(&restored, line)).collect();
        assert_eq!(rows, ["abcdefgh", "ijklmnop", "qrs", "next"]);
    }

    #[test]
    fn a_wide_character_pushed_past_the_wrap_column_rejoins_its_line() {
        let term = Emulator::headless(10, 3);
        term.feed("abcdefghi日本".as_bytes());
        assert!(term.lock().wraps(0));
        let screen = capture(&term.lock(), &BTreeMap::new()).unwrap();
        let restored = Emulator::headless(20, 3);
        restored.feed(screen.replay("restored").text.as_bytes());
        assert_eq!(row_text(&restored, 0), "abcdefghi日本");
        assert_eq!(row_text(&restored, 1), "── restored ──");
    }

    #[test]
    fn only_the_newest_blocks_are_kept() {
        let extra = 5;
        let blocks: Vec<SavedBlock> =
            (1..=(BLOCK_LIMIT + extra) as u64).map(|id| SavedBlock { id, command: Some(format!("c{id}")), status: Some(0) }).collect();
        let screen = SavedScreen {
            version: FORMAT_VERSION,
            lines: vec![SavedLine { runs: vec![(0, "x".into())], wraps: false }],
            blocks,
            ..SavedScreen::default()
        };
        let replay = screen.replay("restored");
        assert_eq!(replay.blocks.len(), BLOCK_LIMIT);
        assert_eq!(replay.last_block, (BLOCK_LIMIT + extra) as u64);
        assert_eq!(replay.blocks.keys().next(), Some(&(extra as u64 + 1)));
    }

    #[test]
    fn at_most_the_saved_line_count_is_kept() {
        let term = Emulator::headless(10, 4);
        let text: String = (0..SAVED_LINES + 500).map(|line| format!("l{line}\r\n")).collect();
        term.feed(text.as_bytes());
        let screen = capture(&term.lock(), &BTreeMap::new()).unwrap();
        assert!(screen.lines.len() <= SAVED_LINES);
        assert_eq!(screen.lines.last().map(line_text), Some(format!("l{}", SAVED_LINES + 499)));

        let lines = (0..SAVED_LINES + 1000).map(|line| SavedLine { runs: vec![(0, format!("l{line}"))], wraps: false }).collect();
        let screen = SavedScreen { version: FORMAT_VERSION, lines, ..SavedScreen::default() };
        let text = screen.replay("restored").text;
        assert!(text.contains("l1000\x1b"));
        assert!(!text.contains("l999\x1b"));
    }

    #[test]
    fn a_capture_that_starts_inside_a_wrapped_line_keeps_the_rest_of_it() {
        let term = Emulator::headless(10, 4);
        let mut text = "x".repeat(25);
        text.push_str("\r\n");
        text.extend((0..SAVED_LINES - 3).map(|line| format!("n{line}\r\n")));
        term.feed(text.as_bytes());
        let screen = capture(&term.lock(), &BTreeMap::new()).unwrap();
        assert_eq!(line_text(&screen.lines[0]), "x".repeat(10));
        assert!(screen.lines[0].wraps);
        assert_eq!(line_text(&screen.lines[1]), "x".repeat(5));
        let restored = Emulator::headless(30, 4);
        restored.feed(screen.replay("restored").text.as_bytes());
        let first = restored.lock().topmost_line();
        assert_eq!(row_text(&restored, first), "x".repeat(15));
    }

    #[test]
    fn web_links_come_back_and_other_links_do_not() {
        let term = Emulator::headless(40, 3);
        term.feed(b"\x1b]8;;https://example.com/a;b\x07site\x1b]8;;\x07 \x1b]8;;javascript:alert(1)\x07bad\x1b]8;;\x07 \x1b]8;;mailto:me@example.com\x07mail\x1b]8;;\x07");
        let screen = round_trip(&capture(&term.lock(), &BTreeMap::new()).unwrap());
        assert_eq!(screen.links, ["https://example.com/a;b", "mailto:me@example.com"]);
        let restored = Emulator::headless(40, 3);
        restored.feed(screen.replay("restored").text.as_bytes());
        let restored = restored.lock();
        let link = |column: usize| restored.cell(Point::new(0, column)).hyperlink_uri().map(|uri| uri.into_owned());
        assert_eq!(link(0).as_deref(), Some("https://example.com/a;b"));
        assert_eq!(link(4), None);
        assert_eq!(link(5), None);
        assert_eq!(link(9).as_deref(), Some("mailto:me@example.com"));
    }

    #[test]
    fn saved_links_are_checked_before_they_are_replayed() {
        let screen = SavedScreen {
            version: FORMAT_VERSION,
            styles: vec![SavedStyle { link: Some(0), ..SavedStyle::default() }, SavedStyle { link: Some(1), ..SavedStyle::default() }],
            lines: vec![SavedLine { runs: vec![(0, "a".into()), (1, "b".into())], wraps: false }],
            links: vec!["https://x\x1b]52;c;eA==\x07".into(), format!("https://{}", "a".repeat(LINK_LENGTH_LIMIT))],
            ..SavedScreen::default()
        };
        let text = screen.replay("restored").text;
        assert!(!text.contains("https://"));
        assert!(!text.contains("\x1b]52"));
        assert!(savable_link("HTTPS://example.com"));
        assert!(savable_link("file:///tmp/a"));
        assert!(!savable_link("https://"));
        assert!(!savable_link("ftp://example.com"));
    }

    #[test]
    fn the_restored_marker_is_not_saved_again() {
        let term = Emulator::headless(20, 6);
        term.feed(b"ls\r\nfile\r\n");
        let mut screen = capture(&term.lock(), &BTreeMap::new()).unwrap();
        for _ in 0..3 {
            let restored = Emulator::headless(20, 6);
            restored.feed(screen.replay("restored").text.as_bytes());
            restored.feed(b"$ ");
            screen = capture(&restored.lock(), &BTreeMap::new()).unwrap();
        }
        let texts: Vec<String> = screen.lines.iter().map(line_text).collect();
        assert_eq!(texts, ["ls", "file", "$", "$", "$"]);
    }

    #[test]
    fn empty_screens_are_not_saved() {
        let term = Emulator::headless(10, 3);
        term.feed(b"\r\n\r\n");
        assert_eq!(capture(&term.lock(), &BTreeMap::new()), None);
    }
}
