use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::ops::Range;

use hashbrown::HashTable;

use crate::emulator::{Color, Rgb, Scroll};

pub const DEFAULT_FOREGROUND: Color = Color::Indexed(256);
pub const DEFAULT_BACKGROUND: Color = Color::Indexed(257);

const PACKED_RGB: u32 = 1 << 31;
const NO_COLOR: u32 = u32::MAX;

const fn pack(color: Color) -> u32 {
    match color {
        Color::Indexed(index) => index as u32,
        Color::Rgb(Rgb { r, g, b }) => PACKED_RGB | (r as u32) << 16 | (g as u32) << 8 | b as u32,
    }
}

fn unpack(value: u32) -> Color {
    if value & PACKED_RGB != 0 {
        Color::Rgb(Rgb { r: (value >> 16) as u8, g: (value >> 8) as u8, b: value as u8 })
    } else {
        Color::Indexed(value as usize)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    foreground: u32,
    background: u32,
    underline_color: u32,
    pub hyperlink: u32,
    pub flags: u16,
}

impl Hash for Style {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.foreground as u64 | (self.background as u64) << 32);
        state.write_u64(self.underline_color as u64 | (self.hyperlink as u64) << 32);
        state.write_u16(self.flags);
    }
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
        foreground: pack(DEFAULT_FOREGROUND),
        background: pack(DEFAULT_BACKGROUND),
        underline_color: NO_COLOR,
        hyperlink: 0,
        flags: 0,
    };

    pub fn has(&self, flag: u16) -> bool {
        self.flags & flag != 0
    }

    pub fn blank(&self) -> Style {
        Style { background: self.background, ..Style::DEFAULT }
    }

    pub fn reset(&mut self) {
        *self = Style { hyperlink: self.hyperlink, ..Style::DEFAULT };
    }

    pub fn foreground(&self) -> Color {
        unpack(self.foreground)
    }

    pub fn background(&self) -> Color {
        unpack(self.background)
    }

    pub fn underline_color(&self) -> Option<Color> {
        (self.underline_color != NO_COLOR).then(|| unpack(self.underline_color))
    }

    pub fn set_foreground(&mut self, color: Color) {
        self.foreground = pack(color);
    }

    pub fn set_background(&mut self, color: Color) {
        self.background = pack(color);
    }

    pub fn set_underline_color(&mut self, color: Option<Color>) {
        self.underline_color = color.map_or(NO_COLOR, pack);
    }

    // The style as SGR parameters, starting from a reset.
    pub fn sgr_report(&self) -> String {
        let mut parameters = vec!["0".to_string()];
        for (flag, code) in [
            (Self::BOLD, "1"),
            (Self::DIM, "2"),
            (Self::ITALIC, "3"),
            (Self::UNDERLINE, "4"),
            (Self::DOUBLE_UNDERLINE, "4:2"),
            (Self::UNDERCURL, "4:3"),
            (Self::DOTTED_UNDERLINE, "4:4"),
            (Self::DASHED_UNDERLINE, "4:5"),
            (Self::INVERSE, "7"),
            (Self::HIDDEN, "8"),
            (Self::STRIKEOUT, "9"),
        ] {
            if self.has(flag) {
                parameters.push(code.to_string());
            }
        }
        let extended = |code: u8, color: Color| match color {
            Color::Rgb(rgb) => format!("{code}:2:{}:{}:{}", rgb.r, rgb.g, rgb.b),
            Color::Indexed(index) => format!("{code}:5:{index}"),
        };
        for (packed, default, code) in [(self.foreground, Self::DEFAULT.foreground, 30), (self.background, Self::DEFAULT.background, 40)] {
            match unpack(packed) {
                _ if packed == default => {}
                Color::Indexed(index @ 0..=7) => parameters.push((code + index).to_string()),
                Color::Indexed(index @ 8..=15) => parameters.push((code + 60 + index - 8).to_string()),
                color => parameters.push(extended(code as u8 + 8, color)),
            }
        }
        parameters.extend(self.underline_color().map(|color| extended(58, color)));
        parameters.join(";")
    }

    pub fn has_default_colors(&self) -> bool {
        self.foreground == Style::DEFAULT.foreground && self.background == Style::DEFAULT.background
    }

    pub fn has_default_background(&self) -> bool {
        self.background == Style::DEFAULT.background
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

const MAX_TRANSITIONS: usize = 1 << 14;
const MAX_ZEROWIDTH_PER_CELL: usize = 16;

fn hash_style(style: &Style) -> u64 {
    let mut hasher = StyleHasher::default();
    style.hash(&mut hasher);
    hasher.finish()
}

pub struct Styles {
    list: Vec<Style>,
    blanks: Vec<u32>,
    ids: HashTable<u32>,
    transitions: HashMap<u64, u32, BuildHasherDefault<StyleHasher>>,
}

impl Styles {
    pub fn new() -> Self {
        let mut ids = HashTable::new();
        ids.insert_unique(hash_style(&Style::DEFAULT), 0, |_| hash_style(&Style::DEFAULT));
        Self { list: vec![Style::DEFAULT], blanks: vec![0], ids, transitions: HashMap::default() }
    }

    pub fn intern(&mut self, style: Style) -> u32 {
        let hash = hash_style(&style);
        if let Some(&id) = self.ids.find(hash, |&id| self.list[id as usize] == style) {
            return id;
        }
        let id = self.list.len() as u32;
        self.list.push(style);
        self.blanks.push(0);
        let list = &self.list;
        self.ids.insert_unique(hash, id, |&id| hash_style(&list[id as usize]));
        if !style.has_default_background() {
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
        if self.transitions.len() >= MAX_TRANSITIONS {
            self.transitions.clear();
        }
        self.transitions.insert(key, next);
        next
    }

    pub fn get(&self, id: u32) -> &Style {
        &self.list[id as usize]
    }

    pub fn blank(&self, id: u32) -> u32 {
        self.blanks[id as usize]
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn retain(&mut self, used: &[bool], link_remap: Option<&[u32]>) -> Vec<u32> {
        let mut remap = vec![0; self.list.len()];
        let mut next = 0;
        for (old, &used) in used.iter().enumerate() {
            if used {
                remap[old] = next;
                next += 1;
            }
        }
        let mut old = 0;
        self.list.retain(|_| {
            old += 1;
            used[old - 1]
        });
        let mut old = 0;
        let blanks = &mut self.blanks;
        blanks.retain(|_| {
            old += 1;
            used[old - 1]
        });
        for blank in blanks.iter_mut() {
            *blank = remap[*blank as usize];
        }
        match link_remap {
            None => self.ids.retain(|id| {
                let old = *id as usize;
                *id = remap[old];
                used[old]
            }),
            Some(link_remap) => {
                for style in &mut self.list {
                    style.hyperlink = link_remap[style.hyperlink as usize];
                }
                self.ids.clear();
                let list = &self.list;
                for (id, style) in list.iter().enumerate() {
                    self.ids.insert_unique(hash_style(style), id as u32, |&id| hash_style(&list[id as usize]));
                }
            }
        }
        self.transitions.clear();
        remap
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

type Combining = Vec<(usize, Vec<char>)>;

#[derive(Clone)]
pub struct Row {
    pub cells: Box<[Cell]>,
    zerowidth: Option<Box<Combining>>,
    stamp: u64,
}

impl Row {
    pub fn new(columns: usize, blank: Cell) -> Self {
        Self { cells: vec![blank; columns].into_boxed_slice(), zerowidth: None, stamp: 0 }
    }

    pub fn reset(&mut self, blank: Cell) {
        self.cells.fill(blank);
        self.zerowidth = None;
    }

    fn combining(&self) -> &[(usize, Vec<char>)] {
        self.zerowidth.as_deref().map_or(&[], Vec::as_slice)
    }

    fn remove_combining(&mut self, column: usize) {
        if let Some(combining) = self.zerowidth.as_mut() {
            combining.retain(|(at, _)| *at != column);
            if combining.is_empty() {
                self.zerowidth = None;
            }
        }
    }

    pub fn zerowidth(&self, column: usize) -> &[char] {
        if !self.cells[column].has(Cell::ZEROWIDTH) {
            return &[];
        }
        self.combining().iter().find(|(at, _)| *at == column).map(|(_, characters)| characters.as_slice()).unwrap_or(&[])
    }

    pub fn push_zerowidth(&mut self, column: usize, character: char) {
        self.cells[column].insert(Cell::ZEROWIDTH);
        let combining = self.zerowidth.get_or_insert_with(Box::default);
        match combining.iter_mut().find(|(at, _)| *at == column) {
            Some((_, characters)) if characters.len() < MAX_ZEROWIDTH_PER_CELL => characters.push(character),
            Some(_) => {}
            None => combining.push((column, vec![character])),
        }
    }

    pub fn clear_zerowidth(&mut self, column: usize) {
        if self.cells[column].has(Cell::ZEROWIDTH) {
            self.cells[column].remove(Cell::ZEROWIDTH);
            self.remove_combining(column);
        }
    }

    pub fn set(&mut self, column: usize, cell: Cell) {
        if self.cells[column].has(Cell::ZEROWIDTH) {
            self.remove_combining(column);
        }
        self.cells[column] = cell;
    }

    pub fn swap(&mut self, first: usize, second: usize) {
        self.cells.swap(first, second);
        for (at, _) in self.zerowidth.iter_mut().flat_map(|combining| combining.iter_mut()) {
            if *at == first {
                *at = second;
            } else if *at == second {
                *at = first;
            }
        }
    }

    pub fn repair_wide_boundary(&mut self, column: usize) {
        let columns = self.cells.len();
        if column < columns && self.cells[column].has(Cell::SPACER) && (column == 0 || !self.cells[column - 1].has(Cell::WIDE)) {
            self.cells[column].remove(Cell::SPACER);
        }
        if column > 0
            && column <= columns
            && self.cells[column - 1].has(Cell::WIDE)
            && (column == columns || !self.cells[column].has(Cell::SPACER))
        {
            self.clear_wide(column - 1);
        }
    }

    pub fn clear_wide(&mut self, column: usize) {
        self.clear_zerowidth(column);
        let cell = &mut self.cells[column];
        cell.remove(Cell::WIDE);
        cell.set_character(' ');
    }

    pub fn take_zerowidth(&mut self) -> Combining {
        self.zerowidth.take().map(|combining| *combining).unwrap_or_default()
    }

    pub fn put_zerowidth(&mut self, column: usize, characters: Vec<char>) {
        self.cells[column].insert(Cell::ZEROWIDTH);
        self.zerowidth.get_or_insert_with(Box::default).push((column, characters));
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
    display_offset: usize,
    stamp: u64,
    lines: usize,
    columns: usize,
    pub cursor: Cursor,
    pub saved_cursor: Cursor,
}

impl Grid {
    pub fn new(columns: usize, lines: usize, max_history: usize) -> Self {
        let mut grid = Self {
            rows: (0..lines).map(|_| Row::new(columns, Cell::default())).collect(),
            zero: 0,
            history: 0,
            max_history,
            display_offset: 0,
            stamp: 0,
            lines,
            columns,
            cursor: Cursor::default(),
            saved_cursor: Cursor::default(),
        };
        grid.stamp_all();
        grid
    }

    fn stamp_all(&mut self) {
        for row in &mut self.rows {
            self.stamp += 1;
            row.stamp = self.stamp;
        }
    }

    pub fn stamp(&self, line: i32) -> u64 {
        self.row(line).stamp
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

    pub fn display_offset(&self) -> usize {
        self.display_offset
    }

    pub fn scroll_display(&mut self, scroll: Scroll) {
        self.display_offset = match scroll {
            Scroll::Delta(count) => (self.display_offset as i32 + count).clamp(0, self.history as i32) as usize,
            Scroll::PageUp => (self.display_offset + self.lines).min(self.history),
            Scroll::PageDown => self.display_offset.saturating_sub(self.lines),
            Scroll::Top => self.history,
            Scroll::Bottom => 0,
        };
    }

    pub fn set_max_history(&mut self, max_history: usize) {
        if self.history > max_history {
            self.normalize();
            self.rows.drain(..self.history - max_history);
            self.history = max_history;
        }
        self.display_offset = self.display_offset.min(max_history);
        self.max_history = max_history;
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
        self.stamp += 1;
        let row = &mut self.rows[index];
        row.stamp = self.stamp;
        row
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

    pub fn cells(&self) -> impl Iterator<Item = &Cell> {
        self.rows.iter().flat_map(|row| row.cells.iter())
    }

    pub fn cells_mut(&mut self) -> impl Iterator<Item = &mut Cell> {
        self.rows.iter_mut().flat_map(|row| row.cells.iter_mut())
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
                self.stamp += 1;
                let mut row = Row::new(self.columns, Cell::default());
                row.stamp = self.stamp;
                self.rows.push(row);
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
            if self.display_offset != 0 {
                self.display_offset = (self.display_offset + positions).min(self.max_history);
            }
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
        self.display_offset = 0;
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
            && style.has_default_colors()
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

    pub fn rebuild(&mut self, rows: Vec<Row>, columns: usize, lines: usize, history: usize, display_offset: usize) {
        self.rows = rows;
        self.zero = 0;
        self.columns = columns;
        self.lines = lines;
        self.history = history;
        self.display_offset = display_offset.min(history);
        self.stamp_all();
    }

    pub fn take_rows(&mut self) -> Vec<Row> {
        self.normalize();
        std::mem::take(&mut self.rows)
    }
}
