mod pty;
mod search;
#[cfg(test)]
mod snapshot;
#[cfg(test)]
pub mod vt;

use std::fmt;
use std::sync::Arc;

use alacritty_terminal::event::{Event as TermEvent, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, GridIterator, Scroll as TermScroll};
use alacritty_terminal::index::{Column, Line, Point as TermPoint, Side as TermSide};
use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::{Cell as TermCell, Flags, Hyperlink as TermHyperlink};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{self, Osc52, Term, TermMode, point_to_viewport};
use alacritty_terminal::vte::ansi::{self, ClearMode, CursorStyle, Handler, Processor};
use parking_lot::MutexGuard;

pub use pty::{Command, Pty};
pub use search::{Match, Regex};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Point {
    pub line: i32,
    pub column: usize,
}

impl Point {
    pub fn new(line: i32, column: usize) -> Self {
        Self { line, column }
    }

    fn to_term(self) -> TermPoint {
        TermPoint::new(Line(self.line), Column(self.column))
    }

    fn from_term(point: TermPoint) -> Self {
        Self::new(point.line.0, point.column.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    fn to_term(self) -> TermSide {
        match self {
            Side::Left => TermSide::Left,
            Side::Right => TermSide::Right,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionKind {
    Simple,
    Word,
    Lines,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    Delta(i32),
    PageUp,
    PageDown,
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Underline,
    Beam,
    HollowBlock,
    Hidden,
}

impl CursorShape {
    fn to_term(self) -> ansi::CursorShape {
        match self {
            CursorShape::Block => ansi::CursorShape::Block,
            CursorShape::Underline => ansi::CursorShape::Underline,
            CursorShape::Beam => ansi::CursorShape::Beam,
            CursorShape::HollowBlock => ansi::CursorShape::HollowBlock,
            CursorShape::Hidden => ansi::CursorShape::Hidden,
        }
    }

    fn from_term(shape: ansi::CursorShape) -> Self {
        match shape {
            ansi::CursorShape::Block => CursorShape::Block,
            ansi::CursorShape::Underline => CursorShape::Underline,
            ansi::CursorShape::Beam => CursorShape::Beam,
            ansi::CursorShape::HollowBlock => CursorShape::HollowBlock,
            ansi::CursorShape::Hidden => CursorShape::Hidden,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    fn from_term(rgb: ansi::Rgb) -> Self {
        Self { r: rgb.r, g: rgb.g, b: rgb.b }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Color {
    Rgb(Rgb),
    Indexed(usize),
}

impl Color {
    fn from_term(color: ansi::Color) -> Self {
        match color {
            ansi::Color::Spec(rgb) => Color::Rgb(Rgb::from_term(rgb)),
            ansi::Color::Named(named) => Color::Indexed(named as usize),
            ansi::Color::Indexed(index) => Color::Indexed(index as usize),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Palette(Colors);

impl Palette {
    #[cfg(test)]
    pub const SIZE: usize = term::color::COUNT;

    pub fn get(&self, index: usize) -> Option<Rgb> {
        self.0[index].map(Rgb::from_term)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mode {
    pub alt_screen: bool,
    pub app_cursor: bool,
    pub alternate_scroll: bool,
    pub bracketed_paste: bool,
    pub focus_reports: bool,
    pub mouse_clicks: bool,
    pub mouse_drag: bool,
    pub mouse_motion: bool,
    pub sgr_mouse: bool,
    pub kitty_flags: u8,
}

impl Mode {
    pub const KITTY_DISAMBIGUATE: u8 = 1;
    pub const KITTY_ALTERNATE_KEYS: u8 = 4;
    pub const KITTY_ALL_KEYS: u8 = 8;

    pub fn mouse_reporting(&self) -> bool {
        self.mouse_clicks || self.mouse_drag || self.mouse_motion
    }

    pub fn kitty_keys(&self) -> bool {
        self.kitty_flags & (Self::KITTY_DISAMBIGUATE | Self::KITTY_ALL_KEYS) != 0
    }

    fn from_term(mode: TermMode) -> Self {
        let kitty = [
            (TermMode::DISAMBIGUATE_ESC_CODES, Self::KITTY_DISAMBIGUATE),
            (TermMode::REPORT_EVENT_TYPES, 2),
            (TermMode::REPORT_ALTERNATE_KEYS, Self::KITTY_ALTERNATE_KEYS),
            (TermMode::REPORT_ALL_KEYS_AS_ESC, Self::KITTY_ALL_KEYS),
            (TermMode::REPORT_ASSOCIATED_TEXT, 16),
        ];
        Self {
            alt_screen: mode.contains(TermMode::ALT_SCREEN),
            app_cursor: mode.contains(TermMode::APP_CURSOR),
            alternate_scroll: mode.contains(TermMode::ALTERNATE_SCROLL),
            bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
            focus_reports: mode.contains(TermMode::FOCUS_IN_OUT),
            mouse_clicks: mode.contains(TermMode::MOUSE_REPORT_CLICK),
            mouse_drag: mode.contains(TermMode::MOUSE_DRAG),
            mouse_motion: mode.contains(TermMode::MOUSE_MOTION),
            sgr_mouse: mode.contains(TermMode::SGR_MOUSE),
            kitty_flags: kitty.iter().filter(|(flag, _)| mode.contains(*flag)).fold(0, |flags, (_, bit)| flags | bit),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridSize {
    pub columns: usize,
    pub lines: usize,
    pub cell_width: f32,
    pub cell_height: f32,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.lines
    }

    fn screen_lines(&self) -> usize {
        self.lines
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

impl GridSize {
    fn window_size(&self) -> WindowSize {
        WindowSize {
            num_lines: self.lines as u16,
            num_cols: self.columns as u16,
            cell_width: self.cell_width as u16,
            cell_height: self.cell_height as u16,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub scrollback: usize,
    pub cursor_shape: CursorShape,
    pub cursor_blinks: bool,
    pub clipboard_read: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { scrollback: 10_000, cursor_shape: CursorShape::Block, cursor_blinks: false, clipboard_read: false }
    }
}

impl Settings {
    fn to_term(self) -> term::Config {
        term::Config {
            scrolling_history: self.scrollback,
            default_cursor_style: CursorStyle { shape: self.cursor_shape.to_term(), blinking: self.cursor_blinks },
            osc52: if self.clipboard_read { Osc52::CopyPaste } else { Osc52::OnlyCopy },
            kitty_keyboard: true,
            ..term::Config::default()
        }
    }
}

#[derive(Clone)]
pub struct Reply<T>(Arc<dyn Fn(T) -> String + Send + Sync>);

impl<T> Reply<T> {
    fn new(format: impl Fn(T) -> String + Send + Sync + 'static) -> Self {
        Self(Arc::new(format))
    }

    pub fn answer(&self, value: T) -> String {
        (self.0)(value)
    }
}

impl<T> fmt::Debug for Reply<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Reply")
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    Wakeup,
    CursorBlinkingChange,
    Title(String),
    ResetTitle,
    Bell,
    Exit,
    PtyWrite(String),
    ClipboardStore(String),
    ClipboardLoad(Reply<String>),
    ColorRequest(usize, Reply<Rgb>),
    TextAreaSizeRequest(Reply<GridSize>),
}

impl Event {
    fn from_term(event: TermEvent) -> Option<Self> {
        Some(match event {
            TermEvent::Wakeup => Event::Wakeup,
            TermEvent::CursorBlinkingChange => Event::CursorBlinkingChange,
            TermEvent::Title(title) => Event::Title(title),
            TermEvent::ResetTitle => Event::ResetTitle,
            TermEvent::Bell => Event::Bell,
            TermEvent::Exit | TermEvent::ChildExit(_) => Event::Exit,
            TermEvent::PtyWrite(text) => Event::PtyWrite(text),
            TermEvent::ClipboardStore(_, text) => Event::ClipboardStore(text),
            TermEvent::ClipboardLoad(_, format) => Event::ClipboardLoad(Reply::new(move |text: String| format(&text))),
            TermEvent::ColorRequest(index, format) => Event::ColorRequest(
                index,
                Reply::new(move |color: Rgb| format(ansi::Rgb { r: color.r, g: color.g, b: color.b })),
            ),
            TermEvent::TextAreaSizeRequest(format) => {
                Event::TextAreaSizeRequest(Reply::new(move |size: GridSize| format(size.window_size())))
            }
            TermEvent::MouseCursorDirty => return None,
        })
    }
}

trait EventSink: Fn(Event) + Send {
    fn clone_box(&self) -> Box<dyn EventSink>;
}

impl<F: Fn(Event) + Send + Clone + 'static> EventSink for F {
    fn clone_box(&self) -> Box<dyn EventSink> {
        Box::new(self.clone())
    }
}

struct Listener(Box<dyn EventSink>);

impl Clone for Listener {
    fn clone(&self) -> Self {
        Self(self.0.clone_box())
    }
}

impl EventListener for Listener {
    fn send_event(&self, event: TermEvent) {
        if let Some(event) = Event::from_term(event) {
            (self.0)(event);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hyperlink(TermHyperlink);

impl Hyperlink {
    pub fn uri(&self) -> &str {
        self.0.uri()
    }
}

#[derive(Clone, Copy)]
pub struct Cell<'a>(&'a TermCell);

impl<'a> Cell<'a> {
    pub fn character(&self) -> char {
        self.0.c
    }

    pub fn zerowidth(&self) -> &'a [char] {
        self.0.zerowidth().unwrap_or_default()
    }

    pub fn foreground(&self) -> Color {
        Color::from_term(self.0.fg)
    }

    pub fn background(&self) -> Color {
        Color::from_term(self.0.bg)
    }

    pub fn underline_color(&self) -> Option<Color> {
        self.0.underline_color().map(Color::from_term)
    }

    pub fn hyperlink(&self) -> Option<Hyperlink> {
        self.0.hyperlink().map(Hyperlink)
    }

    pub fn is_blank(&self) -> bool {
        self.0.c == ' ' || self.0.c == '\0'
    }

    pub fn is_wide(&self) -> bool {
        self.0.flags.contains(Flags::WIDE_CHAR)
    }

    pub fn is_spacer(&self) -> bool {
        self.0.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
    }

    pub fn wraps(&self) -> bool {
        self.0.flags.contains(Flags::WRAPLINE)
    }

    pub fn bold(&self) -> bool {
        self.0.flags.contains(Flags::BOLD)
    }

    pub fn italic(&self) -> bool {
        self.0.flags.contains(Flags::ITALIC)
    }

    pub fn dim(&self) -> bool {
        self.0.flags.contains(Flags::DIM)
    }

    pub fn inverse(&self) -> bool {
        self.0.flags.contains(Flags::INVERSE)
    }

    pub fn hidden(&self) -> bool {
        self.0.flags.contains(Flags::HIDDEN)
    }

    pub fn underlined(&self) -> bool {
        self.0.flags.intersects(Flags::ALL_UNDERLINES)
    }

    pub fn double_underline(&self) -> bool {
        self.0.flags.contains(Flags::DOUBLE_UNDERLINE)
    }

    pub fn strikeout(&self) -> bool {
        self.0.flags.contains(Flags::STRIKEOUT)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub viewport: Option<(usize, usize)>,
    pub shape: CursorShape,
    pub blinking: bool,
}

pub struct VisibleCell<'a> {
    pub point: Point,
    pub line: usize,
    pub column: usize,
    pub cell: Cell<'a>,
    pub selected: bool,
}

pub struct VisibleCells<'a> {
    cells: GridIterator<'a, TermCell>,
    selection: Option<SelectionRange>,
    cursor_point: TermPoint,
    cursor_shape: ansi::CursorShape,
    display_offset: usize,
    lines: usize,
}

impl<'a> Iterator for VisibleCells<'a> {
    type Item = VisibleCell<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let indexed = self.cells.next()?;
            let Some(viewport) = point_to_viewport(self.display_offset, indexed.point) else { continue };
            if viewport.line >= self.lines {
                continue;
            }
            let selected = self
                .selection
                .is_some_and(|selection| selection.contains_cell(&indexed, self.cursor_point, self.cursor_shape));
            return Some(VisibleCell {
                point: Point::from_term(indexed.point),
                line: viewport.line,
                column: viewport.column.0,
                cell: Cell(indexed.cell),
                selected,
            });
        }
    }
}

pub struct Renderable<'a> {
    pub cursor: Cursor,
    pub display_offset: usize,
    pub palette: Palette,
    pub cells: VisibleCells<'a>,
}

#[derive(Default)]
pub struct Parser(Processor);

impl Parser {
    pub fn advance(&mut self, emulator: &Emulator, bytes: &[u8]) {
        self.0.advance(&mut *emulator.term.lock(), bytes);
    }

    #[cfg(test)]
    pub fn flush(&mut self, emulator: &Emulator) {
        self.0.stop_sync(&mut *emulator.term.lock());
    }
}

pub struct Emulator {
    term: Arc<FairMutex<Term<Listener>>>,
    listener: Listener,
}

impl Emulator {
    pub fn new(settings: &Settings, size: GridSize, events: impl Fn(Event) + Send + Clone + 'static) -> Self {
        let listener = Listener(Box::new(events));
        let term = Term::new(settings.to_term(), &size, listener.clone());
        Self { term: Arc::new(FairMutex::new(term)), listener }
    }

    #[cfg(test)]
    pub fn headless(columns: usize, lines: usize) -> Self {
        Self::new(&Settings::default(), GridSize { columns, lines, cell_width: 10.0, cell_height: 20.0 }, |_| {})
    }

    pub fn lock(&self) -> Screen<'_> {
        Screen(self.term.lock())
    }

    pub fn feed(&self, bytes: &[u8]) {
        Parser::default().advance(self, bytes);
    }

    pub fn resize(&self, size: GridSize) {
        self.term.lock().resize(size);
    }
}

pub struct Screen<'a>(MutexGuard<'a, Term<Listener>>);

impl Screen<'_> {
    pub fn mode(&self) -> Mode {
        Mode::from_term(*self.0.mode())
    }

    pub fn columns(&self) -> usize {
        self.0.columns()
    }

    pub fn screen_lines(&self) -> usize {
        self.0.screen_lines()
    }

    pub fn last_column(&self) -> usize {
        self.0.grid().last_column().0
    }

    pub fn topmost_line(&self) -> i32 {
        self.0.grid().topmost_line().0
    }

    pub fn bottommost_line(&self) -> i32 {
        self.0.grid().bottommost_line().0
    }

    pub fn display_offset(&self) -> usize {
        self.0.grid().display_offset()
    }

    pub fn point_at(&self, line: usize, column: usize) -> Point {
        Point::new(line as i32 - self.display_offset() as i32, column)
    }

    pub fn cursor_point(&self) -> Point {
        Point::from_term(self.0.grid().cursor.point)
    }

    pub fn cell(&self, point: Point) -> Cell<'_> {
        Cell(&self.0.grid()[Line(point.line)][Column(point.column)])
    }

    pub fn wraps(&self, line: i32) -> bool {
        self.cell(Point::new(line, self.last_column())).wraps()
    }

    pub fn text(&self, start: Point, end: Point) -> String {
        self.0.bounds_to_string(start.to_term(), end.to_term())
    }

    pub fn palette(&self) -> Palette {
        Palette(*self.0.colors())
    }

    pub fn renderable(&self) -> Renderable<'_> {
        let content = self.0.renderable_content();
        let cursor = Cursor {
            viewport: point_to_viewport(content.display_offset, content.cursor.point).map(|point| (point.line, point.column.0)),
            shape: CursorShape::from_term(content.cursor.shape),
            blinking: self.0.cursor_style().blinking,
        };
        Renderable {
            cursor,
            display_offset: content.display_offset,
            palette: Palette(*content.colors),
            cells: VisibleCells {
                cells: content.display_iter,
                selection: content.selection,
                cursor_point: content.cursor.point,
                cursor_shape: content.cursor.shape,
                display_offset: content.display_offset,
                lines: self.0.screen_lines(),
            },
        }
    }

    pub fn has_selection(&self) -> bool {
        self.0.selection.as_ref().is_some_and(|selection| !selection.is_empty())
    }

    pub fn selection_text(&self) -> Option<String> {
        self.0.selection_to_string()
    }

    pub fn word_at(&self, point: Point) -> Option<(Point, Point)> {
        let range = Selection::new(SelectionType::Semantic, point.to_term(), TermSide::Left).to_range(&*self.0)?;
        Some((Point::from_term(range.start), Point::from_term(range.end)))
    }

    pub fn select(&mut self, kind: SelectionKind, point: Point, side: Side) {
        let kind = match kind {
            SelectionKind::Simple => SelectionType::Simple,
            SelectionKind::Word => SelectionType::Semantic,
            SelectionKind::Lines => SelectionType::Lines,
        };
        self.0.selection = Some(Selection::new(kind, point.to_term(), side.to_term()));
    }

    pub fn extend_selection(&mut self, point: Point, side: Side) {
        if let Some(selection) = self.0.selection.as_mut() {
            selection.update(point.to_term(), side.to_term());
        }
    }

    pub fn select_all(&mut self) {
        self.select(SelectionKind::Simple, Point::new(self.topmost_line(), 0), Side::Left);
        self.extend_selection(Point::new(self.bottommost_line(), self.last_column()), Side::Right);
    }

    pub fn select_lines(&mut self, first: i32, last: i32) {
        self.select(SelectionKind::Lines, Point::new(first, 0), Side::Left);
        self.extend_selection(Point::new(last, self.last_column()), Side::Right);
    }

    pub fn clear_selection(&mut self) {
        self.0.selection = None;
    }

    pub fn scroll(&mut self, scroll: Scroll) {
        self.0.scroll_display(match scroll {
            Scroll::Delta(lines) => TermScroll::Delta(lines),
            Scroll::PageUp => TermScroll::PageUp,
            Scroll::PageDown => TermScroll::PageDown,
            Scroll::Top => TermScroll::Top,
            Scroll::Bottom => TermScroll::Bottom,
        });
    }

    pub fn scroll_to(&mut self, point: Point) {
        self.0.scroll_to_point(point.to_term());
    }

    pub fn clear_scrollback(&mut self) {
        self.0.clear_screen(ClearMode::Saved);
    }

    pub fn reset_cursor_style(&mut self) {
        self.0.set_cursor_style(None);
    }

    pub fn set_focused(&mut self, focused: bool) {
        self.0.is_focused = focused;
    }

    pub fn configure(&mut self, settings: &Settings) {
        self.0.set_options(settings.to_term());
    }
}
