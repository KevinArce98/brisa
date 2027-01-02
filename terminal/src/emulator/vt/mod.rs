mod grid;
mod parser;
mod resize;
pub mod search;
pub mod selection;

use std::collections::{HashMap, HashSet};
use std::ops::{Range, RangeBounds};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as Base64;
use unicode_segmentation::GraphemeCursor;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use self::grid::{Cell, Charset, Grid, Row, Style, Styles};
use self::parser::{Params, ParamsIter, Parser, Perform};
use self::selection::Selection;
use crate::emulator::{Color, CursorShape, Event, GridSize, Mode, Point, Reply, Rgb, Scroll, Settings, Underline};

const PALETTE_SIZE: usize = 269;
const TITLE_STACK_MAX_DEPTH: usize = 64;
const MAX_TITLE_LENGTH: usize = 4096;
const KEYBOARD_STACK_MAX_DEPTH: usize = 16;
const SUPPORTED_KEYBOARD_FLAGS: u8 =
    Mode::KITTY_DISAMBIGUATE | Mode::KITTY_EVENT_TYPES | Mode::KITTY_ALTERNATE_KEYS | Mode::KITTY_ALL_KEYS | Mode::KITTY_ASSOCIATED_TEXT;
const TAB_INTERVAL: usize = 8;
const FOREGROUND_INDEX: usize = 256;
const CURSOR_INDEX: usize = 258;
const DEVICE_VERSION: u32 = 2600;
// The limit VTE uses. Longer links keep their text and lose the link.
const MAX_LINK_LENGTH: usize = 2083;
const COMMAND_LINES: i32 = 500;
const MAX_CAPABILITY_REQUESTS: usize = 32;
// "Ms" in hexadecimal.
const CLIPBOARD_CAPABILITY: &str = "4D73";
const MIN_STYLE_LIMIT: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Modes(u32);

impl Modes {
    const SHOW_CURSOR: u32 = 1;
    const APP_CURSOR: u32 = 1 << 1;
    const APP_KEYPAD: u32 = 1 << 2;
    const MOUSE_REPORT_CLICK: u32 = 1 << 3;
    const BRACKETED_PASTE: u32 = 1 << 4;
    const SGR_MOUSE: u32 = 1 << 5;
    const MOUSE_MOTION: u32 = 1 << 6;
    const LINE_WRAP: u32 = 1 << 7;
    const LINE_FEED_NEW_LINE: u32 = 1 << 8;
    const ORIGIN: u32 = 1 << 9;
    const INSERT: u32 = 1 << 10;
    const FOCUS_IN_OUT: u32 = 1 << 11;
    const ALT_SCREEN: u32 = 1 << 12;
    const MOUSE_DRAG: u32 = 1 << 13;
    const UTF8_MOUSE: u32 = 1 << 14;
    const ALTERNATE_SCROLL: u32 = 1 << 15;
    const URGENCY_HINTS: u32 = 1 << 16;
    const COLOR_SCHEME_UPDATES: u32 = 1 << 17;
    const SYNCHRONIZED_UPDATE: u32 = 1 << 18;
    const GRAPHEME_CLUSTER: u32 = 1 << 19;
    const MOUSE_MODE: u32 = Self::MOUSE_REPORT_CLICK | Self::MOUSE_DRAG | Self::MOUSE_MOTION;
    const DEFAULT: Modes = Modes(Self::SHOW_CURSOR | Self::LINE_WRAP | Self::ALTERNATE_SCROLL | Self::URGENCY_HINTS);

    fn initial(grapheme_clustering: bool) -> Self {
        let mut modes = Self::DEFAULT;
        if grapheme_clustering {
            modes.insert(Self::GRAPHEME_CLUSTER);
        }
        modes
    }

    fn contains(self, flag: u32) -> bool {
        self.0 & flag == flag
    }

    fn insert(&mut self, flag: u32) {
        self.0 |= flag;
    }

    fn remove(&mut self, flag: u32) {
        self.0 &= !flag;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CursorStyle {
    shape: CursorShape,
    blinking: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Link {
    id: Option<String>,
    uri: String,
}

pub struct Terminal {
    parser: Parser,
    state: State,
}

struct State {
    grid: Grid,
    inactive: Grid,
    styles: Styles,
    style_limit: usize,
    links: Vec<Link>,
    link_ids: HashMap<Link, u32>,
    mode: Modes,
    grapheme_clustering: bool,
    keyboard_flags: u8,
    keyboard_stack: Vec<u8>,
    inactive_keyboard_flags: u8,
    inactive_keyboard_stack: Vec<u8>,
    modify_other_keys: u8,
    region_start: i32,
    region_end: i32,
    tabs: Vec<bool>,
    active_charset: usize,
    cursor_style: Option<CursorStyle>,
    default_cursor_style: CursorStyle,
    title: Option<String>,
    title_stack: Vec<Option<String>>,
    palette: Vec<Option<Rgb>>,
    preceding_char: Option<char>,
    clipboard_read: bool,
    clipboard_write: bool,
    dark: bool,
    selection: Option<Selection>,
    events: Vec<Event>,
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let digits = text.as_bytes();
    if digits.is_empty() || !digits.len().is_multiple_of(2) {
        return None;
    }
    digits.chunks(2).map(|pair| Some((char::from(pair[0]).to_digit(16)? * 16 + char::from(pair[1]).to_digit(16)?) as u8)).collect()
}

fn to_hex(text: &str) -> String {
    text.bytes().map(|byte| format!("{byte:02X}")).collect()
}

// What programs look for before using a feature. An empty value is a flag.
fn capability(name: &[u8]) -> Option<&'static str> {
    Some(match name {
        b"TN" => "xterm-256color",
        b"Co" => "256",
        b"RGB" => "8/8/8",
        b"Tc" | b"Su" => "",
        b"Smulx" => "\x1b[4:%p1%dm",
        b"Setulc" => "\x1b[58:2::%p1%{65536}%/%d:%p1%{256}%/%{255}%&%d:%p1%{255}%&%dm",
        b"Ms" => "\x1b]52;%p1%s;%p2%s\x07",
        _ => return None,
    })
}

fn initial_tabs(columns: usize) -> Vec<bool> {
    (0..columns).map(|column| column % TAB_INTERVAL == 0).collect()
}

impl Terminal {
    pub fn new(settings: &Settings, size: GridSize) -> Self {
        let state = State {
            grid: Grid::new(size.columns, size.lines, settings.scrollback),
            inactive: Grid::new(size.columns, size.lines, 0),
            styles: Styles::new(),
            style_limit: MIN_STYLE_LIMIT,
            links: vec![Link { id: None, uri: String::new() }],
            link_ids: HashMap::new(),
            mode: Modes::initial(settings.grapheme_clustering),
            grapheme_clustering: settings.grapheme_clustering,
            keyboard_flags: 0,
            keyboard_stack: Vec::new(),
            inactive_keyboard_flags: 0,
            inactive_keyboard_stack: Vec::new(),
            modify_other_keys: 0,
            region_start: 0,
            region_end: size.lines as i32,
            tabs: initial_tabs(size.columns),
            active_charset: 0,
            cursor_style: None,
            default_cursor_style: CursorStyle { shape: settings.cursor_shape, blinking: settings.cursor_blinks },
            title: None,
            title_stack: Vec::new(),
            palette: vec![None; PALETTE_SIZE],
            preceding_char: None,
            clipboard_read: settings.clipboard_read,
            clipboard_write: settings.clipboard_write,
            dark: true,
            selection: None,
            events: Vec::new(),
        };
        Self { parser: Parser::default(), state }
    }

    pub fn advance(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.state, bytes);
    }

    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.state.events)
    }

    pub fn resize(&mut self, size: GridSize) {
        self.state.resize(size.columns, size.lines);
    }

    pub fn columns(&self) -> usize {
        self.state.grid.columns()
    }

    pub fn screen_lines(&self) -> usize {
        self.state.grid.lines()
    }

    pub fn topmost_line(&self) -> i32 {
        self.state.grid.topmost_line()
    }

    pub fn bottommost_line(&self) -> i32 {
        self.state.grid.lines() as i32 - 1
    }

    pub fn cursor_point(&self) -> Point {
        let cursor = self.state.grid.cursor;
        Point::new(cursor.line as i32, cursor.column)
    }

    fn effective_cursor_style(&self) -> CursorStyle {
        self.state.cursor_style.unwrap_or(self.state.default_cursor_style)
    }

    pub fn cursor_shape(&self) -> CursorShape {
        if self.state.mode.contains(Modes::SHOW_CURSOR) { self.effective_cursor_style().shape } else { CursorShape::Hidden }
    }

    pub fn cursor_blinking(&self) -> bool {
        self.effective_cursor_style().blinking
    }

    pub fn mode(&self) -> Mode {
        let mode = self.state.mode;
        Mode {
            alt_screen: mode.contains(Modes::ALT_SCREEN),
            app_cursor: mode.contains(Modes::APP_CURSOR),
            alternate_scroll: mode.contains(Modes::ALTERNATE_SCROLL),
            bracketed_paste: mode.contains(Modes::BRACKETED_PASTE),
            focus_reports: mode.contains(Modes::FOCUS_IN_OUT),
            mouse_clicks: mode.contains(Modes::MOUSE_REPORT_CLICK),
            mouse_drag: mode.contains(Modes::MOUSE_DRAG),
            mouse_motion: mode.contains(Modes::MOUSE_MOTION),
            sgr_mouse: mode.contains(Modes::SGR_MOUSE),
            utf8_mouse: mode.contains(Modes::UTF8_MOUSE),
            synchronized: mode.contains(Modes::SYNCHRONIZED_UPDATE),
            kitty_flags: self.state.keyboard_flags,
            modify_other_keys: self.state.modify_other_keys,
        }
    }

    pub fn palette(&self, index: usize) -> Option<Rgb> {
        self.state.palette.get(index).copied().flatten()
    }

    pub fn wraps(&self, line: i32) -> bool {
        let grid = &self.state.grid;
        grid.cell(line, grid.columns() - 1).has(Cell::WRAPLINE)
    }

    pub fn is_tab_stop(&self, column: usize) -> bool {
        self.state.tabs[column]
    }

    pub fn cell(&self, point: Point) -> CellRef<'_> {
        let row = self.state.grid.row(point.line);
        let cell = row.cells[point.column];
        CellRef { row, column: point.column, cell, style: self.state.styles.get(cell.style), links: &self.state.links }
    }

    pub fn display_offset(&self) -> usize {
        self.state.grid.display_offset()
    }

    pub fn selection(&self) -> Option<&Selection> {
        self.state.selection.as_ref()
    }

    pub fn selection_mut(&mut self) -> Option<&mut Selection> {
        self.state.selection.as_mut()
    }

    pub fn set_selection(&mut self, selection: Option<Selection>) {
        self.state.selection = selection;
    }

    pub fn line_stamp(&self, line: i32) -> u64 {
        self.state.grid.stamp(line)
    }

    pub fn scroll_display(&mut self, scroll: Scroll) {
        self.state.grid.scroll_display(scroll);
    }

    pub fn scroll_to_point(&mut self, point: Point) {
        let display_offset = self.display_offset() as i32;
        let screen_lines = self.screen_lines() as i32;
        if point.line < -display_offset {
            self.scroll_display(Scroll::Delta(-(point.line + display_offset)));
        } else if point.line >= screen_lines - display_offset {
            self.scroll_display(Scroll::Delta(-(point.line + display_offset - screen_lines + 1)));
        }
    }

    pub fn rendered_cursor_point(&self) -> Point {
        let mut point = self.cursor_point();
        if point.column > 0 && self.state.grid.cell(point.line, point.column).has(Cell::SPACER) {
            point.column -= 1;
        }
        point
    }

    pub fn set_color_scheme(&mut self, dark: bool) {
        if self.state.dark == dark {
            return;
        }
        self.state.dark = dark;
        if self.state.mode.contains(Modes::COLOR_SCHEME_UPDATES) {
            self.state.report_color_scheme();
        }
    }

    pub fn configure(&mut self, settings: &Settings) {
        let state = &mut self.state;
        state.default_cursor_style = CursorStyle { shape: settings.cursor_shape, blinking: settings.cursor_blinks };
        state.clipboard_read = settings.clipboard_read;
        state.clipboard_write = settings.clipboard_write;
        state.grapheme_clustering = settings.grapheme_clustering;
        let title = state.title.clone();
        state.send(match title {
            Some(title) => Event::Title(title),
            None => Event::ResetTitle,
        });
        if state.mode.contains(Modes::ALT_SCREEN) {
            state.inactive.set_max_history(settings.scrollback);
        } else {
            state.grid.set_max_history(settings.scrollback);
        }
    }

    pub fn reset_cursor_style(&mut self) {
        self.state.set_cursor_style(None);
    }

    pub fn clear_scrollback(&mut self) {
        self.state.clear_screen(3);
    }

    fn primary_grid(&self) -> &Grid {
        if self.state.mode.contains(Modes::ALT_SCREEN) { &self.state.inactive } else { &self.state.grid }
    }

    pub fn primary_topmost_line(&self) -> i32 {
        self.primary_grid().topmost_line()
    }

    pub fn primary_wraps(&self, line: i32) -> bool {
        let grid = self.primary_grid();
        grid.cell(line, grid.columns() - 1).has(Cell::WRAPLINE)
    }

    pub fn primary_cell(&self, point: Point) -> CellRef<'_> {
        let row = self.primary_grid().row(point.line);
        let cell = row.cells[point.column];
        CellRef { row, column: point.column, cell, style: self.state.styles.get(cell.style), links: &self.state.links }
    }
}

#[derive(Clone, Copy)]
pub struct CellRef<'a> {
    row: &'a Row,
    column: usize,
    cell: Cell,
    style: &'a Style,
    links: &'a [Link],
}

impl<'a> CellRef<'a> {
    pub fn character(&self) -> char {
        self.cell.character()
    }

    pub fn zerowidth(&self) -> &'a [char] {
        self.row.zerowidth(self.column)
    }

    pub fn foreground(&self) -> Color {
        self.style.foreground()
    }

    pub fn background(&self) -> Color {
        self.style.background()
    }

    pub fn underline_color(&self) -> Option<Color> {
        self.style.underline_color()
    }

    pub fn hyperlink(&self) -> Option<&'a str> {
        (self.style.hyperlink != 0).then(|| self.links[self.style.hyperlink as usize].uri.as_str())
    }

    pub fn hyperlink_id(&self) -> u32 {
        self.style.hyperlink
    }

    pub fn wraps(&self) -> bool {
        self.cell.has(Cell::WRAPLINE)
    }

    pub fn is_wide(&self) -> bool {
        self.cell.has(Cell::WIDE)
    }

    pub fn is_spacer(&self) -> bool {
        self.cell.has(Cell::SPACER | Cell::LEADING_SPACER)
    }

    pub fn is_trailing_spacer(&self) -> bool {
        self.cell.has(Cell::SPACER)
    }

    pub fn is_leading_spacer(&self) -> bool {
        self.cell.has(Cell::LEADING_SPACER)
    }

    pub fn bold(&self) -> bool {
        self.style.has(Style::BOLD)
    }

    pub fn italic(&self) -> bool {
        self.style.has(Style::ITALIC)
    }

    pub fn dim(&self) -> bool {
        self.style.has(Style::DIM)
    }

    pub fn inverse(&self) -> bool {
        self.style.has(Style::INVERSE)
    }

    pub fn hidden(&self) -> bool {
        self.style.has(Style::HIDDEN)
    }

    pub fn underline(&self) -> Underline {
        [
            (Style::DOUBLE_UNDERLINE, Underline::Double),
            (Style::UNDERCURL, Underline::Curly),
            (Style::DOTTED_UNDERLINE, Underline::Dotted),
            (Style::DASHED_UNDERLINE, Underline::Dashed),
            (Style::UNDERLINE, Underline::Single),
        ]
        .into_iter()
        .find(|(flag, _)| self.style.has(*flag))
        .map_or(Underline::None, |(_, underline)| underline)
    }

    pub fn strikeout(&self) -> bool {
        self.style.has(Style::STRIKEOUT)
    }
}

struct Arguments<'a> {
    iter: ParamsIter<'a>,
}

impl<'a> Arguments<'a> {
    fn next_or(&mut self, default: u16) -> u16 {
        match self.iter.next() {
            Some(&[value, ..]) if value != 0 => value,
            _ => default,
        }
    }

    fn next_raw(&mut self) -> Option<&'a [u16]> {
        self.iter.next()
    }
}

fn parse_sgr_color(values: &mut dyn Iterator<Item = u16>) -> Option<Color> {
    match values.next() {
        Some(2) => {
            let red = u8::try_from(values.next()?).ok()?;
            let green = u8::try_from(values.next()?).ok()?;
            let blue = u8::try_from(values.next()?).ok()?;
            Some(Color::Rgb(Rgb { r: red, g: green, b: blue }))
        }
        Some(5) => Some(Color::Indexed(u8::try_from(values.next()?).ok()? as usize)),
        _ => None,
    }
}

fn colon_color(values: &[u16]) -> Option<Color> {
    let start = if values.len() > 4 { 2 } else { 1 };
    let mut iter = std::iter::once(values[0]).chain(values[start.min(values.len())..].iter().copied());
    parse_sgr_color(&mut iter)
}

const SGR_FOREGROUND: u32 = 1 << 24;
const SGR_BACKGROUND: u32 = 2 << 24;
const SGR_UNDERLINE_COLOR: u32 = 3 << 24;
const SGR_UNDERLINE_STYLE: u32 = 4 << 24;
const SGR_TARGET: u32 = 7 << 24;
const SGR_RGB: u32 = 8 << 24;
const SGR_VALUE: u32 = 0xff_ffff;

fn sgr_color_target(code: u16) -> u32 {
    match code {
        38 => SGR_FOREGROUND,
        48 => SGR_BACKGROUND,
        _ => SGR_UNDERLINE_COLOR,
    }
}

fn sgr_color_operation(target: u32, color: Color) -> u32 {
    match color {
        Color::Indexed(index) => target | index as u32,
        Color::Rgb(Rgb { r, g, b }) => target | SGR_RGB | (r as u32) << 16 | (g as u32) << 8 | b as u32,
    }
}

fn sgr_operation_color(operation: u32) -> Color {
    let value = operation & SGR_VALUE;
    if operation & SGR_RGB != 0 {
        Color::Rgb(Rgb { r: (value >> 16) as u8, g: (value >> 8) as u8, b: value as u8 })
    } else {
        Color::Indexed(value as usize)
    }
}

const SGR_CODES: u128 = {
    let mut codes = 0u128;
    let mut code = 0;
    while code < 128 {
        if matches!(code, 0..=4 | 7..=9 | 21..=24 | 27..=29 | 30..=37 | 39 | 40..=47 | 49 | 59 | 90..=97 | 100..=107) {
            codes |= 1 << code;
        }
        code += 1;
    }
    codes
};

fn is_sgr_code(code: u16) -> bool {
    code < 128 && SGR_CODES >> code & 1 != 0
}

fn apply_sgr_code(style: &mut Style, code: u16) {
    match code {
        0 => style.reset(),
        1 => style.flags |= Style::BOLD,
        2 => style.flags |= Style::DIM,
        3 => style.flags |= Style::ITALIC,
        4 => style.flags = (style.flags & !Style::ALL_UNDERLINES) | Style::UNDERLINE,
        7 => style.flags |= Style::INVERSE,
        8 => style.flags |= Style::HIDDEN,
        9 => style.flags |= Style::STRIKEOUT,
        21 => style.flags &= !Style::BOLD,
        22 => style.flags &= !(Style::BOLD | Style::DIM),
        23 => style.flags &= !Style::ITALIC,
        24 => style.flags &= !Style::ALL_UNDERLINES,
        27 => style.flags &= !Style::INVERSE,
        28 => style.flags &= !Style::HIDDEN,
        29 => style.flags &= !Style::STRIKEOUT,
        30..=37 => style.set_foreground(Color::Indexed((code - 30) as usize)),
        39 => style.set_foreground(grid::DEFAULT_FOREGROUND),
        40..=47 => style.set_background(Color::Indexed((code - 40) as usize)),
        49 => style.set_background(grid::DEFAULT_BACKGROUND),
        59 => style.set_underline_color(None),
        90..=97 => style.set_foreground(Color::Indexed((code - 90 + 8) as usize)),
        100..=107 => style.set_background(Color::Indexed((code - 100 + 8) as usize)),
        _ => {}
    }
}

fn apply_sgr_operation(style: &mut Style, operation: u32) {
    match operation & SGR_TARGET {
        SGR_FOREGROUND => style.set_foreground(sgr_operation_color(operation)),
        SGR_BACKGROUND => style.set_background(sgr_operation_color(operation)),
        SGR_UNDERLINE_COLOR => style.set_underline_color(Some(sgr_operation_color(operation))),
        SGR_UNDERLINE_STYLE => {
            let underline = match operation & SGR_VALUE {
                0 => 0,
                2 => Style::DOUBLE_UNDERLINE,
                3 => Style::UNDERCURL,
                4 => Style::DOTTED_UNDERLINE,
                5 => Style::DASHED_UNDERLINE,
                _ => Style::UNDERLINE,
            };
            style.flags = (style.flags & !Style::ALL_UNDERLINES) | underline;
        }
        _ => apply_sgr_code(style, (operation & SGR_VALUE) as u16),
    }
}

fn parse_number(input: &[u8]) -> Option<u8> {
    if input.is_empty() {
        return None;
    }
    let mut number: u8 = 0;
    for byte in input {
        let digit = (*byte as char).to_digit(10)?;
        number = number.checked_mul(10)?.checked_add(digit as u8)?;
    }
    Some(number)
}

fn parse_rgb(color: &[u8]) -> Option<Rgb> {
    let text = std::str::from_utf8(color).ok()?;
    let parts: Vec<&str> = text.split('/').collect();
    if parts.len() != 3 {
        return None;
    }
    let scale = |input: &str| {
        if input.len() > 4 {
            return None;
        }
        let max = 16u32.pow(input.len() as u32) - 1;
        let value = u32::from_str_radix(input, 16).ok()?;
        Some((255 * value / max) as u8)
    };
    Some(Rgb { r: scale(parts[0])?, g: scale(parts[1])?, b: scale(parts[2])? })
}

fn parse_legacy_color(color: &[u8]) -> Option<Rgb> {
    let length = color.len() / 3;
    let component = |slice: &[u8]| {
        if slice.len() > 4 {
            return None;
        }
        let value = usize::from_str_radix(std::str::from_utf8(slice).ok()?, 16).ok()? << 4;
        Some((value >> (4 * slice.len().saturating_sub(1))) as u8)
    };
    Some(Rgb { r: component(&color[0..length])?, g: component(&color[length..length * 2])?, b: component(&color[length * 2..])? })
}

fn parse_color(color: &[u8]) -> Option<Rgb> {
    if color.first() == Some(&b'#') {
        parse_legacy_color(&color[1..])
    } else if color.len() >= 4 && &color[..4] == b"rgb:" {
        parse_rgb(&color[4..])
    } else {
        None
    }
}

impl State {
    fn lines(&self) -> usize {
        self.grid.lines()
    }

    fn columns(&self) -> usize {
        self.grid.columns()
    }

    fn send(&mut self, event: Event) {
        self.events.push(event);
    }

    fn reply(&mut self, text: String) {
        self.events.push(Event::PtyWrite(text));
    }

    fn update_template(&mut self) {
        let id = self.styles.intern(self.grid.cursor.template.style);
        self.set_template(id);
    }

    fn set_template(&mut self, id: u32) {
        let template = &mut self.grid.cursor.template;
        template.id = id;
        template.style = *self.styles.get(id);
        template.blank = self.styles.blank(id);
        if self.styles.len() > self.style_limit {
            self.compact_styles();
        }
    }

    #[cold]
    #[inline(never)]
    fn compact_styles(&mut self) {
        let mut used = vec![false; self.styles.len()];
        used[0] = true;
        for grid in [&self.grid, &self.inactive] {
            for cursor in [&grid.cursor, &grid.saved_cursor] {
                used[cursor.template.id as usize] = true;
                used[cursor.template.blank as usize] = true;
            }
            for cell in grid.cells() {
                used[cell.style as usize] = true;
            }
        }
        let mut links_used = vec![false; self.links.len()];
        links_used[0] = true;
        for id in 0..used.len() {
            if used[id] {
                used[self.styles.blank(id as u32) as usize] = true;
                links_used[self.styles.get(id as u32).hyperlink as usize] = true;
            }
        }
        let mut link_remap = Vec::new();
        if links_used.contains(&false) {
            link_remap = vec![0; self.links.len()];
            let mut links = Vec::new();
            for (old, link) in std::mem::take(&mut self.links).into_iter().enumerate() {
                if links_used[old] {
                    link_remap[old] = links.len() as u32;
                    links.push(link);
                }
            }
            self.link_ids = links.iter().enumerate().skip(1).map(|(id, link)| (link.clone(), id as u32)).collect();
            self.links = links;
        }
        let remap = self.styles.retain(&used, (!link_remap.is_empty()).then_some(link_remap.as_slice()));
        for grid in [&mut self.grid, &mut self.inactive] {
            for cursor in [&mut grid.cursor, &mut grid.saved_cursor] {
                cursor.template.id = remap[cursor.template.id as usize];
                cursor.template.blank = remap[cursor.template.blank as usize];
                cursor.template.style = *self.styles.get(cursor.template.id);
            }
            for cell in grid.cells_mut() {
                cell.style = remap[cell.style as usize];
            }
        }
        self.style_limit = (self.styles.len() * 2).max(MIN_STYLE_LIMIT);
    }

    fn extend_grapheme(&mut self, character: char) -> bool {
        let cursor = self.grid.cursor;
        if cursor.column == 0 && !cursor.input_needs_wrap {
            return false;
        }
        let line = cursor.line as i32;
        let mut column = if cursor.input_needs_wrap { cursor.column } else { cursor.column - 1 };
        if self.grid.cell(line, column).has(Cell::SPACER) {
            let Some(base) = column.checked_sub(1) else { return false };
            column = base;
        }
        let cell = self.grid.cell(line, column);
        let row = self.grid.row(line);
        let mut cluster = String::from(cell.character());
        cluster.extend(row.zerowidth(column));
        if cluster == " " {
            return false;
        }
        let joined = cluster.len();
        cluster.push(character);
        if GraphemeCursor::new(joined, cluster.len(), true).is_boundary(&cluster, 0).unwrap_or(true) {
            return false;
        }
        let columns = self.columns();
        let widens = !cell.has(Cell::WIDE) && cluster.width() > 1 && !cursor.input_needs_wrap && column + 1 == cursor.column;
        self.grid.row_mut(line).push_zerowidth(column, character);
        if widens {
            self.write_at_cursor(' ', Cell::SPACER);
            self.grid.cell_mut(line, column).insert(Cell::WIDE);
            if cursor.column + 1 < columns {
                self.grid.cursor.column += 1;
            } else {
                self.grid.cursor.input_needs_wrap = true;
            }
        }
        true
    }

    fn input(&mut self, character: char) {
        if self.mode.contains(Modes::GRAPHEME_CLUSTER) && self.extend_grapheme(character) {
            return;
        }
        let Some(width) = character.width() else { return };
        let columns = self.columns();
        if width == 0 {
            let cursor = self.grid.cursor;
            let mut column = cursor.column;
            if !cursor.input_needs_wrap {
                column = column.saturating_sub(1);
            }
            let line = cursor.line as i32;
            if self.grid.cell(line, column).has(Cell::SPACER) {
                column = column.saturating_sub(1);
            }
            self.grid.row_mut(line).push_zerowidth(column, character);
            return;
        }
        if self.grid.cursor.input_needs_wrap {
            self.wrapline();
        }
        if self.mode.contains(Modes::INSERT) && self.grid.cursor.column + width < columns {
            let cursor = self.grid.cursor;
            let row = self.grid.row_mut(cursor.line as i32);
            for column in (cursor.column..columns - width).rev() {
                row.swap(column + width, column);
            }
            for column in cursor.column..cursor.column + width {
                row.set(column, Cell::default());
            }
            row.repair_wide_boundary(cursor.column);
            row.repair_wide_boundary(cursor.column + width);
            row.repair_wide_boundary(columns);
        }
        if width == 1 {
            self.write_at_cursor(character, 0);
        } else {
            if self.grid.cursor.column + 1 >= columns {
                if self.mode.contains(Modes::LINE_WRAP) {
                    self.write_at_cursor(' ', Cell::LEADING_SPACER);
                    self.wrapline();
                } else {
                    self.grid.cursor.input_needs_wrap = true;
                    return;
                }
            }
            self.write_at_cursor(character, Cell::WIDE);
            self.grid.cursor.column += 1;
            self.write_at_cursor(' ', Cell::SPACER);
        }
        if self.grid.cursor.column + 1 < columns {
            self.grid.cursor.column += 1;
        } else {
            self.grid.cursor.input_needs_wrap = true;
        }
    }

    fn write_at_cursor(&mut self, character: char, flags: u32) {
        let cursor = &self.grid.cursor;
        let character = cursor.charsets[self.active_charset].map(character);
        let style = cursor.template.id;
        let line = cursor.line as i32;
        let column = cursor.column;
        let current = self.grid.cell(line, column);
        if current.has(Cell::WIDE | Cell::SPACER) {
            let last = self.columns() - 1;
            if current.has(Cell::WIDE) && column < last {
                self.grid.cell_mut(line, column + 1).remove(Cell::SPACER);
            } else if column > 0 {
                self.grid.row_mut(line).clear_wide(column - 1);
            }
            if column <= 1 && line != self.grid.topmost_line() {
                self.grid.cell_mut(line - 1, last).remove(Cell::LEADING_SPACER);
            }
        }
        self.grid.row_mut(line).set(column, Cell::new(character, style, flags));
    }

    fn write_ascii(&mut self, text: &[u8]) {
        let columns = self.columns();
        let mut remaining = text;
        let style = self.grid.cursor.template.id;
        while !remaining.is_empty() {
            if self.grid.cursor.input_needs_wrap {
                self.wrapline();
            }
            let line = self.grid.cursor.line as i32;
            let column = self.grid.cursor.column;
            let count = (columns - column).min(remaining.len());
            let row = self.grid.row_mut(line);
            let mut written = 0;
            for (cell, &byte) in row.cells[column..column + count].iter_mut().zip(remaining) {
                if cell.has(Cell::WIDE | Cell::SPACER | Cell::ZEROWIDTH) {
                    break;
                }
                *cell = Cell::ascii(byte, style);
                written += 1;
            }
            let end = column + written;
            remaining = &remaining[written..];
            if written < count {
                self.grid.cursor.column = end;
                let (chunk, rest) = remaining.split_at(count - written);
                remaining = rest;
                for &byte in chunk {
                    self.input(byte as char);
                }
                continue;
            }
            if end < columns {
                self.grid.cursor.column = end;
            } else {
                self.grid.cursor.column = columns - 1;
                self.grid.cursor.input_needs_wrap = true;
            }
        }
    }

    fn wrapline(&mut self) {
        if !self.mode.contains(Modes::LINE_WRAP) {
            return;
        }
        let cursor = self.grid.cursor;
        self.grid.cell_mut(cursor.line as i32, cursor.column).insert(Cell::WRAPLINE);
        if cursor.line as i32 + 1 >= self.region_end {
            self.linefeed();
        } else {
            self.grid.cursor.line += 1;
        }
        self.grid.cursor.column = 0;
        self.grid.cursor.input_needs_wrap = false;
    }

    fn linefeed(&mut self) {
        let next = self.grid.cursor.line as i32 + 1;
        if next == self.region_end {
            self.scroll_up(1);
        } else if next < self.lines() as i32 {
            self.grid.cursor.line += 1;
        }
    }

    fn carriage_return(&mut self) {
        self.grid.cursor.column = 0;
        self.grid.cursor.input_needs_wrap = false;
    }

    fn backspace(&mut self) {
        if self.grid.cursor.column > 0 {
            self.grid.cursor.column -= 1;
            self.grid.cursor.input_needs_wrap = false;
        }
    }

    fn put_tab(&mut self, mut count: u16) {
        if self.grid.cursor.input_needs_wrap {
            self.wrapline();
            return;
        }
        let columns = self.columns();
        while self.grid.cursor.column < columns && count != 0 {
            count -= 1;
            let cursor = self.grid.cursor;
            let tab = cursor.charsets[self.active_charset].map('\t');
            let cell = self.grid.cell_mut(cursor.line as i32, cursor.column);
            if cell.character() == ' ' {
                cell.set_character(tab);
            }
            loop {
                if self.grid.cursor.column + 1 == columns {
                    break;
                }
                self.grid.cursor.column += 1;
                if self.tabs[self.grid.cursor.column] {
                    break;
                }
            }
        }
    }

    fn scroll_up(&mut self, lines: usize) {
        self.scroll_up_relative(self.region_start, lines);
    }

    fn scroll_down(&mut self, lines: usize) {
        self.scroll_down_relative(self.region_start, lines);
    }

    fn rotate_selection(&mut self, region: Range<i32>, delta: i32) {
        let (bottommost_line, last_column) = (self.lines() as i32 - 1, self.columns() - 1);
        self.selection = self.selection.take().and_then(|selection| selection.rotate_within(bottommost_line, last_column, &region, delta));
    }

    fn drop_selection_on(&mut self, lines: impl RangeBounds<i32>) {
        self.selection = self.selection.take().filter(|selection| !selection.intersects_range(lines));
    }

    fn scroll_up_relative(&mut self, origin: i32, lines: usize) {
        let lines = lines.min((self.region_end - self.region_start) as usize);
        self.rotate_selection(origin..self.region_end, lines as i32);
        self.grid.scroll_up(origin..self.region_end, lines);
    }

    fn scroll_down_relative(&mut self, origin: i32, lines: usize) {
        let lines = lines.min((self.region_end - self.region_start) as usize).min((self.region_end - origin) as usize);
        self.rotate_selection(origin..self.region_end, -(lines as i32));
        self.grid.scroll_down(origin..self.region_end, lines);
    }

    fn goto(&mut self, line: i32, column: usize) {
        let (offset, max) =
            if self.mode.contains(Modes::ORIGIN) { (self.region_start, self.region_end - 1) } else { (0, self.lines() as i32 - 1) };
        self.grid.cursor.line = (line + offset).min(max).max(0) as usize;
        self.grid.cursor.column = column.min(self.columns() - 1);
        self.grid.cursor.input_needs_wrap = false;
    }

    fn cursor_line(&self) -> i32 {
        self.grid.cursor.line as i32
    }

    fn move_vertically(&mut self, delta: i32, column: usize) {
        let line = self.cursor_line();
        let top = if line >= self.region_start { self.region_start } else { 0 };
        let bottom = if line < self.region_end { self.region_end - 1 } else { self.lines() as i32 - 1 };
        self.grid.cursor.line = (line + delta).clamp(top, bottom) as usize;
        self.grid.cursor.column = column.min(self.columns() - 1);
        self.grid.cursor.input_needs_wrap = false;
    }

    fn set_column(&mut self, column: usize) {
        self.grid.cursor.column = column.min(self.columns() - 1);
        self.grid.cursor.input_needs_wrap = false;
    }

    fn move_forward(&mut self, columns: usize) {
        self.grid.cursor.column = (self.grid.cursor.column + columns).min(self.columns() - 1);
        self.grid.cursor.input_needs_wrap = false;
    }

    fn move_backward(&mut self, columns: usize) {
        self.grid.cursor.column = self.grid.cursor.column.saturating_sub(columns);
        self.grid.cursor.input_needs_wrap = false;
    }

    fn move_forward_tabs(&mut self, count: u16) {
        let columns = self.columns();
        for _ in 0..count {
            let mut column = self.grid.cursor.column;
            if column == columns - 1 {
                break;
            }
            for candidate in column + 1..columns {
                column = candidate;
                if self.tabs[column] {
                    break;
                }
            }
            self.grid.cursor.column = column;
        }
    }

    fn move_backward_tabs(&mut self, count: u16) {
        for _ in 0..count {
            let mut column = self.grid.cursor.column;
            if column == 0 {
                break;
            }
            for candidate in (0..column).rev() {
                if self.tabs[candidate] {
                    column = candidate;
                    break;
                }
            }
            self.grid.cursor.column = column;
        }
    }

    fn insert_blank(&mut self, count: usize) {
        let cursor = self.grid.cursor;
        let columns = self.columns();
        let count = count.min(columns - cursor.column);
        let source = cursor.column;
        let destination = source + count;
        let blank = self.grid.blank();
        let row = self.grid.row_mut(cursor.line as i32);
        for offset in (0..columns - destination).rev() {
            row.swap(destination + offset, source + offset);
        }
        for column in source..destination {
            row.set(column, blank);
        }
        row.repair_wide_boundary(source);
        row.repair_wide_boundary(destination);
        row.repair_wide_boundary(columns);
    }

    fn delete_chars(&mut self, count: usize) {
        let cursor = self.grid.cursor;
        let columns = self.columns();
        let start = cursor.column;
        let count = count.min(columns - start);
        let end = start + count;
        let blank = self.grid.blank();
        let row = self.grid.row_mut(cursor.line as i32);
        for offset in 0..columns - end {
            row.swap(start + offset, end + offset);
        }
        for column in columns - count..columns {
            row.set(column, blank);
        }
        row.repair_wide_boundary(start);
        if count < columns {
            row.cells[columns - 1 - count].remove(Cell::LEADING_SPACER);
        }
    }

    fn erase_chars(&mut self, count: usize) {
        let cursor = self.grid.cursor;
        let end = (cursor.column + count).min(self.columns());
        let blank = self.grid.blank();
        let row = self.grid.row_mut(cursor.line as i32);
        for column in cursor.column..end {
            row.set(column, blank);
        }
        row.repair_wide_boundary(cursor.column);
        row.repair_wide_boundary(end);
    }

    fn clear_line(&mut self, mode: u16) {
        let cursor = self.grid.cursor;
        let columns = self.columns();
        let (left, right) = match mode {
            0 if cursor.input_needs_wrap => return,
            0 => (cursor.column, columns),
            1 => (0, cursor.column + 1),
            2 => (0, columns),
            _ => return,
        };
        let blank = self.grid.blank();
        let row = self.grid.row_mut(cursor.line as i32);
        for column in left..right {
            row.set(column, blank);
        }
        let line = cursor.line as i32;
        self.drop_selection_on(line..=line);
    }

    fn clear_screen(&mut self, mode: u16) {
        let cursor = self.grid.cursor;
        let blank = self.grid.blank();
        let lines = self.lines() as i32;
        match mode {
            1 => {
                if cursor.line > 0 {
                    self.grid.reset_rows(0..cursor.line as i32);
                }
                let end = (cursor.column + 1).min(self.columns());
                let row = self.grid.row_mut(cursor.line as i32);
                for column in 0..end {
                    row.set(column, blank);
                }
                self.drop_selection_on(0..=cursor.line as i32);
            }
            0 => {
                let columns = self.columns();
                let row = self.grid.row_mut(cursor.line as i32);
                for column in cursor.column..columns {
                    row.set(column, blank);
                }
                if (cursor.line as i32) < lines - 1 {
                    self.grid.reset_rows(cursor.line as i32 + 1..lines);
                }
                self.drop_selection_on(cursor.line as i32..lines);
            }
            2 => {
                if self.mode.contains(Modes::ALT_SCREEN) {
                    self.grid.reset_rows(0..lines);
                } else {
                    self.grid.clear_viewport(&self.styles);
                }
                self.selection = None;
            }
            3 if self.grid.history() > 0 => {
                self.grid.clear_history();
                self.drop_selection_on(..0);
            }
            _ => {}
        }
    }

    fn decaln(&mut self) {
        let columns = self.columns();
        for line in 0..self.lines() as i32 {
            let row = self.grid.row_mut(line);
            for column in 0..columns {
                row.set(column, Cell::new('E', 0, 0));
            }
        }
    }

    fn reverse_index(&mut self) {
        if self.cursor_line() == self.region_start {
            self.scroll_down(1);
        } else {
            self.grid.cursor.line = self.grid.cursor.line.saturating_sub(1);
        }
    }

    fn set_scrolling_region(&mut self, top: usize, bottom: Option<usize>) {
        let lines = self.lines();
        let bottom = bottom.unwrap_or(lines).min(lines);
        if top >= bottom {
            return;
        }
        self.region_start = top as i32 - 1;
        self.region_end = bottom as i32;
        self.goto(0, 0);
    }

    fn deccolm(&mut self) {
        self.set_scrolling_region(1, None);
        let lines = self.lines() as i32;
        self.grid.reset_rows(0..lines);
    }

    fn swap_alt(&mut self) {
        if !self.mode.contains(Modes::ALT_SCREEN) {
            self.inactive.cursor = self.grid.cursor;
            self.grid.saved_cursor = self.grid.cursor;
            let lines = self.inactive.lines() as i32;
            self.inactive.reset_rows(0..lines);
        }
        std::mem::swap(&mut self.keyboard_stack, &mut self.inactive_keyboard_stack);
        std::mem::swap(&mut self.keyboard_flags, &mut self.inactive_keyboard_flags);
        std::mem::swap(&mut self.grid, &mut self.inactive);
        self.mode.0 ^= Modes::ALT_SCREEN;
        self.selection = None;
    }

    fn reset_state(&mut self) {
        if self.mode.contains(Modes::ALT_SCREEN) {
            std::mem::swap(&mut self.grid, &mut self.inactive);
        }
        self.active_charset = 0;
        self.cursor_style = None;
        self.grid.reset();
        self.inactive.reset();
        self.region_start = 0;
        self.region_end = self.lines() as i32;
        self.tabs = initial_tabs(self.columns());
        self.title_stack = Vec::new();
        self.selection = None;
        self.keyboard_stack = Vec::new();
        self.inactive_keyboard_stack = Vec::new();
        self.mode = Modes::initial(self.grapheme_clustering);
        self.keyboard_flags = 0;
        self.inactive_keyboard_flags = 0;
        self.modify_other_keys = 0;
        self.palette.fill(None);
        self.send(Event::CursorBlinkingChange);
        self.set_title(None);
    }

    fn set_title(&mut self, mut title: Option<String>) {
        if let Some(text) = title.as_mut()
            && text.len() > MAX_TITLE_LENGTH
        {
            let mut end = MAX_TITLE_LENGTH;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.truncate(end);
        }
        self.title.clone_from(&title);
        self.send(match title {
            Some(title) => Event::Title(title),
            None => Event::ResetTitle,
        });
    }

    fn set_cursor_style(&mut self, style: Option<CursorStyle>) {
        self.cursor_style = style;
        self.send(Event::CursorBlinkingChange);
    }

    fn cursor_style_mut(&mut self) -> &mut CursorStyle {
        let default = self.default_cursor_style;
        self.cursor_style.get_or_insert(default)
    }

    fn set_private_mode(&mut self, mode: u16, enable: bool) {
        let flag = match mode {
            1 => Modes::APP_CURSOR,
            7 => Modes::LINE_WRAP,
            25 => Modes::SHOW_CURSOR,
            1004 => Modes::FOCUS_IN_OUT,
            1007 => Modes::ALTERNATE_SCROLL,
            1042 => Modes::URGENCY_HINTS,
            2004 => Modes::BRACKETED_PASTE,
            2031 => Modes::COLOR_SCHEME_UPDATES,
            2026 => Modes::SYNCHRONIZED_UPDATE,
            2027 => Modes::GRAPHEME_CLUSTER,
            3 => {
                self.deccolm();
                return;
            }
            6 => {
                if enable {
                    self.mode.insert(Modes::ORIGIN);
                    self.goto(0, 0);
                } else {
                    self.mode.remove(Modes::ORIGIN);
                }
                return;
            }
            12 => {
                self.cursor_style_mut().blinking = enable;
                self.send(Event::CursorBlinkingChange);
                return;
            }
            1000 | 1002 | 1003 => {
                let flag = match mode {
                    1000 => Modes::MOUSE_REPORT_CLICK,
                    1002 => Modes::MOUSE_DRAG,
                    _ => Modes::MOUSE_MOTION,
                };
                if enable {
                    self.mode.remove(Modes::MOUSE_MODE);
                    self.mode.insert(flag);
                } else {
                    self.mode.remove(flag);
                }
                return;
            }
            1005 | 1006 => {
                let (flag, other) =
                    if mode == 1005 { (Modes::UTF8_MOUSE, Modes::SGR_MOUSE) } else { (Modes::SGR_MOUSE, Modes::UTF8_MOUSE) };
                if enable {
                    self.mode.remove(other);
                    self.mode.insert(flag);
                } else {
                    self.mode.remove(flag);
                }
                return;
            }
            1049 => {
                if enable != self.mode.contains(Modes::ALT_SCREEN) {
                    self.swap_alt();
                }
                return;
            }
            _ => return,
        };
        if enable {
            self.mode.insert(flag);
        } else {
            self.mode.remove(flag);
        }
    }

    fn report_private_mode(&mut self, mode: u16) {
        let state = |set: bool| if set { 1 } else { 2 };
        let value = match mode {
            1 => state(self.mode.contains(Modes::APP_CURSOR)),
            6 => state(self.mode.contains(Modes::ORIGIN)),
            7 => state(self.mode.contains(Modes::LINE_WRAP)),
            12 => state(self.cursor_style_mut().blinking),
            25 => state(self.mode.contains(Modes::SHOW_CURSOR)),
            1000 => state(self.mode.contains(Modes::MOUSE_REPORT_CLICK)),
            1002 => state(self.mode.contains(Modes::MOUSE_DRAG)),
            1003 => state(self.mode.contains(Modes::MOUSE_MOTION)),
            1004 => state(self.mode.contains(Modes::FOCUS_IN_OUT)),
            1005 => state(self.mode.contains(Modes::UTF8_MOUSE)),
            1006 => state(self.mode.contains(Modes::SGR_MOUSE)),
            1007 => state(self.mode.contains(Modes::ALTERNATE_SCROLL)),
            1042 => state(self.mode.contains(Modes::URGENCY_HINTS)),
            1049 => state(self.mode.contains(Modes::ALT_SCREEN)),
            2004 => state(self.mode.contains(Modes::BRACKETED_PASTE)),
            2026 => state(self.mode.contains(Modes::SYNCHRONIZED_UPDATE)),
            2027 => state(self.mode.contains(Modes::GRAPHEME_CLUSTER)),
            2031 => state(self.mode.contains(Modes::COLOR_SCHEME_UPDATES)),
            _ => 0,
        };
        self.reply(format!("\x1b[?{mode};{value}$y"));
    }

    fn set_mode(&mut self, mode: u16, enable: bool) {
        let flag = match mode {
            4 => Modes::INSERT,
            20 => Modes::LINE_FEED_NEW_LINE,
            _ => return,
        };
        if enable {
            self.mode.insert(flag);
        } else {
            self.mode.remove(flag);
        }
    }

    fn report_mode(&mut self, mode: u16) {
        let value = match mode {
            4 => {
                if self.mode.contains(Modes::INSERT) {
                    1
                } else {
                    2
                }
            }
            20 => {
                if self.mode.contains(Modes::LINE_FEED_NEW_LINE) {
                    1
                } else {
                    2
                }
            }
            _ => 0,
        };
        self.reply(format!("\x1b[{mode};{value}$y"));
    }

    fn identify_terminal(&mut self, intermediate: Option<u8>) {
        match intermediate {
            None => self.reply("\x1b[?6c".to_string()),
            Some(b'>') => self.reply(format!("\x1b[>0;{DEVICE_VERSION};1c")),
            Some(_) => {}
        }
    }

    fn report_color_scheme(&mut self) {
        let scheme = if self.dark { 1 } else { 2 };
        self.reply(format!("\x1b[?997;{scheme}n"));
    }

    fn private_device_status(&mut self, argument: u16) {
        if argument == 996 {
            self.report_color_scheme();
        }
    }

    fn device_status(&mut self, argument: u16) {
        match argument {
            5 => self.reply("\x1b[0n".to_string()),
            6 => {
                let cursor = self.grid.cursor;
                let line = if self.mode.contains(Modes::ORIGIN) { self.cursor_line() - self.region_start } else { self.cursor_line() };
                self.reply(format!("\x1b[{};{}R", line + 1, cursor.column + 1));
            }
            _ => {}
        }
    }

    fn push_keyboard_mode(&mut self, flags: u8) {
        if self.keyboard_stack.len() >= KEYBOARD_STACK_MAX_DEPTH {
            self.keyboard_stack.remove(0);
        }
        self.keyboard_stack.push(self.keyboard_flags);
        self.keyboard_flags = flags & SUPPORTED_KEYBOARD_FLAGS;
    }

    fn pop_keyboard_modes(&mut self, count: u16) {
        let count = count as usize;
        if count > self.keyboard_stack.len() {
            self.keyboard_stack.clear();
            self.keyboard_flags = 0;
            return;
        }
        let length = self.keyboard_stack.len() - count;
        self.keyboard_flags = self.keyboard_stack[length];
        self.keyboard_stack.truncate(length);
    }

    fn set_keyboard_mode(&mut self, flags: u8, behavior: u16) {
        let flags = flags & SUPPORTED_KEYBOARD_FLAGS;
        self.keyboard_flags = match behavior {
            3 => self.keyboard_flags & !flags,
            2 => self.keyboard_flags | flags,
            _ => flags,
        };
    }

    fn report_keyboard_mode(&mut self) {
        let flags = self.keyboard_flags;
        self.reply(format!("\x1b[?{flags}u"));
    }

    fn set_color(&mut self, index: usize, color: Rgb) {
        self.palette[index] = Some(color);
    }

    fn reset_color(&mut self, index: usize) {
        self.palette[index] = None;
    }

    fn color_request(&mut self, prefix: String, index: usize, terminator: &'static str) {
        self.send(Event::ColorRequest(
            index,
            Reply::new(move |color: Rgb| {
                format!("\x1b]{};rgb:{1:02x}{1:02x}/{2:02x}{2:02x}/{3:02x}{3:02x}{4}", prefix, color.r, color.g, color.b, terminator)
            }),
        ));
    }

    fn clipboard_store(&mut self, clipboard: u8, encoded: &[u8]) {
        if !matches!(clipboard, b'c' | b'p' | b's') {
            return;
        }
        if let Ok(bytes) = Base64.decode(encoded)
            && let Ok(text) = String::from_utf8(bytes)
        {
            self.send(Event::ClipboardStore(text));
        }
    }

    fn clipboard_load(&mut self, clipboard: u8, terminator: &'static str) {
        if !self.clipboard_read || !matches!(clipboard, b'c' | b'p' | b's') {
            return;
        }
        self.send(Event::ClipboardLoad(Reply::new(move |text: String| {
            format!("\x1b]52;{};{}{}", clipboard as char, Base64.encode(text), terminator)
        })));
    }

    fn link_id(&mut self, link: Link) -> u32 {
        match self.link_ids.get(&link) {
            Some(&id) => id,
            None => {
                let id = self.links.len() as u32;
                self.links.push(link.clone());
                self.link_ids.insert(link, id);
                id
            }
        }
    }

    fn set_hyperlink(&mut self, link: Option<Link>) {
        let id = link.map_or(0, |link| self.link_id(link));
        self.grid.cursor.template.style.hyperlink = id;
        self.update_template();
    }

    fn mark_image(&mut self, rows: usize, columns: usize, keep_cursor: bool, prefix: &str) {
        let width = self.columns();
        let rows = rows.clamp(1, self.lines() * 4);
        let start = self.grid.cursor.column.min(width.saturating_sub(1));
        let end = start.saturating_add(columns).min(width);
        let first_line = self.grid.cursor.line;
        for row in 0..rows {
            let line = if keep_cursor { first_line + row } else { self.grid.cursor.line };
            if line >= self.lines() {
                break;
            }
            let link = self.link_id(Link { id: None, uri: format!("{prefix}{row}") });
            let mut last: Option<(u32, u32)> = None;
            let cells = &mut self.grid.row_mut(line as i32).cells[start..end];
            for cell in cells {
                let marked = match last {
                    Some((plain, marked)) if plain == cell.style => marked,
                    _ => {
                        let mut style = *self.styles.get(cell.style);
                        style.hyperlink = link;
                        let marked = self.styles.intern(style);
                        last = Some((cell.style, marked));
                        marked
                    }
                };
                cell.style = marked;
            }
            if !keep_cursor && row + 1 < rows {
                self.linefeed();
            }
        }
        if !keep_cursor {
            let column = start.saturating_add(columns);
            if column >= width {
                self.carriage_return();
                self.linefeed();
            } else {
                self.grid.cursor.column = column;
                self.grid.cursor.input_needs_wrap = false;
            }
        }
        if self.styles.len() > self.style_limit {
            self.compact_styles();
        }
    }

    // Marks the first cell of every line between the prompt and the cursor, which is
    // where the output is about to start, so a command of several lines is not taken
    // for its own output.
    fn mark_command(&mut self, prompt: &str, command: &str) {
        let cursor = self.grid.cursor.line as i32;
        let top = (cursor - COMMAND_LINES).max(self.grid.topmost_line());
        let is_prompt = |line: &i32| {
            let cells = &self.grid.row(*line).cells;
            cells.iter().any(|cell| self.links[self.styles.get(cell.style).hyperlink as usize].uri == prompt)
        };
        let Some(found) = (top..cursor).rev().find(is_prompt) else { return };
        if found + 1 == cursor {
            return;
        }
        let link = self.link_id(Link { id: None, uri: command.to_string() });
        for line in found + 1..cursor {
            let mut style = *self.styles.get(self.grid.row(line).cells[0].style);
            style.hyperlink = link;
            self.grid.row_mut(line).cells[0].style = self.styles.intern(style);
        }
    }

    fn delete_images_at(&mut self, mode: &[u8], x: usize, y: usize, wanted: &HashSet<&[u8]>, free: bool) {
        let (lines, columns) = (self.lines(), self.columns());
        let cells: Vec<(usize, usize)> = match mode {
            b"c" => vec![(self.grid.cursor.line, self.grid.cursor.column.min(columns.saturating_sub(1)))],
            b"p" if (1..=columns).contains(&x) && (1..=lines).contains(&y) => vec![(y - 1, x - 1)],
            b"x" if (1..=columns).contains(&x) => (0..lines).map(|line| (line, x - 1)).collect(),
            b"y" if (1..=lines).contains(&y) => (0..columns).map(|column| (y - 1, column)).collect(),
            _ => return,
        };
        let mut links: Vec<String> = Vec::new();
        for (line, column) in cells {
            let Some(cell) = self.grid.row(line as i32).cells.get(column) else { continue };
            let uri = &self.links[self.styles.get(cell.style).hyperlink as usize].uri;
            let Some(end) = uri.rfind('/') else { continue };
            let prefix = &uri[..=end];
            if wanted.contains(prefix.as_bytes()) && !links.iter().any(|known| known == prefix) {
                links.push(prefix.to_string());
            }
        }
        if !links.is_empty() {
            self.send(Event::DeleteImages { links, free });
        }
    }

    fn sgr(&mut self, arguments: &mut Arguments) {
        let mut id = self.grid.cursor.template.id;
        while let Some(param) = arguments.next_raw() {
            let operation = match *param {
                [code @ (38 | 48 | 58)] => {
                    let mut values = std::iter::from_fn(|| arguments.next_raw().map(|param| param[0]));
                    parse_sgr_color(&mut values).map(|color| sgr_color_operation(sgr_color_target(code), color))
                }
                [code @ (38 | 48 | 58), ref rest @ ..] => colon_color(rest).map(|color| sgr_color_operation(sgr_color_target(code), color)),
                [4, underline] => Some(SGR_UNDERLINE_STYLE | if underline <= 5 { underline as u32 } else { 1 }),
                [4, _, _, ..] => Some(SGR_UNDERLINE_STYLE | 1),
                [code] if is_sgr_code(code) => Some(code as u32),
                _ => None,
            };
            if let Some(operation) = operation {
                id = self.styles.transition(id, operation, |style| apply_sgr_operation(style, operation));
            }
        }
        if id != self.grid.cursor.template.id {
            self.set_template(id);
        }
    }

    fn configure_charset(&mut self, intermediates: &[u8], charset: Charset) {
        let index = match intermediates {
            [b'('] => 0,
            [b')'] => 1,
            [b'*'] => 2,
            [b'+'] => 3,
            _ => return,
        };
        self.grid.cursor.charsets[index] = charset;
    }

    fn resize(&mut self, columns: usize, lines: usize) {
        if columns == self.columns() && lines == self.lines() {
            return;
        }
        let (old_columns, old_lines) = (self.columns(), self.lines());
        let lowest = (lines as i32 - self.grid.cursor.line as i32 - 1).min(0);
        let delta = (lines as i32 - old_lines as i32).max(lowest).min(self.grid.history() as i32);
        let alt = self.mode.contains(Modes::ALT_SCREEN);
        resize::resize(&mut self.grid, &self.styles, columns, lines, !alt);
        resize::resize(&mut self.inactive, &self.styles, columns, lines, alt);
        if old_columns != columns {
            self.selection = None;
        } else {
            self.rotate_selection(0..lines.max(old_lines) as i32, -delta);
        }
        self.region_start = 0;
        self.region_end = lines as i32;
        let mut tabs = initial_tabs(columns);
        let kept = self.tabs.len().min(columns);
        tabs[..kept].copy_from_slice(&self.tabs[..kept]);
        self.tabs = tabs;
    }
}

impl Perform for State {
    fn print_ascii(&mut self, text: &[u8]) {
        let fast = !self.mode.contains(Modes::INSERT)
            && self.mode.contains(Modes::LINE_WRAP)
            && self.grid.cursor.charsets[self.active_charset] == Charset::Ascii;
        if fast {
            self.write_ascii(text);
        } else {
            for &byte in text {
                self.input(byte as char);
            }
        }
        self.preceding_char = text.last().map(|&byte| byte as char);
    }

    fn print(&mut self, character: char) {
        self.input(character);
        self.preceding_char = Some(character);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            0x09 => self.put_tab(1),
            0x08 => self.backspace(),
            0x0d => self.carriage_return(),
            0x0a..=0x0c => self.linefeed(),
            0x07 => self.send(Event::Bell),
            0x0f => self.active_charset = 0,
            0x0e => self.active_charset = 1,
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], ignoring: bool, action: u8) {
        if ignoring || intermediates.len() > 2 {
            return;
        }
        let mut arguments = Arguments { iter: params.iter() };
        match (action, intermediates) {
            (b'@', []) => self.insert_blank(arguments.next_or(1) as usize),
            (b'A', []) => {
                let count = arguments.next_or(1) as i32;
                self.move_vertically(-count, self.grid.cursor.column);
            }
            (b'B', []) | (b'e', []) => {
                let count = arguments.next_or(1) as i32;
                self.move_vertically(count, self.grid.cursor.column);
            }
            (b'b', []) => {
                if let Some(character) = self.preceding_char {
                    for _ in 0..arguments.next_or(1) {
                        self.input(character);
                    }
                }
            }
            (b'C', []) | (b'a', []) => self.move_forward(arguments.next_or(1) as usize),
            (b'c', intermediates) if arguments.next_or(0) == 0 => self.identify_terminal(intermediates.first().copied()),
            (b'D', []) => self.move_backward(arguments.next_or(1) as usize),
            (b'd', []) => self.goto(arguments.next_or(1) as i32 - 1, self.grid.cursor.column),
            (b'E', []) => {
                let count = arguments.next_or(1) as i32;
                self.move_vertically(count, 0);
            }
            (b'F', []) => {
                let count = arguments.next_or(1) as i32;
                self.move_vertically(-count, 0);
            }
            (b'G', []) | (b'`', []) => self.set_column(arguments.next_or(1) as usize - 1),
            (b'g', []) => match arguments.next_or(0) {
                0 => {
                    let column = self.grid.cursor.column;
                    self.tabs[column] = false;
                }
                3 => self.tabs.fill(false),
                _ => {}
            },
            (b'H', []) | (b'f', []) => {
                let line = arguments.next_or(1) as i32;
                let column = arguments.next_or(1) as usize;
                self.goto(line - 1, column - 1);
            }
            (b'h', []) => {
                for param in params.iter() {
                    self.set_mode(param[0], true);
                }
            }
            (b'h', [b'?']) => {
                for param in params.iter() {
                    self.set_private_mode(param[0], true);
                }
            }
            (b'I', []) => self.move_forward_tabs(arguments.next_or(1)),
            (b'J', []) => self.clear_screen(arguments.next_or(0)),
            (b'K', []) => self.clear_line(arguments.next_or(0)),
            (b'L', []) => {
                let origin = self.cursor_line();
                if (self.region_start..self.region_end).contains(&origin) {
                    self.scroll_down_relative(origin, arguments.next_or(1) as usize);
                }
            }
            (b'l', []) => {
                for param in params.iter() {
                    self.set_mode(param[0], false);
                }
            }
            (b'l', [b'?']) => {
                for param in params.iter() {
                    self.set_private_mode(param[0], false);
                }
            }
            (b'M', []) => {
                let origin = self.cursor_line();
                let count = (self.lines() - self.grid.cursor.line).min(arguments.next_or(1) as usize);
                if count > 0 && (self.region_start..self.region_end).contains(&origin) {
                    self.scroll_up_relative(origin, count);
                }
            }
            (b'm', []) => {
                if params.is_empty() {
                    let id = self.styles.transition(self.grid.cursor.template.id, 0, |style| apply_sgr_operation(style, 0));
                    self.set_template(id);
                } else {
                    self.sgr(&mut arguments);
                }
            }
            (b'm', [b'>']) => {
                // XTMODKEYS. Without a resource every one goes back to its default.
                let level = match arguments.next_raw() {
                    Some([4, ..]) => arguments.next_or(0).min(2) as u8,
                    None | Some([0, ..]) => 0,
                    Some(_) => return,
                };
                self.modify_other_keys = level;
            }
            (b'm', [b'?']) if arguments.next_or(0) == 4 => self.reply(format!("\x1b[>4;{}m", self.modify_other_keys)),
            (b'n', [b'>']) if arguments.next_or(0) == 4 => self.modify_other_keys = 0,
            (b'n', []) => self.device_status(arguments.next_or(0)),
            (b'n', [b'?']) => self.private_device_status(arguments.next_or(0)),
            (b'P', []) => self.delete_chars(arguments.next_or(1) as usize),
            (b'p', [b'$']) => self.report_mode(arguments.next_or(0)),
            (b'p', [b'?', b'$']) => self.report_private_mode(arguments.next_or(0)),
            (b'q', [b' ']) => {
                let id = arguments.next_or(0);
                let shape = match id {
                    0 => None,
                    1 | 2 => Some(CursorShape::Block),
                    3 | 4 => Some(CursorShape::Underline),
                    5 | 6 => Some(CursorShape::Beam),
                    _ => return,
                };
                self.set_cursor_style(shape.map(|shape| CursorStyle { shape, blinking: id % 2 == 1 }));
            }
            (b'q', [b'>']) if arguments.next_or(0) == 0 => {
                self.reply(format!("\x1bP>|Brisa {}\x1b\\", env!("CARGO_PKG_VERSION")));
            }
            (b'r', []) => {
                let top = arguments.next_or(1) as usize;
                let bottom = arguments.next_raw().map(|param| param[0] as usize).filter(|&bottom| bottom != 0);
                self.set_scrolling_region(top, bottom);
            }
            (b'S', []) => self.scroll_up(arguments.next_or(1) as usize),
            (b's', []) => self.grid.saved_cursor = self.grid.cursor,
            (b'T', []) => self.scroll_down(arguments.next_or(1) as usize),
            (b't', []) => match arguments.next_or(1) {
                14 => self.send(Event::TextAreaSizeRequest(Reply::new(|size: GridSize| {
                    let height = size.lines as u16 as u32 * size.cell_height as u16 as u32;
                    let width = size.columns as u16 as u32 * size.cell_width as u16 as u32;
                    format!("\x1b[4;{height};{width}t")
                }))),
                16 => self.send(Event::TextAreaSizeRequest(Reply::new(|size: GridSize| {
                    format!("\x1b[6;{};{}t", size.cell_height as u16, size.cell_width as u16)
                }))),
                18 => {
                    let text = format!("\x1b[8;{};{}t", self.lines(), self.columns());
                    self.reply(text);
                }
                22 => {
                    if self.title_stack.len() >= TITLE_STACK_MAX_DEPTH {
                        self.title_stack.remove(0);
                    }
                    self.title_stack.push(self.title.clone());
                }
                23 => {
                    if let Some(title) = self.title_stack.pop() {
                        self.set_title(title);
                    }
                }
                _ => {}
            },
            (b'u', [b'?']) => self.report_keyboard_mode(),
            (b'u', [b'=']) => {
                let flags = (arguments.next_or(0) & 0x1f) as u8;
                let behavior = arguments.next_or(1);
                self.set_keyboard_mode(flags, behavior);
            }
            (b'u', [b'>']) => self.push_keyboard_mode((arguments.next_or(0) & 0x1f) as u8),
            (b'u', [b'<']) => self.pop_keyboard_modes(arguments.next_or(1)),
            (b'u', []) => self.grid.cursor = self.grid.saved_cursor,
            (b'X', []) => self.erase_chars(arguments.next_or(1) as usize),
            (b'Z', []) => self.move_backward_tabs(arguments.next_or(1)),
            _ => {}
        }
    }

    // The answers hold only text written here, or hexadecimal digits: a program that
    // could make the terminal type back its own words could run them in the shell.
    fn dcs_request(&mut self, intermediate: u8, data: &[u8]) {
        if intermediate == b'$' {
            let report = match data {
                b"m" => Some(self.grid.cursor.template.style.sgr_report() + "m"),
                b" q" => {
                    let style = self.cursor_style.unwrap_or(self.default_cursor_style);
                    let steady = match style.shape {
                        CursorShape::Underline => 4,
                        CursorShape::Beam => 6,
                        _ => 2,
                    };
                    Some(format!("{} q", steady - u8::from(style.blinking)))
                }
                b"r" => Some(format!("{};{}r", self.region_start + 1, self.region_end)),
                _ => None,
            };
            self.reply(match report {
                Some(report) => format!("\x1bP1$r{report}\x1b\\"),
                None => "\x1bP0$r\x1b\\".to_string(),
            });
            return;
        }
        for encoded in data.split(|&byte| byte == b';').take(MAX_CAPABILITY_REQUESTS) {
            let name = std::str::from_utf8(encoded).unwrap_or_default();
            let answer = match capability(&from_hex(name).unwrap_or_default()) {
                Some(_) if name.eq_ignore_ascii_case(CLIPBOARD_CAPABILITY) && !self.clipboard_write => None,
                Some("") => Some(name.to_string()),
                Some(value) => Some(format!("{name}={}", to_hex(value))),
                None => None,
            };
            self.reply(match answer {
                Some(answer) => format!("\x1bP1+r{answer}\x1b\\"),
                None => "\x1bP0+r\x1b\\".to_string(),
            });
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], byte: u8) {
        match (byte, intermediates) {
            (b'B', intermediates) => self.configure_charset(intermediates, Charset::Ascii),
            (b'D', []) => self.linefeed(),
            (b'E', []) => {
                self.linefeed();
                self.carriage_return();
            }
            (b'H', []) => {
                let column = self.grid.cursor.column;
                self.tabs[column] = true;
            }
            (b'M', []) => self.reverse_index(),
            (b'Z', []) => self.identify_terminal(None),
            (b'c', []) => self.reset_state(),
            (b'0', intermediates) => self.configure_charset(intermediates, Charset::LineDrawing),
            (b'7', []) => self.grid.saved_cursor = self.grid.cursor,
            (b'8', [b'#']) => self.decaln(),
            (b'8', []) => self.grid.cursor = self.grid.saved_cursor,
            (b'=', []) => self.mode.insert(Modes::APP_KEYPAD),
            (b'>', []) => self.mode.remove(Modes::APP_KEYPAD),
            _ => {}
        }
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], bell_terminated: bool) {
        let terminator = if bell_terminated { "\x07" } else { "\x1b\\" };
        if params.is_empty() || params[0].is_empty() {
            return;
        }
        match params[0] {
            b"0" | b"2" => {
                if params.len() >= 2 {
                    let title =
                        params[1..].iter().flat_map(|param| std::str::from_utf8(param)).collect::<Vec<&str>>().join(";").trim().to_owned();
                    self.set_title(Some(title));
                }
            }
            b"4" => {
                if params.len() <= 1 || params.len().is_multiple_of(2) {
                    return;
                }
                for chunk in params[1..].chunks(2) {
                    let Some(index) = parse_number(chunk[0]) else { continue };
                    if let Some(color) = parse_color(chunk[1]) {
                        self.set_color(index as usize, color);
                    } else if chunk[1] == b"?" {
                        self.color_request(format!("4;{index}"), index as usize, terminator);
                    }
                }
            }
            b"8" if params.len() > 2 => {
                let mut uri = std::str::from_utf8(params[2]).unwrap_or_default().to_string();
                for param in &params[3..] {
                    uri.push(';');
                    uri.push_str(std::str::from_utf8(param).unwrap_or_default());
                }
                let id = params[1]
                    .split(|&byte| byte == b':')
                    .find_map(|pair| pair.strip_prefix(b"id="))
                    .and_then(|id| std::str::from_utf8(id).ok().map(str::to_owned));
                let too_long = uri.len() > MAX_LINK_LENGTH || id.as_ref().is_some_and(|id| id.len() > MAX_LINK_LENGTH);
                if uri.is_empty() || too_long {
                    self.set_hyperlink(None);
                    return;
                }
                self.set_hyperlink(Some(Link { id, uri }));
            }
            b"7771" if params.len() == 5 => {
                let number = |param: &[u8]| std::str::from_utf8(param).ok().and_then(|text| text.parse::<usize>().ok());
                let (Some(rows), Some(columns), Some(keep)) = (number(params[1]), number(params[2]), number(params[3])) else { return };
                let Ok(prefix) = std::str::from_utf8(params[4]) else { return };
                self.mark_image(rows, columns, keep == 1, prefix);
            }
            b"7772" if params.len() == 6 => {
                let number = |param: &[u8]| std::str::from_utf8(param).ok().and_then(|text| text.parse::<usize>().ok());
                let (Some(x), Some(y)) = (number(params[3]), number(params[4])) else { return };
                let wanted: HashSet<&[u8]> = params[5].split(|&byte| byte == b',').filter(|link| !link.is_empty()).collect();
                self.delete_images_at(params[2], x, y, &wanted, params[1] == b"1");
            }
            b"7773" if params.len() == 3 => {
                if let (Ok(prompt), Ok(command)) = (std::str::from_utf8(params[1]), std::str::from_utf8(params[2])) {
                    self.mark_command(prompt, command);
                }
            }
            b"10" | b"11" | b"12" => {
                if params.len() < 2 {
                    return;
                }
                let Some(mut code) = parse_number(params[0]) else { return };
                for param in &params[1..] {
                    let index = FOREGROUND_INDEX + code as usize - 10;
                    if index > CURSOR_INDEX {
                        break;
                    }
                    if let Some(color) = parse_color(param) {
                        self.set_color(index, color);
                    } else if *param == b"?" {
                        self.color_request(code.to_string(), index, terminator);
                    }
                    code += 1;
                }
            }
            b"50" => {
                if params.len() >= 2 && params[1].len() >= 13 && params[1][0..12] == *b"CursorShape=" {
                    let shape = match params[1][12] {
                        b'0' => CursorShape::Block,
                        b'1' => CursorShape::Beam,
                        b'2' => CursorShape::Underline,
                        _ => return,
                    };
                    self.cursor_style_mut().shape = shape;
                }
            }
            b"52" => {
                if params.len() < 3 {
                    return;
                }
                let clipboard = params[1].first().copied().unwrap_or(b'c');
                match params[2] {
                    b"?" => self.clipboard_load(clipboard, terminator),
                    encoded => self.clipboard_store(clipboard, encoded),
                }
            }
            b"104" => {
                if params.len() == 1 || params[1].is_empty() {
                    for index in 0..256 {
                        self.reset_color(index);
                    }
                    return;
                }
                for param in &params[1..] {
                    if let Some(index) = parse_number(param) {
                        self.reset_color(index as usize);
                    }
                }
            }
            b"110" => self.reset_color(FOREGROUND_INDEX),
            b"111" => self.reset_color(FOREGROUND_INDEX + 1),
            b"112" => self.reset_color(CURSOR_INDEX),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terminal(columns: usize, lines: usize, bytes: &[u8]) -> Terminal {
        let mut terminal = Terminal::new(&Settings::default(), GridSize { columns, lines, cell_width: 10.0, cell_height: 20.0 });
        terminal.advance(bytes);
        terminal
    }

    fn line_text(terminal: &Terminal, line: i32) -> String {
        (0..terminal.columns()).map(|column| terminal.cell(Point::new(line, column)).character()).collect()
    }

    fn replies(terminal: &mut Terminal) -> Vec<String> {
        terminal
            .take_events()
            .into_iter()
            .filter_map(|event| match event {
                Event::PtyWrite(text) => Some(text),
                _ => None,
            })
            .collect()
    }

    fn titles(terminal: &mut Terminal) -> Vec<Option<String>> {
        terminal
            .take_events()
            .into_iter()
            .filter_map(|event| match event {
                Event::Title(title) => Some(Some(title)),
                Event::ResetTitle => Some(None),
                _ => None,
            })
            .collect()
    }

    fn has_broken_wide_cell(terminal: &Terminal) -> bool {
        let last = terminal.columns() - 1;
        (0..terminal.screen_lines() as i32).any(|line| {
            (0..=last).any(|column| {
                let cell = terminal.cell(Point::new(line, column));
                let next_is_spacer = column < last && terminal.cell(Point::new(line, column + 1)).is_trailing_spacer();
                let previous_is_wide = column > 0 && terminal.cell(Point::new(line, column - 1)).is_wide();
                (cell.is_wide() && !next_is_spacer)
                    || (cell.is_trailing_spacer() && !previous_is_wide)
                    || (cell.is_leading_spacer() && column != last)
            })
        })
    }

    #[test]
    fn deleting_past_the_line_end_keeps_the_cells_left_of_the_cursor() {
        let terminal = terminal(10, 1, b"0123456789\x1b[1;6H\x1b[8P");
        assert_eq!(line_text(&terminal, 0), "01234     ");
    }

    #[test]
    fn deleting_a_character_before_a_wrapped_wide_character_drops_the_leading_spacer() {
        let terminal = terminal(4, 3, "abc🙂d\x1b[1;1H\x1b[P".as_bytes());
        assert!(!has_broken_wide_cell(&terminal));
        assert_eq!(line_text(&terminal, 0), "bc  ");
    }

    #[test]
    fn shifting_a_wide_character_in_half_blanks_it() {
        let deleted = terminal(4, 1, "世 \r\x1b[P".as_bytes());
        assert!(!has_broken_wide_cell(&deleted));
        assert_eq!(deleted.rendered_cursor_point(), Point::new(0, 0));
        let inserted = terminal(4, 1, "ab世\x1b[1;4H\x1b[@".as_bytes());
        assert!(!has_broken_wide_cell(&inserted));
        assert_eq!(line_text(&inserted, 0), "ab  ");
        let pushed_off = terminal(4, 1, "ab世\r\x1b[@".as_bytes());
        assert!(!has_broken_wide_cell(&pushed_off));
        assert_eq!(line_text(&pushed_off, 0), " ab ");
        let erased = terminal(4, 1, "a世b\x1b[1;3H\x1b[X".as_bytes());
        assert!(!has_broken_wide_cell(&erased));
        assert_eq!(line_text(&erased, 0), "a  b");
        let typed = terminal(4, 1, "ab世\x1b[1;2H\x1b[4hx".as_bytes());
        assert!(!has_broken_wide_cell(&typed));
        assert_eq!(line_text(&typed, 0), "axb ");
    }

    #[test]
    fn resizing_the_alternate_screen_repairs_cut_wide_characters() {
        let mut widened = terminal(3, 3, "\x1b[?1049hc 🙂".as_bytes());
        widened.resize(GridSize { columns: 4, lines: 3, cell_width: 10.0, cell_height: 20.0 });
        assert!(!has_broken_wide_cell(&widened));
        let mut narrowed = terminal(4, 2, "\x1b[?1049hab世".as_bytes());
        narrowed.resize(GridSize { columns: 3, lines: 2, cell_width: 10.0, cell_height: 20.0 });
        assert!(!has_broken_wide_cell(&narrowed));
        assert_eq!(line_text(&narrowed, 0), "ab ");
    }

    #[test]
    fn image_marks_label_cells_without_changing_their_text() {
        let mut terminal = terminal(6, 3, b"abcdef\r\nghijkl");
        terminal.advance(b"\x1b[1;2H\x1b]7771;2;3;1;brisa:image/9/\x07");
        assert_eq!(terminal.cursor_point(), Point::new(0, 1));
        assert_eq!(terminal.cell(Point::new(0, 0)).hyperlink(), None);
        assert_eq!(terminal.cell(Point::new(0, 1)).hyperlink(), Some("brisa:image/9/0"));
        assert_eq!(terminal.cell(Point::new(0, 3)).hyperlink(), Some("brisa:image/9/0"));
        assert_eq!(terminal.cell(Point::new(0, 4)).hyperlink(), None);
        assert_eq!(terminal.cell(Point::new(1, 2)).hyperlink(), Some("brisa:image/9/1"));
        assert_eq!(line_text(&terminal, 0), "abcdef");
        assert_eq!(line_text(&terminal, 1), "ghijkl");
        terminal.advance(b"\x1b[3;1H\x1b]7771;5;1;1;brisa:image/8/\x07");
        assert_eq!(terminal.cell(Point::new(2, 0)).hyperlink(), Some("brisa:image/8/0"));
        assert_eq!(terminal.cursor_point(), Point::new(2, 0));
    }

    #[test]
    fn image_deletion_by_position_reports_the_wanted_images_under_the_cells() {
        let mut terminal = terminal(6, 3, b"\x1b]7771;2;2;1;brisa:image/1/\x07\x1b[1;4H\x1b]7771;1;2;1;brisa:image/2/\x07");
        terminal.advance(b"\x1b[3;1H\x1b]8;;https://x.io/a/\x07z\x1b]8;;\x07");
        terminal.take_events();
        fn deleted(terminal: &mut Terminal, osc: &str) -> Vec<(Vec<String>, bool)> {
            terminal.advance(format!("\x1b]7772;{osc}\x07").as_bytes());
            terminal
                .take_events()
                .into_iter()
                .filter_map(|event| match event {
                    Event::DeleteImages { links, free } => Some((links, free)),
                    _ => None,
                })
                .collect()
        }
        let wanted = "brisa:image/1/,brisa:image/2/,https://x.io/a/";
        let one = || vec!["brisa:image/1/".to_string()];
        let two = || vec!["brisa:image/2/".to_string()];
        assert_eq!(deleted(&mut terminal, &format!("0;p;2;2;{wanted}")), [(one(), false)]);
        assert_eq!(deleted(&mut terminal, &format!("1;y;0;1;{wanted}")), [([one(), two()].concat(), true)]);
        assert_eq!(deleted(&mut terminal, &format!("0;x;5;0;{wanted}")), [(two(), false)]);
        assert_eq!(deleted(&mut terminal, &format!("0;x;3;0;{wanted}")), []);
        assert_eq!(deleted(&mut terminal, "0;p;1;1;brisa:image/2/"), [], "only the images Brisa asks about");
        assert_eq!(deleted(&mut terminal, &format!("0;p;9;9;{wanted}")), []);
        assert_eq!(deleted(&mut terminal, &format!("0;q;1;1;{wanted}")), []);
        assert_eq!(deleted(&mut terminal, "0;p;1;3;https://x.io/a/").len(), 1, "the core only matches links, Brisa only sends images");
        terminal.advance(b"\x1b[2;2H");
        assert_eq!(deleted(&mut terminal, &format!("0;c;0;0;{wanted}")), [(one(), false)]);
    }

    #[test]
    fn image_marks_move_the_cursor_past_the_picture_and_scroll_like_kitty() {
        let mut terminal = terminal(6, 3, b"\x1b[3;2H");
        terminal.advance(b"\x1b]7771;2;2;0;brisa:image/4/\x07");
        assert_eq!(terminal.cursor_point(), Point::new(2, 3));
        assert_eq!(terminal.cell(Point::new(1, 1)).hyperlink(), Some("brisa:image/4/0"));
        assert_eq!(terminal.cell(Point::new(2, 2)).hyperlink(), Some("brisa:image/4/1"));
        terminal.advance(b"\x1b[1;5H\x1b]7771;1;2;0;brisa:image/5/\x07");
        assert_eq!(terminal.cursor_point(), Point::new(1, 0));
        terminal.advance(b"\x1b]7771;99999999;99999999;0;brisa:image/6/\x07\x1b]7771;x;1;0;y\x07");
    }

    #[test]
    fn relative_moves_stay_relative_in_origin_mode() {
        let mut terminal = terminal(10, 10, b"\x1b[4;8r\x1b[?6h\x1b[2;1H\x1b[5G");
        assert_eq!(terminal.cursor_point(), Point::new(4, 4));
        terminal.advance(b"\x1b[A");
        assert_eq!(terminal.cursor_point(), Point::new(3, 4));
        terminal.advance(b"\x1b[9A");
        assert_eq!(terminal.cursor_point(), Point::new(3, 4));
        terminal.advance(b"\x1b[9B");
        assert_eq!(terminal.cursor_point(), Point::new(7, 4));
        terminal.advance(b"\x1b[2F");
        assert_eq!(terminal.cursor_point(), Point::new(5, 0));
        terminal.advance(b"\x1b[3d");
        assert_eq!(terminal.cursor_point(), Point::new(5, 0));
        terminal.take_events();
        terminal.advance(b"\x1b[6n");
        assert_eq!(replies(&mut terminal), ["\x1b[3;1R"]);
    }

    #[test]
    fn vertical_moves_stop_at_the_margins_only_from_inside_the_region() {
        let mut terminal = terminal(10, 10, b"\x1b[4;8r\x1b[6;1H\x1b[9A");
        assert_eq!(terminal.cursor_point(), Point::new(3, 0));
        terminal.advance(b"\x1b[2;1H\x1b[9A");
        assert_eq!(terminal.cursor_point(), Point::new(0, 0));
        terminal.advance(b"\x1b[10;1H\x1b[9A");
        assert_eq!(terminal.cursor_point(), Point::new(3, 0));
    }

    #[test]
    fn erase_above_from_the_second_line_clears_the_first() {
        let terminal = terminal(3, 3, b"abc\r\ndef\r\nghi\x1b[2;2H\x1b[1J");
        assert_eq!(line_text(&terminal, 0), "   ");
        assert_eq!(line_text(&terminal, 1), "  f");
        assert_eq!(line_text(&terminal, 2), "ghi");
    }

    #[test]
    fn a_scrolling_region_starting_below_the_screen_is_ignored() {
        let terminal = terminal(3, 4, b"\x1b[10;20r\x1b[4;1Ha\r\nb\r\nc");
        assert_eq!(line_text(&terminal, 1), "a  ");
        assert_eq!(line_text(&terminal, 2), "b  ");
        assert_eq!(line_text(&terminal, 3), "c  ");
    }

    #[test]
    fn dcs_strings_end_only_at_string_terminators() {
        let terminal = terminal(20, 1, "\x1bPtmux;hello “quoted” text\x1b\\after".as_bytes());
        assert_eq!(line_text(&terminal, 0), "after               ");
    }

    #[test]
    fn osc_parameters_beyond_the_limit_stay_in_the_last_one() {
        let uri = format!("https://example.com/{}", "a;".repeat(20));
        let terminal = terminal(4, 1, format!("\x1b]8;;{uri}\x07x").as_bytes());
        assert_eq!(terminal.cell(Point::new(0, 0)).hyperlink(), Some(uri.as_str()));
        let mut titled = terminal_with_title(&"t;".repeat(30));
        assert_eq!(titles(&mut titled), [Some("t;".repeat(30))]);
    }

    #[test]
    fn very_long_links_are_shown_as_plain_text() {
        let link = |length: usize| format!("https://example.com/{}", "a".repeat(length - 20));
        for (uri, id, linked) in [(link(2083), "", true), (link(2084), "", false), (link(40), &*"i".repeat(3000), false)] {
            let terminal = terminal(4, 1, format!("\x1b]8;;https://before.example\x07\x1b]8;id={id};{uri}\x07x").as_bytes());
            assert_eq!(terminal.cell(Point::new(0, 0)).character(), 'x');
            assert_eq!(terminal.cell(Point::new(0, 0)).hyperlink(), linked.then_some(uri.as_str()));
        }
    }

    fn terminal_with_title(title: &str) -> Terminal {
        terminal(4, 1, format!("\x1b]2;{title}\x07").as_bytes())
    }

    #[test]
    fn long_titles_are_truncated_on_a_character_boundary() {
        let mut titled = terminal_with_title(&"ñ".repeat(MAX_TITLE_LENGTH));
        let title = titles(&mut titled).pop().flatten().unwrap();
        assert!(title.len() <= MAX_TITLE_LENGTH && title.len() > MAX_TITLE_LENGTH - 4);
        assert!(title.chars().all(|character| character == 'ñ'));
    }

    #[test]
    fn the_title_stack_is_bounded() {
        let mut terminal = terminal_with_title("first");
        terminal.advance(&b"\x1b[22t".repeat(TITLE_STACK_MAX_DEPTH * 4));
        assert_eq!(terminal.state.title_stack.len(), TITLE_STACK_MAX_DEPTH);
    }

    #[test]
    fn overlong_legacy_colors_are_rejected() {
        let terminal = terminal(4, 1, b"\x1b]4;1;#000000000000000000001000000000000000000001000000000000000000001\x07\x1b]4;2;#ffffff\x07");
        assert_eq!(terminal.palette(1), None);
        assert_eq!(terminal.palette(2), Some(Rgb { r: 0xff, g: 0xff, b: 0xff }));
    }

    #[test]
    fn full_reset_restores_the_title_and_colors() {
        let mut terminal = terminal_with_title("busy");
        terminal.advance(b"\x1b]4;1;#ff0000\x07\x1b]10;#00ff00\x07\x1b]12;#0000ff\x07");
        titles(&mut terminal);
        terminal.advance(b"\x1bc");
        assert_eq!(titles(&mut terminal), [None]);
        assert!((0..PALETTE_SIZE).all(|index| terminal.palette(index).is_none()));
    }

    #[test]
    fn zero_width_characters_per_cell_are_bounded() {
        let terminal = terminal(4, 1, format!("e{}", "\u{301}".repeat(1000)).as_bytes());
        assert_eq!(terminal.cell(Point::new(0, 0)).zerowidth().len(), 16);
    }

    #[test]
    fn programs_can_ask_for_the_version_and_the_current_settings() {
        let mut terminal = terminal(20, 10, b"\x1b[>q\x1b[>0q\x1b[>1q");
        let version = format!("\x1bP>|Brisa {}\x1b\\", env!("CARGO_PKG_VERSION"));
        assert_eq!(replies(&mut terminal), [version.clone(), version]);
        for (setup, request, report) in [
            ("", "m", "0m"),
            ("\x1b[4:3m", "m", "0;4:3m"),
            ("\x1b[0;48;2;1;2;3m", "m", "0;48:2:1:2:3m"),
            ("\x1b[0;1;2;3;4;7;8;9;31;102;58;5;200m", "m", "0;1;2;3;4;7;8;9;31;102;58:5:200m"),
            ("\x1b[0;21;38;5;99;49m", "m", "0;38:5:99m"),
            ("\x1b[0m\x1b[5 q", " q", "5 q"),
            ("\x1b[2 q", " q", "2 q"),
            ("\x1b[3;7r", "r", "3;7r"),
        ] {
            terminal.advance(format!("{setup}\x1bP$q{request}\x1b\\").as_bytes());
            assert_eq!(replies(&mut terminal), [format!("\x1bP1$r{report}\x1b\\")], "{setup:?}");
        }
    }

    #[test]
    fn answers_never_repeat_what_the_program_sent() {
        let mut terminal = terminal(20, 4, b"");
        for request in ["\x1bP$q;id\n\x1b\\", "\x1bP$q\"p\x1b\\"] {
            terminal.advance(request.as_bytes());
            assert_eq!(replies(&mut terminal), ["\x1bP0$r\x1b\\"]);
        }
        for name in ["id", "6964", "4D7", "", "\u{e9}\u{e9}"] {
            terminal.advance(format!("\x1bP+q{name}\x1b\\").as_bytes());
            assert_eq!(replies(&mut terminal), ["\x1bP0+r\x1b\\"], "{name}");
        }
        terminal.advance(format!("\x1bP+q{}\x1b\\", ["5463"; 100].join(";")).as_bytes());
        assert_eq!(replies(&mut terminal).len(), MAX_CAPABILITY_REQUESTS);
    }

    #[test]
    fn capabilities_say_what_brisa_can_do() {
        let mut terminal = terminal(20, 4, b"\x1bP+q5463;436f;524742;4d73;536d756c78\x1b\\");
        let expected =
            ["5463", "436f=323536", "524742=382F382F38", "4d73=1B5D35323B25703125733B257032257307", "536d756c78=1B5B343A25703125646D"];
        assert_eq!(replies(&mut terminal), expected.map(|answer| format!("\x1bP1+r{answer}\x1b\\")));
        terminal.configure(&Settings { clipboard_write: false, ..Settings::default() });
        terminal.advance(b"\x1bP+q4d73\x1b\\");
        assert_eq!(replies(&mut terminal), ["\x1bP0+r\x1b\\"]);
    }

    #[test]
    fn modify_other_keys_is_set_reported_and_reset() {
        let mut terminal = terminal(4, 1, b"\x1b[?4m\x1b[>4;2m\x1b[?4m");
        assert_eq!(replies(&mut terminal), ["\x1b[>4;0m", "\x1b[>4;2m"]);
        assert_eq!(terminal.mode().modify_other_keys, 2);
        terminal.advance(b"\x1b[>1;2m");
        assert_eq!(terminal.mode().modify_other_keys, 2);
        for (sequence, level) in
            [("\x1b[>4m", 0), ("\x1b[>4;1m", 1), ("\x1b[>4n", 0), ("\x1b[>4;9m", 2), ("\x1b[>m", 0), ("\x1b[>4;1m\x1bc", 0)]
        {
            terminal.advance(sequence.as_bytes());
            assert_eq!(terminal.mode().modify_other_keys, level, "{sequence:?}");
        }
        assert!(terminal.cell(Point::new(0, 0)).character() == ' ');
    }

    #[test]
    fn kitty_keyboard_flags_follow_the_stack_and_report_what_is_set() {
        let mut terminal = terminal(4, 1, b"\x1b[=5u\x1b[?u");
        assert_eq!(replies(&mut terminal), ["\x1b[?5u"]);
        terminal.advance(b"\x1b[>0u\x1b[?u\x1b[<u\x1b[?u");
        assert_eq!(replies(&mut terminal), ["\x1b[?0u", "\x1b[?5u"]);
        terminal.advance(b"\x1b[=1;3u\x1b[?u\x1b[=31;2u\x1b[?u\x1b[=255u\x1b[?u");
        assert_eq!(replies(&mut terminal), ["\x1b[?4u", "\x1b[?31u", "\x1b[?31u"]);
        terminal.advance(b"\x1b[?1049h\x1b[?u\x1b[>1u\x1b[?1049l\x1b[?u\x1b[<5u\x1b[?u\x1b[?1049h\x1b[?u");
        assert_eq!(replies(&mut terminal), ["\x1b[?0u", "\x1b[?31u", "\x1b[?0u", "\x1b[?1u"]);
    }

    fn clusters(terminal: &Terminal, line: i32) -> Vec<String> {
        (0..terminal.columns())
            .filter_map(|column| {
                let cell = terminal.cell(Point::new(line, column));
                let mut text = String::from(cell.character());
                text.extend(cell.zerowidth());
                (!cell.is_spacer() && text != " ").then(|| if cell.is_wide() { format!("{text}+") } else { text })
            })
            .collect()
    }

    #[test]
    fn grapheme_clusters_share_one_cell_only_in_mode_2027() {
        let text = "a👨\u{200D}👩\u{200D}👧b🇺🇸c❤\u{FE0F}d👍🏽1\u{FE0F}\u{20E3}e\u{301}".as_bytes();
        let legacy = terminal(30, 1, text);
        assert_eq!(legacy.cursor_point().column, 19);
        let mut clustered = terminal(30, 1, b"\x1b[?2027h");
        clustered.advance(text);
        assert_eq!(clustered.cursor_point().column, 15);
        assert_eq!(
            clusters(&clustered, 0),
            ["a", "👨\u{200D}👩\u{200D}👧+", "b", "🇺🇸+", "c", "❤\u{FE0F}+", "d", "👍🏽+", "1\u{FE0F}\u{20E3}+", "e\u{301}"]
        );
        assert!(!has_broken_wide_cell(&clustered));
        clustered.advance("🇺🇸🇬x".as_bytes());
        assert_eq!(clusters(&clustered, 0)[10..], ["🇺🇸+".to_string(), "🇬".to_string(), "x".to_string()]);
    }

    #[test]
    fn a_widening_grapheme_overwrites_what_follows_and_stays_narrow_at_the_edge() {
        let mut terminal = terminal(4, 2, b"\x1b[?2027hab\xe6\xbc\xa2\x1b[1;2H");
        terminal.advance("❤\u{FE0F}".as_bytes());
        assert_eq!(clusters(&terminal, 0), ["a", "❤\u{FE0F}+"]);
        assert_eq!(terminal.cursor_point(), Point::new(0, 3));
        assert!(!has_broken_wide_cell(&terminal));
        terminal.advance("\x1b[1;4H❤\u{FE0F}x".as_bytes());
        assert_eq!(clusters(&terminal, 0), ["a", "❤\u{FE0F}+", "❤\u{FE0F}"]);
        assert_eq!(clusters(&terminal, 1), ["x"]);
    }

    #[test]
    fn mode_2027_is_reported_and_a_full_reset_restores_the_configured_default() {
        let mut terminal = terminal(4, 1, b"\x1b[?2027$p\x1b[?2027h\x1b[?2027$p\x1bc\x1b[?2027$p");
        assert_eq!(replies(&mut terminal), ["\x1b[?2027;2$y", "\x1b[?2027;1$y", "\x1b[?2027;2$y"]);
        let settings = Settings { grapheme_clustering: true, ..Settings::default() };
        let mut terminal = Terminal::new(&settings, GridSize { columns: 4, lines: 1, cell_width: 10.0, cell_height: 20.0 });
        terminal.advance(b"\x1b[?2027$p\x1b[?2027l\x1bc\x1b[?2027$p");
        assert_eq!(replies(&mut terminal), ["\x1b[?2027;1$y", "\x1b[?2027;1$y"]);
    }

    #[test]
    fn synchronized_updates_are_reported_and_cleared_by_a_full_reset() {
        let mut terminal = terminal(4, 1, b"\x1b[?2026$p\x1b[?2026h\x1b[?2026$p");
        assert_eq!(replies(&mut terminal), ["\x1b[?2026;2$y", "\x1b[?2026;1$y"]);
        assert!(terminal.mode().synchronized);
        terminal.advance(b"\x1b[?2026l");
        assert!(!terminal.mode().synchronized);
        terminal.advance(b"\x1b[?2026h\x1bc");
        assert!(!terminal.mode().synchronized);
    }

    #[test]
    fn the_color_scheme_is_reported_on_request_and_on_change_while_mode_2031_is_on() {
        let mut terminal = terminal(4, 1, b"\x1b[?996n");
        assert_eq!(replies(&mut terminal), ["\x1b[?997;1n"]);
        terminal.set_color_scheme(false);
        assert!(replies(&mut terminal).is_empty());
        terminal.advance(b"\x1b[?996n\x1b[?2031$p\x1b[?2031h\x1b[?2031$p");
        assert_eq!(replies(&mut terminal), ["\x1b[?997;2n", "\x1b[?2031;2$y", "\x1b[?2031;1$y"]);
        terminal.set_color_scheme(false);
        assert!(replies(&mut terminal).is_empty());
        terminal.set_color_scheme(true);
        assert_eq!(replies(&mut terminal), ["\x1b[?997;1n"]);
        terminal.advance(b"\x1bc");
        terminal.set_color_scheme(false);
        assert!(replies(&mut terminal).is_empty());
        terminal.advance(b"\x1b[?996n");
        assert_eq!(replies(&mut terminal), ["\x1b[?997;2n"]);
    }

    #[test]
    fn the_kitty_keyboard_stack_is_bounded_and_drops_the_oldest_entry() {
        let mut terminal = terminal(4, 1, &b"\x1b[>1u".repeat(1000));
        assert_eq!(terminal.state.keyboard_stack.len(), KEYBOARD_STACK_MAX_DEPTH);
        terminal.advance(&b"\x1b[<u".repeat(KEYBOARD_STACK_MAX_DEPTH));
        assert_eq!(terminal.mode().kitty_flags, 1);
        terminal.advance(b"\x1b[<u");
        assert_eq!(terminal.mode().kitty_flags, 0);
    }
}
