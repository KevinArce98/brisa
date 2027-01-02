mod event_loop;
mod fair_mutex;
#[cfg(test)]
mod fuzz;
mod pty;
mod search;
#[cfg(test)]
mod snapshot;
mod tty;
pub mod vt;

use std::fmt;
use std::sync::Arc;

#[cfg(test)]
use alacritty_terminal::event::{Event as TermEvent, EventListener, WindowSize};
#[cfg(test)]
use alacritty_terminal::grid::{Dimensions, GridIterator, Scroll as TermScroll};
#[cfg(test)]
use alacritty_terminal::index::{Column, Line, Point as TermPoint, Side as TermSide};
#[cfg(test)]
use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};
#[cfg(test)]
use alacritty_terminal::term::cell::{Cell as TermCell, Flags, Hyperlink as TermHyperlink};
#[cfg(test)]
use alacritty_terminal::term::color::Colors;
#[cfg(test)]
use alacritty_terminal::term::{self, Osc52, Term, TermMode, point_to_viewport};
#[cfg(test)]
use alacritty_terminal::vte::ansi::{self, ClearMode, CursorStyle, Handler, Processor};
use parking_lot::MutexGuard;

use self::fair_mutex::FairMutex;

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

    #[cfg(test)]
    fn to_term(self) -> TermPoint {
        TermPoint::new(Line(self.line), Column(self.column))
    }

    #[cfg(test)]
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
    #[cfg(test)]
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
    #[cfg(test)]
    fn to_term(self) -> ansi::CursorShape {
        match self {
            CursorShape::Block => ansi::CursorShape::Block,
            CursorShape::Underline => ansi::CursorShape::Underline,
            CursorShape::Beam => ansi::CursorShape::Beam,
            CursorShape::HollowBlock => ansi::CursorShape::HollowBlock,
            CursorShape::Hidden => ansi::CursorShape::Hidden,
        }
    }

    #[cfg(test)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Underline {
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    #[cfg(test)]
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
    #[cfg(test)]
    fn from_term(color: ansi::Color) -> Self {
        match color {
            ansi::Color::Spec(rgb) => Color::Rgb(Rgb::from_term(rgb)),
            ansi::Color::Named(named) => Color::Indexed(named as usize),
            ansi::Color::Indexed(index) => Color::Indexed(index as usize),
        }
    }
}

const PALETTE_COLORS: usize = 269;

#[derive(Clone, Copy, PartialEq)]
pub struct Palette([Option<Rgb>; PALETTE_COLORS]);

impl Default for Palette {
    fn default() -> Self {
        Self([None; PALETTE_COLORS])
    }
}

impl Palette {
    #[cfg(test)]
    pub const SIZE: usize = PALETTE_COLORS;

    pub fn get(&self, index: usize) -> Option<Rgb> {
        self.0[index]
    }

    #[cfg(test)]
    fn from_term(colors: &Colors) -> Self {
        let mut palette = Self::default();
        for (index, slot) in palette.0.iter_mut().enumerate() {
            *slot = colors[index].map(Rgb::from_term);
        }
        palette
    }

    fn from_native(terminal: &vt::Terminal) -> Self {
        let mut palette = Self::default();
        for (index, slot) in palette.0.iter_mut().enumerate() {
            *slot = terminal.palette(index);
        }
        palette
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
    pub utf8_mouse: bool,
    pub synchronized: bool,
    pub kitty_flags: u8,
    pub modify_other_keys: u8,
}

impl Mode {
    pub const KITTY_DISAMBIGUATE: u8 = 1;
    pub const KITTY_EVENT_TYPES: u8 = 2;
    pub const KITTY_ALTERNATE_KEYS: u8 = 4;
    pub const KITTY_ALL_KEYS: u8 = 8;
    pub const KITTY_ASSOCIATED_TEXT: u8 = 16;

    pub fn mouse_reporting(&self) -> bool {
        self.mouse_clicks || self.mouse_drag || self.mouse_motion
    }

    #[cfg(test)]
    fn from_term(mode: TermMode) -> Self {
        let kitty = [
            (TermMode::DISAMBIGUATE_ESC_CODES, Self::KITTY_DISAMBIGUATE),
            (TermMode::REPORT_EVENT_TYPES, Self::KITTY_EVENT_TYPES),
            (TermMode::REPORT_ALTERNATE_KEYS, Self::KITTY_ALTERNATE_KEYS),
            (TermMode::REPORT_ALL_KEYS_AS_ESC, Self::KITTY_ALL_KEYS),
            (TermMode::REPORT_ASSOCIATED_TEXT, Self::KITTY_ASSOCIATED_TEXT),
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
            utf8_mouse: mode.contains(TermMode::UTF8_MOUSE),
            synchronized: false,
            kitty_flags: kitty.iter().filter(|(flag, _)| mode.contains(*flag)).fold(0, |flags, (_, bit)| flags | bit),
            modify_other_keys: 0,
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

#[cfg(test)]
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
    #[cfg(test)]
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
    pub clipboard_write: bool,
    pub grapheme_clustering: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            scrollback: 10_000,
            cursor_shape: CursorShape::Block,
            cursor_blinks: false,
            clipboard_read: false,
            clipboard_write: true,
            grapheme_clustering: false,
        }
    }
}

impl Settings {
    #[cfg(test)]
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
    DeleteImages { links: Vec<String>, free: bool },
}

impl Event {
    #[cfg(test)]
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
            TermEvent::ColorRequest(index, format) => {
                Event::ColorRequest(index, Reply::new(move |color: Rgb| format(ansi::Rgb { r: color.r, g: color.g, b: color.b })))
            }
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

#[cfg(test)]
impl EventListener for Listener {
    fn send_event(&self, event: TermEvent) {
        if let Some(event) = Event::from_term(event) {
            (self.0)(event);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hyperlink(HyperlinkKind);

#[derive(Clone, Debug, PartialEq, Eq)]
enum HyperlinkKind {
    #[cfg(test)]
    Alacritty(TermHyperlink),
    Native(u32, String),
}

impl Hyperlink {
    pub fn uri(&self) -> &str {
        match &self.0 {
            #[cfg(test)]
            HyperlinkKind::Alacritty(link) => link.uri(),
            HyperlinkKind::Native(_, uri) => uri,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Cell<'a>(CellKind<'a>);

#[derive(Clone, Copy)]
enum CellKind<'a> {
    #[cfg(test)]
    Alacritty(&'a TermCell),
    Native(vt::CellRef<'a>),
}

impl<'a> Cell<'a> {
    pub fn character(&self) -> char {
        match self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => cell.c,
            CellKind::Native(cell) => cell.character(),
        }
    }

    pub fn zerowidth(&self) -> &'a [char] {
        match self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => cell.zerowidth().unwrap_or_default(),
            CellKind::Native(cell) => cell.zerowidth(),
        }
    }

    pub fn foreground(&self) -> Color {
        match self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => Color::from_term(cell.fg),
            CellKind::Native(cell) => cell.foreground(),
        }
    }

    pub fn background(&self) -> Color {
        match self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => Color::from_term(cell.bg),
            CellKind::Native(cell) => cell.background(),
        }
    }

    pub fn underline_color(&self) -> Option<Color> {
        match self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => cell.underline_color().map(Color::from_term),
            CellKind::Native(cell) => cell.underline_color(),
        }
    }

    pub fn hyperlink(&self) -> Option<Hyperlink> {
        match self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => cell.hyperlink().map(|link| Hyperlink(HyperlinkKind::Alacritty(link))),
            CellKind::Native(cell) => cell.hyperlink().map(|uri| Hyperlink(HyperlinkKind::Native(cell.hyperlink_id(), uri.to_string()))),
        }
    }

    pub fn is_blank(&self) -> bool {
        let character = self.character();
        character == ' ' || character == '\0'
    }

    pub fn is_wide(&self) -> bool {
        match self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => cell.flags.contains(Flags::WIDE_CHAR),
            CellKind::Native(cell) => cell.is_wide(),
        }
    }

    pub fn is_spacer(&self) -> bool {
        match self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER),
            CellKind::Native(cell) => cell.is_spacer(),
        }
    }

    #[cfg(test)]
    pub fn wraps(&self) -> bool {
        match self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => cell.flags.contains(Flags::WRAPLINE),
            CellKind::Native(cell) => cell.wraps(),
        }
    }

    pub fn bold(&self) -> bool {
        match &self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => cell.flags.contains(Flags::BOLD),
            CellKind::Native(cell) => cell.bold(),
        }
    }

    pub fn italic(&self) -> bool {
        match &self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => cell.flags.contains(Flags::ITALIC),
            CellKind::Native(cell) => cell.italic(),
        }
    }

    pub fn dim(&self) -> bool {
        match &self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => cell.flags.contains(Flags::DIM),
            CellKind::Native(cell) => cell.dim(),
        }
    }

    pub fn inverse(&self) -> bool {
        match &self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => cell.flags.contains(Flags::INVERSE),
            CellKind::Native(cell) => cell.inverse(),
        }
    }

    pub fn hidden(&self) -> bool {
        match &self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => cell.flags.contains(Flags::HIDDEN),
            CellKind::Native(cell) => cell.hidden(),
        }
    }

    pub fn underlined(&self) -> bool {
        self.underline() != Underline::None
    }

    pub fn underline(&self) -> Underline {
        match &self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => [
                (Flags::DOUBLE_UNDERLINE, Underline::Double),
                (Flags::UNDERCURL, Underline::Curly),
                (Flags::DOTTED_UNDERLINE, Underline::Dotted),
                (Flags::DASHED_UNDERLINE, Underline::Dashed),
                (Flags::UNDERLINE, Underline::Single),
            ]
            .into_iter()
            .find(|(flag, _)| cell.flags.contains(*flag))
            .map_or(Underline::None, |(_, underline)| underline),
            CellKind::Native(cell) => cell.underline(),
        }
    }

    pub fn strikeout(&self) -> bool {
        match &self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => cell.flags.contains(Flags::STRIKEOUT),
            CellKind::Native(cell) => cell.strikeout(),
        }
    }

    pub fn hyperlink_uri(&self) -> Option<std::borrow::Cow<'a, str>> {
        match self.0 {
            #[cfg(test)]
            CellKind::Alacritty(cell) => cell.hyperlink().map(|link| std::borrow::Cow::Owned(link.uri().to_string())),
            CellKind::Native(cell) => cell.hyperlink().map(std::borrow::Cow::Borrowed),
        }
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

pub struct VisibleCells<'a>(VisibleKind<'a>);

enum VisibleKind<'a> {
    #[cfg(test)]
    Alacritty(AlacrittyCells<'a>),
    Native(NativeCells<'a>),
}

#[cfg(test)]
struct AlacrittyCells<'a> {
    cells: GridIterator<'a, TermCell>,
    selection: Option<SelectionRange>,
    cursor_point: TermPoint,
    cursor_shape: ansi::CursorShape,
    display_offset: usize,
    lines: usize,
}

struct NativeCells<'a> {
    terminal: &'a vt::Terminal,
    display_offset: usize,
    lines: usize,
    columns: usize,
    line: usize,
    column: usize,
    selection: Option<vt::selection::SelectionRange>,
    cursor_point: Point,
    cursor_shape: CursorShape,
}

impl VisibleCells<'_> {
    pub fn skip_rest_of_line(&mut self) {
        match &mut self.0 {
            #[cfg(test)]
            VisibleKind::Alacritty(_) => {}
            VisibleKind::Native(cells) => cells.column = cells.columns,
        }
    }
}

impl<'a> Iterator for VisibleCells<'a> {
    type Item = VisibleCell<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        match &mut self.0 {
            #[cfg(test)]
            VisibleKind::Alacritty(cells) => cells.next(),
            VisibleKind::Native(cells) => cells.next(),
        }
    }
}

#[cfg(test)]
impl<'a> AlacrittyCells<'a> {
    fn next(&mut self) -> Option<VisibleCell<'a>> {
        loop {
            let indexed = self.cells.next()?;
            let Some(viewport) = point_to_viewport(self.display_offset, indexed.point) else { continue };
            if viewport.line >= self.lines {
                continue;
            }
            let selected = self.selection.is_some_and(|selection| selection.contains_cell(&indexed, self.cursor_point, self.cursor_shape));
            return Some(VisibleCell {
                point: Point::from_term(indexed.point),
                line: viewport.line,
                column: viewport.column.0,
                cell: Cell(CellKind::Alacritty(indexed.cell)),
                selected,
            });
        }
    }
}

impl<'a> NativeCells<'a> {
    fn next(&mut self) -> Option<VisibleCell<'a>> {
        if self.column == self.columns {
            self.column = 0;
            self.line += 1;
        }
        if self.line >= self.lines {
            return None;
        }
        let point = Point::new(self.line as i32 - self.display_offset as i32, self.column);
        let native = self.terminal.cell(point);
        let selected =
            self.selection.is_some_and(|selection| selection.contains_cell(point, native.is_wide(), self.cursor_point, self.cursor_shape));
        let cell = VisibleCell { point, line: self.line, column: self.column, cell: Cell(CellKind::Native(native)), selected };
        self.column += 1;
        Some(cell)
    }
}

pub struct Renderable<'a> {
    pub cursor: Cursor,
    pub display_offset: usize,
    pub palette: Palette,
    pub cells: VisibleCells<'a>,
}

#[derive(Default)]
pub struct Parser {
    #[cfg(test)]
    processor: Processor,
}

impl Parser {
    pub fn advance(&mut self, emulator: &Emulator, bytes: &[u8]) {
        match &emulator.backend {
            #[cfg(test)]
            Backend::Alacritty { term, .. } => self.processor.advance(&mut *term.lock(), bytes),
            Backend::Native { terminal, listener } => {
                let events = {
                    let mut terminal = terminal.lock();
                    terminal.advance(bytes);
                    terminal.take_events()
                };
                for event in events {
                    (listener.0)(event);
                }
            }
        }
    }

    #[cfg(test)]
    pub fn flush(&mut self, emulator: &Emulator) {
        if let Backend::Alacritty { term, .. } = &emulator.backend {
            self.processor.stop_sync(&mut *term.lock());
        }
    }
}

#[derive(Clone)]
pub struct Emulator {
    backend: Backend,
}

#[derive(Clone)]
enum Backend {
    #[cfg(test)]
    Alacritty {
        term: Arc<FairMutex<Term<Listener>>>,
    },
    Native {
        terminal: Arc<FairMutex<vt::Terminal>>,
        listener: Listener,
    },
}

impl Emulator {
    pub fn new(settings: &Settings, size: GridSize, events: impl Fn(Event) + Send + Clone + 'static) -> Self {
        let listener = Listener(Box::new(events));
        Self { backend: Backend::Native { terminal: Arc::new(FairMutex::new(vt::Terminal::new(settings, size))), listener } }
    }

    #[cfg(test)]
    pub fn alacritty(settings: &Settings, size: GridSize, events: impl Fn(Event) + Send + Clone + 'static) -> Self {
        let term = Term::new(settings.to_term(), &size, Listener(Box::new(events)));
        Self { backend: Backend::Alacritty { term: Arc::new(FairMutex::new(term)) } }
    }

    #[cfg(test)]
    pub fn headless(columns: usize, lines: usize) -> Self {
        Self::new(&Settings::default(), GridSize { columns, lines, cell_width: 10.0, cell_height: 20.0 }, |_| {})
    }

    #[cfg(test)]
    pub fn alacritty_headless(columns: usize, lines: usize) -> Self {
        Self::alacritty(&Settings::default(), GridSize { columns, lines, cell_width: 10.0, cell_height: 20.0 }, |_| {})
    }

    pub fn lock(&self) -> Screen<'_> {
        Screen(match &self.backend {
            #[cfg(test)]
            Backend::Alacritty { term, .. } => ScreenKind::Alacritty(term.lock()),
            Backend::Native { terminal, listener } => ScreenKind::Native(terminal.lock(), listener),
        })
    }

    pub fn feed(&self, bytes: &[u8]) {
        Parser::default().advance(self, bytes);
    }

    pub fn resize(&self, size: GridSize) {
        match &self.backend {
            #[cfg(test)]
            Backend::Alacritty { term, .. } => term.lock().resize(size),
            Backend::Native { terminal, .. } => terminal.lock().resize(size),
        }
    }
}

pub struct Screen<'a>(ScreenKind<'a>);

enum ScreenKind<'a> {
    #[cfg(test)]
    Alacritty(MutexGuard<'a, Term<Listener>>),
    Native(MutexGuard<'a, vt::Terminal>, &'a Listener),
}

impl Screen<'_> {
    #[cfg(test)]
    pub(in crate::emulator) fn alacritty(&self) -> &Term<Listener> {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => term,
            ScreenKind::Native(..) => panic!("this screen runs on Brisa's core"),
        }
    }

    #[cfg(test)]
    pub(in crate::emulator) fn alacritty_mut(&mut self) -> &mut Term<Listener> {
        match &mut self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => term,
            ScreenKind::Native(..) => panic!("this screen runs on Brisa's core"),
        }
    }

    fn send_native_events(&mut self) {
        match &mut self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(_) => {}
            ScreenKind::Native(terminal, listener) => {
                for event in terminal.take_events() {
                    (listener.0)(event);
                }
            }
        }
    }

    pub fn mode(&self) -> Mode {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => Mode::from_term(*term.mode()),
            ScreenKind::Native(terminal, _) => terminal.mode(),
        }
    }

    pub fn columns(&self) -> usize {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => term.columns(),
            ScreenKind::Native(terminal, _) => terminal.columns(),
        }
    }

    pub fn screen_lines(&self) -> usize {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => term.screen_lines(),
            ScreenKind::Native(terminal, _) => terminal.screen_lines(),
        }
    }

    pub fn last_column(&self) -> usize {
        self.columns() - 1
    }

    pub fn topmost_line(&self) -> i32 {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => term.grid().topmost_line().0,
            ScreenKind::Native(terminal, _) => terminal.topmost_line(),
        }
    }

    pub fn bottommost_line(&self) -> i32 {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => term.grid().bottommost_line().0,
            ScreenKind::Native(terminal, _) => terminal.bottommost_line(),
        }
    }

    pub fn display_offset(&self) -> usize {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => term.grid().display_offset(),
            ScreenKind::Native(terminal, _) => terminal.display_offset(),
        }
    }

    pub fn point_at(&self, line: usize, column: usize) -> Point {
        Point::new(line as i32 - self.display_offset() as i32, column)
    }

    pub fn cursor_point(&self) -> Point {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => Point::from_term(term.grid().cursor.point),
            ScreenKind::Native(terminal, _) => terminal.cursor_point(),
        }
    }

    pub fn cell(&self, point: Point) -> Cell<'_> {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => Cell(CellKind::Alacritty(&term.grid()[Line(point.line)][Column(point.column)])),
            ScreenKind::Native(terminal, _) => Cell(CellKind::Native(terminal.cell(point))),
        }
    }

    pub fn wraps(&self, line: i32) -> bool {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(_) => self.cell(Point::new(line, self.last_column())).wraps(),
            ScreenKind::Native(terminal, _) => terminal.wraps(line),
        }
    }

    pub fn text(&self, start: Point, end: Point) -> String {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => term.bounds_to_string(start.to_term(), end.to_term()),
            ScreenKind::Native(terminal, _) => vt::selection::bounds_to_string(terminal, start, end),
        }
    }

    pub fn palette(&self) -> Palette {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => Palette::from_term(term.colors()),
            ScreenKind::Native(terminal, _) => Palette::from_native(terminal),
        }
    }

    pub fn renderable(&self) -> Renderable<'_> {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => {
                let content = term.renderable_content();
                let cursor = Cursor {
                    viewport: point_to_viewport(content.display_offset, content.cursor.point).map(|point| (point.line, point.column.0)),
                    shape: CursorShape::from_term(content.cursor.shape),
                    blinking: term.cursor_style().blinking,
                };
                Renderable {
                    cursor,
                    display_offset: content.display_offset,
                    palette: Palette::from_term(content.colors),
                    cells: VisibleCells(VisibleKind::Alacritty(AlacrittyCells {
                        cells: content.display_iter,
                        selection: content.selection,
                        cursor_point: content.cursor.point,
                        cursor_shape: content.cursor.shape,
                        display_offset: content.display_offset,
                        lines: term.screen_lines(),
                    })),
                }
            }
            ScreenKind::Native(terminal, _) => {
                let display_offset = terminal.display_offset();
                let point = terminal.rendered_cursor_point();
                let shape = terminal.cursor_shape();
                let viewport = usize::try_from(point.line + display_offset as i32).ok().map(|line| (line, point.column));
                Renderable {
                    cursor: Cursor { viewport, shape, blinking: terminal.cursor_blinking() },
                    display_offset,
                    palette: Palette::from_native(terminal),
                    cells: VisibleCells(VisibleKind::Native(NativeCells {
                        terminal,
                        display_offset,
                        lines: terminal.screen_lines(),
                        columns: terminal.columns(),
                        line: 0,
                        column: 0,
                        selection: terminal.selection().and_then(|selection| selection.to_range(terminal)),
                        cursor_point: point,
                        cursor_shape: shape,
                    })),
                }
            }
        }
    }

    pub fn line_stamp(&self, line: i32) -> Option<u64> {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(_) => None,
            ScreenKind::Native(terminal, _) => Some(terminal.line_stamp(line)),
        }
    }

    pub fn selection_range(&self) -> Option<(Point, Point)> {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => {
                let range = term.selection.as_ref()?.to_range(&**term)?;
                Some((Point::from_term(range.start), Point::from_term(range.end)))
            }
            ScreenKind::Native(terminal, _) => {
                let range = terminal.selection()?.to_range(terminal)?;
                Some((range.start, range.end))
            }
        }
    }

    pub fn has_selection(&self) -> bool {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => term.selection.as_ref().is_some_and(|selection| !selection.is_empty()),
            ScreenKind::Native(terminal, _) => terminal.selection().is_some_and(|selection| !selection.is_empty()),
        }
    }

    pub fn selection_text(&self) -> Option<String> {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => term.selection_to_string(),
            ScreenKind::Native(terminal, _) => vt::selection::selection_to_string(terminal, terminal.selection()?),
        }
    }

    pub fn word_at(&self, point: Point) -> Option<(Point, Point)> {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => {
                let range = Selection::new(SelectionType::Semantic, point.to_term(), TermSide::Left).to_range(&**term)?;
                Some((Point::from_term(range.start), Point::from_term(range.end)))
            }
            ScreenKind::Native(terminal, _) => vt::selection::word_at(terminal, point),
        }
    }

    pub fn select(&mut self, kind: SelectionKind, point: Point, side: Side) {
        match &mut self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => {
                let kind = match kind {
                    SelectionKind::Simple => SelectionType::Simple,
                    SelectionKind::Word => SelectionType::Semantic,
                    SelectionKind::Lines => SelectionType::Lines,
                };
                term.selection = Some(Selection::new(kind, point.to_term(), side.to_term()));
            }
            ScreenKind::Native(terminal, _) => {
                let kind = match kind {
                    SelectionKind::Simple => vt::selection::SelectionType::Simple,
                    SelectionKind::Word => vt::selection::SelectionType::Semantic,
                    SelectionKind::Lines => vt::selection::SelectionType::Lines,
                };
                terminal.set_selection(Some(vt::selection::Selection::new(kind, point, side)));
            }
        }
    }

    pub fn extend_selection(&mut self, point: Point, side: Side) {
        match &mut self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => {
                if let Some(selection) = term.selection.as_mut() {
                    selection.update(point.to_term(), side.to_term());
                }
            }
            ScreenKind::Native(terminal, _) => {
                if let Some(selection) = terminal.selection_mut() {
                    selection.update(point, side);
                }
            }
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
        match &mut self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => term.selection = None,
            ScreenKind::Native(terminal, _) => terminal.set_selection(None),
        }
    }

    pub fn scroll(&mut self, scroll: Scroll) {
        match &mut self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => term.scroll_display(match scroll {
                Scroll::Delta(lines) => TermScroll::Delta(lines),
                Scroll::PageUp => TermScroll::PageUp,
                Scroll::PageDown => TermScroll::PageDown,
                Scroll::Top => TermScroll::Top,
                Scroll::Bottom => TermScroll::Bottom,
            }),
            ScreenKind::Native(terminal, _) => terminal.scroll_display(scroll),
        }
    }

    pub fn scroll_to(&mut self, point: Point) {
        match &mut self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => term.scroll_to_point(point.to_term()),
            ScreenKind::Native(terminal, _) => terminal.scroll_to_point(point),
        }
    }

    pub fn clear_scrollback(&mut self) {
        match &mut self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => term.clear_screen(ClearMode::Saved),
            ScreenKind::Native(terminal, _) => terminal.clear_scrollback(),
        }
    }

    pub fn reset_cursor_style(&mut self) {
        match &mut self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => term.set_cursor_style(None),
            ScreenKind::Native(terminal, _) => terminal.reset_cursor_style(),
        }
        self.send_native_events();
    }

    pub fn set_color_scheme(&mut self, dark: bool) {
        match &mut self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(_) => {}
            ScreenKind::Native(terminal, _) => terminal.set_color_scheme(dark),
        }
        self.send_native_events();
    }

    pub fn set_focused(&mut self, _focused: bool) {
        #[cfg(test)]
        if let ScreenKind::Alacritty(term) = &mut self.0 {
            term.is_focused = _focused;
        }
    }

    pub fn configure(&mut self, settings: &Settings) {
        match &mut self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(term) => term.set_options(settings.to_term()),
            ScreenKind::Native(terminal, _) => terminal.configure(settings),
        }
        self.send_native_events();
    }

    pub fn primary_topmost_line(&self) -> i32 {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(_) => self.topmost_line(),
            ScreenKind::Native(terminal, _) => terminal.primary_topmost_line(),
        }
    }

    pub fn primary_wraps(&self, line: i32) -> bool {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(_) => self.wraps(line),
            ScreenKind::Native(terminal, _) => terminal.primary_wraps(line),
        }
    }

    pub fn primary_cell(&self, point: Point) -> Cell<'_> {
        match &self.0 {
            #[cfg(test)]
            ScreenKind::Alacritty(_) => self.cell(point),
            ScreenKind::Native(terminal, _) => Cell(CellKind::Native(terminal.primary_cell(point))),
        }
    }
}
