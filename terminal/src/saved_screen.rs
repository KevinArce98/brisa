use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::blocks::{BLOCK_LIMIT, Block};
use crate::emulator::{Cell, Color, Point, Screen};
use crate::session::SAVED_LINES;
use crate::shell_stream::{BLOCK_URI, parse_block_uri};

pub const FORMAT_VERSION: u32 = 1;

const CLOSE_LINK: &str = "\x1b]8;;\x07";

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

    const SGR_ATTRIBUTES: [(u16, &'static str); 8] = [
        (Self::BOLD, "1"),
        (Self::DIM, "2"),
        (Self::ITALIC, "3"),
        (Self::UNDERLINE, "4"),
        (Self::DOUBLE_UNDERLINE, "4:2"),
        (Self::INVERSE, "7"),
        (Self::HIDDEN, "8"),
        (Self::STRIKEOUT, "9"),
    ];

    fn of(cell: &Cell) -> Self {
        let attributes = [
            (cell.bold(), Self::BOLD),
            (cell.dim(), Self::DIM),
            (cell.italic(), Self::ITALIC),
            (cell.underlined() && !cell.double_underline(), Self::UNDERLINE),
            (cell.double_underline(), Self::DOUBLE_UNDERLINE),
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
            block: cell.hyperlink().and_then(|link| parse_block_uri(link.uri())),
        }
    }

    fn sgr(&self) -> String {
        let mut codes = vec!["0".to_string()];
        codes.extend(
            Self::SGR_ATTRIBUTES
                .iter()
                .filter(|(flag, _)| self.attributes & *flag != 0)
                .map(|(_, code)| code.to_string()),
        );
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
}

#[derive(Debug, Default, PartialEq)]
pub struct Replay {
    pub text: String,
    pub blocks: BTreeMap<u64, Block>,
    pub last_block: u64,
}

pub fn capture(term: &Screen, known: &BTreeMap<u64, Block>) -> Option<SavedScreen> {
    if term.mode().alt_screen {
        return None;
    }
    let bottom = term.bottommost_line();
    let top = (bottom - SAVED_LINES as i32 + 1).max(term.topmost_line());
    let mut screen = SavedScreen { version: FORMAT_VERSION, ..SavedScreen::default() };
    let mut style_numbers: HashMap<SavedStyle, usize> = HashMap::new();
    let mut block_ids = BTreeSet::new();
    for line in top..=bottom {
        let wraps = term.wraps(line);
        let cells: Vec<Cell> = (0..term.columns()).map(|column| term.cell(Point::new(line, column))).collect();
        let end = if wraps { cells.len() } else { cells.iter().rposition(|cell| !is_padding(cell)).map_or(0, |last| last + 1) };
        let mut runs: Vec<(usize, String)> = Vec::new();
        for cell in cells[..end].iter().filter(|cell| !cell.is_spacer()) {
            let style = SavedStyle::of(cell);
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

fn link_sequence(block: Option<u64>) -> String {
    match block {
        Some(block) => format!("\x1b]8;id=brisa-block-{block};{BLOCK_URI}{block}\x07"),
        None => CLOSE_LINK.to_string(),
    }
}

fn printable_command(command: &str) -> String {
    command.chars().filter(|character| !character.is_control() || matches!(character, '\n' | '\t')).collect()
}

impl SavedScreen {
    pub fn replay(&self, note: &str) -> Replay {
        let mut numbers: HashMap<u64, u64> = HashMap::new();
        let mut blocks = BTreeMap::new();
        for saved in &self.blocks {
            if numbers.contains_key(&saved.id) {
                continue;
            }
            let number = numbers.len() as u64 + 1;
            numbers.insert(saved.id, number);
            if saved.command.is_some() || saved.status.is_some() {
                blocks.insert(number, Block { command: saved.command.as_deref().map(printable_command), status: saved.status });
            }
        }
        while blocks.len() > BLOCK_LIMIT {
            blocks.pop_first();
        }
        let plain = SavedStyle::default();
        let mut text = String::new();
        let mut open_link = None;
        let lines = &self.lines[self.lines.len().saturating_sub(SAVED_LINES)..];
        for line in lines {
            for (number, run) in &line.runs {
                let style = self.styles.get(*number).unwrap_or(&plain);
                let block = style.block.and_then(|id| numbers.get(&id).copied());
                if block != open_link {
                    text.push_str(&link_sequence(block));
                    open_link = block;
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
        text.push_str(&format!("\x1b[2m── {note} ──\x1b[0m\r\n"));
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
        term.feed(b"\x1b[1;31mred\x1b[0m \x1b[3;4:2;38;2;1;2;3;48;5;200mrgb\x1b[0m \x1b[7;9mx\x1b[0m");
        let screen = round_trip(&capture(&term.lock(), &BTreeMap::new()).unwrap());
        let restored = Emulator::headless(30, 4);
        restored.feed(screen.replay("restored").text.as_bytes());
        let restored = restored.lock();
        let red = restored.cell(Point::new(0, 0));
        assert_eq!((red.character(), red.foreground(), red.bold()), ('r', Color::Indexed(1), true));
        let rgb = restored.cell(Point::new(0, 4));
        assert_eq!(rgb.foreground(), Color::Rgb(Rgb { r: 1, g: 2, b: 3 }));
        assert_eq!(rgb.background(), Color::Indexed(200));
        assert!(rgb.italic() && rgb.double_underline() && !rgb.bold());
        let marked = restored.cell(Point::new(0, 8));
        assert!(marked.inverse() && marked.strikeout());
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
        };
        let replay = screen.replay("restored");
        assert!(!replay.text.contains("\x1b]52"));
        assert!(!replay.text.contains('\u{9b}'));
        assert_eq!(replay.blocks[&1].command.as_deref(), Some("ls[2J\nmake\t-j"));
        let restored = Emulator::headless(30, 3);
        restored.feed(replay.text.as_bytes());
        assert_eq!(row_text(&restored, 0), "a]52;c;eA==bc");
    }

    #[test]
    fn programs_in_the_alternate_screen_are_not_saved() {
        let term = Emulator::headless(10, 3);
        term.feed(b"\x1b[?1049hvim");
        assert_eq!(capture(&term.lock(), &BTreeMap::new()), None);
    }

    #[test]
    fn empty_screens_are_not_saved() {
        let term = Emulator::headless(10, 3);
        term.feed(b"\r\n\r\n");
        assert_eq!(capture(&term.lock(), &BTreeMap::new()), None);
    }
}
