use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::ops::Range;

use crate::emulator::Color;

pub const DEFAULT_FOREGROUND: Color = Color::Indexed(256);
pub const DEFAULT_BACKGROUND: Color = Color::Indexed(257);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Style {
    pub foreground: Color,
    pub background: Color,
    pub underline_color: Option<Color>,
    pub flags: u16,
    pub hyperlink: u32,
}

impl Style {
    pub const BOLD: u16 = 1;
    pub const DIM: u16 = 1 << 1;
    pub const ITALIC: u16 = 1 << 2;
    pub const UNDERLINE: u16 = 1 << 3;
    pub const DOUBLE_UNDERLINE: u16 = 1 << 4;
    pub const UNDERCURL: u16 = 1 << 5;
    pub const DOTTED_UNDERLINE: u16 = 1 << 6;
    pub const DASHED_UNDERLINE: u16 = 1 << 7;
    pub const INVERSE: u16 = 1 << 8;
    pub const HIDDEN: u16 = 1 << 9;
    pub const STRIKEOUT: u16 = 1 << 10;
    pub const ALL_UNDERLINES: u16 =
        Self::UNDERLINE | Self::DOUBLE_UNDERLINE | Self::UNDERCURL | Self::DOTTED_UNDERLINE | Self::DASHED_UNDERLINE;

    pub const DEFAULT: Style = Style {
        foreground: DEFAULT_FOREGROUND,
        background: DEFAULT_BACKGROUND,
        underline_color: None,
        flags: 0,
        hyperlink: 0,
    };

    pub fn has(&self, flag: u16) -> bool {
        self.flags & flag != 0
    }

    pub fn blank(&self) -> Style {
        Style { background: self.background, ..Style::DEFAULT }
    }
}

#[derive(Default)]
pub struct StyleHasher(u64);

impl StyleHasher {
    fn add(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for StyleHasher {
    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.add(byte as u64);
        }
    }

    fn write_u8(&mut self, value: u8) {
        self.add(value as u64);
    }

    fn write_u16(&mut self, value: u16) {
        self.add(value as u64);
    }

    fn write_u32(&mut self, value: u32) {
        self.add(value as u64);
    }

    fn write_u64(&mut self, value: u64) {
        self.add(value);
    }

    fn write_usize(&mut self, value: usize) {
        self.add(value as u64);
    }

    fn write_isize(&mut self, value: isize) {
        self.add(value as u64);
    }
}

pub struct Styles {
    list: Vec<Style>,
    blanks: Vec<u32>,
    ids: HashMap<Style, u32, BuildHasherDefault<StyleHasher>>,
    transitions: HashMap<u64, u32, BuildHasherDefault<StyleHasher>>,
}

impl Styles {
    pub fn new() -> Self {
        let mut ids = HashMap::default();
        ids.insert(Style::DEFAULT, 0);
        Self { list: vec![Style::DEFAULT], blanks: vec![0], ids, transitions: HashMap::default() }
    }

    pub fn intern(&mut self, style: Style) -> u32 {
        if let Some(&id) = self.ids.get(&style) {
            return id;
        }
        let id = self.list.len() as u32;
        self.list.push(style);
        self.blanks.push(0);
        self.ids.insert(style, id);
        if style.background != DEFAULT_BACKGROUND {
            self.blanks[id as usize] = self.intern(style.blank());
        }
        id
    }

    pub fn transition(&mut self, id: u32, operation: u32, apply: impl FnOnce(&mut Style)) -> u32 {
        let key = (id as u64) << 32 | operation as u64;
        if let Some(&next) = self.transitions.get(&key) {
            return next;
        }
        let mut style = self.list[id as usize];
        apply(&mut style);
        let next = self.intern(style);
        self.transitions.insert(key, next);
        next
    }

    pub fn get(&self, id: u32) -> &Style {
        &self.list[id as usize]
    }

    pub fn blank(&self, id: u32) -> u32 {
        self.blanks[id as usize]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    content: u32,
    pub style: u32,
}

impl Cell {
    const CHARACTER: u32 = 0x1f_ffff;
    pub const WIDE: u32 = 1 << 21;
    pub const SPACER: u32 = 1 << 22;
    pub const LEADING_SPACER: u32 = 1 << 23;
    pub const WRAPLINE: u32 = 1 << 24;
    pub const ZEROWIDTH: u32 = 1 << 25;

    pub fn new(character: char, style: u32, flags: u32) -> Self {
        Self { content: character as u32 | flags, style }
    }

    pub fn ascii(byte: u8, style: u32) -> Self {
        Self { content: byte as u32, style }
    }

    pub fn blank(style: u32) -> Self {
        Self { content: 0, style }
    }

    pub fn character(self) -> char {
        match self.content & Self::CHARACTER {
            0 => ' ',
            code => char::from_u32(code).unwrap_or(' '),
        }
    }

    pub fn set_character(&mut self, character: char) {
        self.content = (self.content & !Self::CHARACTER) | character as u32;
    }

    pub fn has(self, flag: u32) -> bool {
        self.content & flag != 0
    }

    pub fn insert(&mut self, flag: u32) {
        self.content |= flag;
    }

    pub fn remove(&mut self, flag: u32) {
        self.content &= !flag;
    }
}

#[derive(Clone)]
pub struct Row {
    pub cells: Vec<Cell>,
    zerowidth: Vec<(usize, Vec<char>)>,
}

impl Row {
    pub fn new(columns: usize, blank: Cell) -> Self {
        Self { cells: vec![blank; columns], zerowidth: Vec::new() }
    }

    pub fn reset(&mut self, blank: Cell) {
        self.cells.fill(blank);
        self.zerowidth.clear();
    }

    pub fn zerowidth(&self, column: usize) -> &[char] {
        if !self.cells[column].has(Cell::ZEROWIDTH) {
            return &[];
        }
        self.zerowidth.iter().find(|(at, _)| *at == column).map(|(_, characters)| characters.as_slice()).unwrap_or(&[])
    }

    pub fn push_zerowidth(&mut self, column: usize, character: char) {
        self.cells[column].insert(Cell::ZEROWIDTH);
        match self.zerowidth.iter_mut().find(|(at, _)| *at == column) {
            Some((_, characters)) => characters.push(character),
            None => self.zerowidth.push((column, vec![character])),
        }
    }

    pub fn clear_zerowidth(&mut self, column: usize) {
        if self.cells[column].has(Cell::ZEROWIDTH) {
            self.cells[column].remove(Cell::ZEROWIDTH);
            self.zerowidth.retain(|(at, _)| *at != column);
        }
    }

    pub fn set(&mut self, column: usize, cell: Cell) {
        if self.cells[column].has(Cell::ZEROWIDTH) {
            self.zerowidth.retain(|(at, _)| *at != column);
        }
        self.cells[column] = cell;
    }

    pub fn swap(&mut self, first: usize, second: usize) {
        self.cells.swap(first, second);
        for (at, _) in &mut self.zerowidth {
            if *at == first {
                *at = second;
            } else if *at == second {
                *at = first;
            }
        }
    }

    pub fn clear_wide(&mut self, column: usize) {
        self.clear_zerowidth(column);
        let cell = &mut self.cells[column];
        cell.remove(Cell::WIDE);
        cell.set_character(' ');
    }

    pub fn take_zerowidth(&mut self) -> Vec<(usize, Vec<char>)> {
        std::mem::take(&mut self.zerowidth)
    }

    pub fn put_zerowidth(&mut self, column: usize, characters: Vec<char>) {
        self.cells[column].insert(Cell::ZEROWIDTH);
        self.zerowidth.push((column, characters));
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Charset {
    #[default]
    Ascii,
    LineDrawing,
}

impl Charset {
    pub fn map(self, character: char) -> char {
        match self {
            Charset::Ascii => character,
            Charset::LineDrawing => match character {
                '_' => ' ',
                '`' => '◆',
                'a' => '▒',
                'b' => '\u{2409}',
                'c' => '\u{240c}',
                'd' => '\u{240d}',
                'e' => '\u{240a}',
                'f' => '°',
                'g' => '±',
                'h' => '\u{2424}',
                'i' => '\u{240b}',
                'j' => '┘',
                'k' => '┐',
                'l' => '┌',
                'm' => '└',
                'n' => '┼',
                'o' => '⎺',
                'p' => '⎻',
                'q' => '─',
                'r' => '⎼',
                's' => '⎽',
                't' => '├',
                'u' => '┤',
                'v' => '┴',
                'w' => '┬',
                'x' => '│',
                'y' => '≤',
                'z' => '≥',
                '{' => 'π',
                '|' => '≠',
                '}' => '£',
                '~' => '·',
                other => other,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Template {
    pub style: Style,
    pub id: u32,
    pub blank: u32,
}

impl Default for Template {
    fn default() -> Self {
        Self { style: Style::DEFAULT, id: 0, blank: 0 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cursor {
    pub line: usize,
    pub column: usize,
    pub template: Template,
    pub charsets: [Charset; 4],
    pub input_needs_wrap: bool,
}

pub struct Grid {
    rows: Vec<Row>,
    zero: usize,
    history: usize,
    max_history: usize,
    lines: usize,
    columns: usize,
    pub cursor: Cursor,
    pub saved_cursor: Cursor,
}

impl Grid {
    pub fn new(columns: usize, lines: usize, max_history: usize) -> Self {
        Self {
            rows: (0..lines).map(|_| Row::new(columns, Cell::default())).collect(),
            zero: 0,
            history: 0,
            max_history,
            lines,
            columns,
            cursor: Cursor::default(),
            saved_cursor: Cursor::default(),
        }
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn lines(&self) -> usize {
        self.lines
    }

    pub fn history(&self) -> usize {
        self.history
    }

    pub fn max_history(&self) -> usize {
        self.max_history
    }

    pub fn topmost_line(&self) -> i32 {
        -(self.history as i32)
    }

    fn physical(&self, line: i32) -> usize {
        debug_assert!(line >= self.topmost_line() && line < self.lines as i32);
        let index = self.zero + (self.history as i32 + line) as usize;
        if index >= self.rows.len() { index - self.rows.len() } else { index }
    }

    pub fn row(&self, line: i32) -> &Row {
        &self.rows[self.physical(line)]
    }

    pub fn row_mut(&mut self, line: i32) -> &mut Row {
        let index = self.physical(line);
        &mut self.rows[index]
    }

    pub fn cell(&self, line: i32, column: usize) -> Cell {
        self.row(line).cells[column]
    }

    pub fn cell_mut(&mut self, line: i32, column: usize) -> &mut Cell {
        &mut self.row_mut(line).cells[column]
    }

    pub fn blank(&self) -> Cell {
        Cell::blank(self.cursor.template.blank)
    }

    pub fn swap_rows(&mut self, first: i32, second: i32) {
        let first = self.physical(first);
        let second = self.physical(second);
        self.rows.swap(first, second);
    }

    pub fn reset_rows(&mut self, lines: Range<i32>) {
        let blank = self.blank();
        for line in lines.start.max(self.topmost_line())..lines.end {
            self.row_mut(line).reset(blank);
        }
    }

    fn normalize(&mut self) {
        if self.zero != 0 {
            self.rows.rotate_left(self.zero);
            self.zero = 0;
        }
    }

    fn advance(&mut self, positions: usize) {
        for _ in 0..positions {
            if self.history < self.max_history {
                self.normalize();
                self.rows.push(Row::new(self.columns, Cell::default()));
                self.history += 1;
            } else {
                self.zero = (self.zero + 1) % self.rows.len();
            }
        }
    }

    fn contiguous(&mut self, lines: Range<i32>) -> Option<&mut [Row]> {
        let start = self.physical(lines.start);
        let end = self.physical(lines.end - 1) + 1;
        (start < end).then(|| &mut self.rows[start..end])
    }

    pub fn scroll_up(&mut self, region: Range<i32>, positions: usize) {
        let count = positions as i32;
        if region.end - region.start <= count && region.start != 0 {
            self.reset_rows(region);
            return;
        }
        if region.start == 0 {
            self.advance(positions);
            for line in (region.end..self.lines as i32).rev() {
                self.swap_rows(line, line - count);
            }
        } else if let Some(rows) = self.contiguous(region.clone()) {
            rows.rotate_left(positions);
        } else {
            for line in region.start..region.end - count {
                self.swap_rows(line, line + count);
            }
        }
        self.reset_rows(region.end - count..region.end);
    }

    pub fn scroll_down(&mut self, region: Range<i32>, positions: usize) {
        let count = positions as i32;
        if region.end - region.start <= count {
            self.reset_rows(region);
            return;
        }
        if let Some(rows) = self.contiguous(region.clone()) {
            rows.rotate_right(positions);
        } else {
            for line in (region.start + count..region.end).rev() {
                self.swap_rows(line, line - count);
            }
        }
        self.reset_rows(region.start..region.start + count);
    }

    pub fn clear_history(&mut self) {
        self.normalize();
        self.rows.drain(..self.history);
        self.history = 0;
    }

    pub fn reset(&mut self) {
        self.clear_history();
        self.cursor = Cursor::default();
        self.saved_cursor = Cursor::default();
        self.reset_rows(0..self.lines as i32);
    }

    pub fn is_empty_cell(&self, cell: Cell, styles: &Styles) -> bool {
        let character = cell.character();
        let style = styles.get(cell.style);
        (character == ' ' || character == '\t')
            && style.background == DEFAULT_BACKGROUND
            && style.foreground == DEFAULT_FOREGROUND
            && !style.has(Style::INVERSE | Style::ALL_UNDERLINES | Style::STRIKEOUT)
            && !cell.has(Cell::WRAPLINE | Cell::SPACER | Cell::LEADING_SPACER | Cell::ZEROWIDTH)
    }

    pub fn clear_viewport(&mut self, styles: &Styles) {
        let mut stop = 0;
        'search: for line in (self.topmost_line()..self.lines as i32).rev() {
            if line < 0 {
                stop = line;
                break;
            }
            for column in (0..self.columns).rev() {
                if line == self.topmost_line() && column == 0 {
                    stop = line;
                    break 'search;
                }
                if !self.is_empty_cell(self.cell(line, column), styles) {
                    stop = line;
                    break 'search;
                }
            }
        }
        let positions = (stop + 1) as usize;
        self.scroll_up(0..self.lines as i32, positions);
        self.reset_rows(0..(self.lines - positions) as i32);
    }

    pub fn rebuild(&mut self, rows: Vec<Row>, columns: usize, lines: usize, history: usize) {
        self.rows = rows;
        self.zero = 0;
        self.columns = columns;
        self.lines = lines;
        self.history = history;
    }

    pub fn take_rows(&mut self) -> Vec<Row> {
        self.normalize();
        std::mem::take(&mut self.rows)
    }
}
