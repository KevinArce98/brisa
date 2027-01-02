use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::emulator::vt::Terminal;
use crate::emulator::{
    Color, CursorShape, Emulator, Event, GridSize, Mode, Palette, Parser, Point, Rgb, Screen, Scroll, Settings, Underline,
};

const CORPUS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vt");
const UPDATE_VARIABLE: &str = "BRISA_UPDATE_SNAPSHOTS";
const NATIVE_UPDATE_VARIABLE: &str = "BRISA_UPDATE_NATIVE_SNAPSHOTS";
const DEFAULT_FOREGROUND: Color = Color::Indexed(256);
const DEFAULT_BACKGROUND: Color = Color::Indexed(257);

enum Step {
    Bytes(Vec<u8>),
    Resize(usize, usize),
}

struct Case {
    name: String,
    path: PathBuf,
    columns: usize,
    lines: usize,
    steps: Vec<Step>,
}

impl Case {
    fn snapshot_path(&self) -> PathBuf {
        self.path.with_file_name(format!("{}.snap", self.name))
    }
}

fn parse_size(text: &str) -> Option<(usize, usize)> {
    let (columns, lines) = text.trim().split_once('x')?;
    Some((columns.parse().ok()?, lines.parse().ok()?))
}

fn unescape(text: &str, output: &mut Vec<u8>) {
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            let mut encoded = [0; 4];
            output.extend_from_slice(character.encode_utf8(&mut encoded).as_bytes());
            continue;
        }
        match characters.next() {
            Some('e') => output.push(0x1b),
            Some('r') => output.push(b'\r'),
            Some('n') => output.push(b'\n'),
            Some('t') => output.push(b'\t'),
            Some('b') => output.push(0x08),
            Some('a') => output.push(0x07),
            Some('\\') => output.push(b'\\'),
            Some('x') => {
                let digits: String = characters.by_ref().take(2).collect();
                output.push(u8::from_str_radix(&digits, 16).unwrap_or_else(|_| panic!("bad escape \\x{digits}")));
            }
            other => panic!("unknown escape \\{}", other.map(String::from).unwrap_or_default()),
        }
    }
}

fn written_case(name: String, path: PathBuf, text: &str) -> Case {
    let mut size = None;
    let mut steps = Vec::new();
    let mut bytes = Vec::new();
    for line in text.lines() {
        let Some(directive) = line.strip_prefix('#') else {
            unescape(line, &mut bytes);
            continue;
        };
        let (keyword, argument) = directive.split_once(' ').unwrap_or((directive, ""));
        let (columns, lines) = parse_size(argument).unwrap_or_else(|| panic!("{name}: bad size in #{directive}"));
        match keyword {
            "size" => size = Some((columns, lines)),
            "resize" => {
                if !bytes.is_empty() {
                    steps.push(Step::Bytes(std::mem::take(&mut bytes)));
                }
                steps.push(Step::Resize(columns, lines));
            }
            other => panic!("{name}: unknown directive #{other}"),
        }
    }
    if !bytes.is_empty() {
        steps.push(Step::Bytes(bytes));
    }
    let (columns, lines) = size.unwrap_or_else(|| panic!("{name}: missing #size"));
    Case { name, path, columns, lines, steps }
}

fn recorded_case(name: String, path: PathBuf, bytes: Vec<u8>) -> Case {
    let (_, size) = name.rsplit_once('.').unwrap_or_else(|| panic!("{name}: recordings are named program.COLUMNSxLINES.bin"));
    let (columns, lines) = parse_size(size).unwrap_or_else(|| panic!("{name}: bad size"));
    Case { name, path, columns, lines, steps: vec![Step::Bytes(bytes)] }
}

fn corpus() -> Vec<Case> {
    let mut paths: Vec<PathBuf> =
        std::fs::read_dir(CORPUS).unwrap_or_else(|error| panic!("{CORPUS}: {error}")).map(|entry| entry.unwrap().path()).collect();
    paths.sort();
    let cases: Vec<Case> = paths
        .into_iter()
        .filter_map(|path| {
            let name = path.file_stem()?.to_str()?.to_string();
            match path.extension()?.to_str()? {
                "vt" => {
                    let text = std::fs::read_to_string(&path).unwrap();
                    Some(written_case(name, path, &text))
                }
                "bin" => {
                    let bytes = std::fs::read(&path).unwrap();
                    Some(recorded_case(name, path, bytes))
                }
                _ => None,
            }
        })
        .collect();
    assert!(!cases.is_empty(), "no cases in {CORPUS}");
    cases
}

fn grid(columns: usize, lines: usize) -> GridSize {
    GridSize { columns, lines, cell_width: 10.0, cell_height: 20.0 }
}

fn describe(event: Event, size: GridSize) -> Option<String> {
    Some(match event {
        Event::Title(title) => format!("title {title:?}"),
        Event::ResetTitle => "reset title".to_string(),
        Event::Bell => "bell".to_string(),
        Event::PtyWrite(text) => format!("reply {:?}", text.replace(env!("CARGO_PKG_VERSION"), "VERSION")),
        Event::ClipboardStore(text) => format!("clipboard store {text:?}"),
        Event::ClipboardLoad(reply) => format!("clipboard load {:?}", reply.answer("clip".to_string())),
        Event::ColorRequest(index, reply) => {
            format!("color request {index} {:?}", reply.answer(Rgb { r: 0x11, g: 0x22, b: 0x33 }))
        }
        Event::TextAreaSizeRequest(reply) => format!("size request {:?}", reply.answer(size)),
        Event::CursorBlinkingChange => "cursor blinking change".to_string(),
        Event::DeleteImages { links, free } => format!("delete images {links:?} free {free}"),
        Event::Wakeup | Event::Exit => return None,
    })
}

struct CellView {
    character: char,
    zerowidth: Vec<char>,
    spacer: bool,
    wide: bool,
    foreground: Color,
    background: Color,
    underline_color: Option<Color>,
    bold: bool,
    dim: bool,
    italic: bool,
    underline: Underline,
    strikeout: bool,
    inverse: bool,
    hidden: bool,
    link: Option<String>,
}

trait View {
    fn columns(&self) -> usize;
    fn screen_lines(&self) -> usize;
    fn topmost_line(&self) -> i32;
    fn bottommost_line(&self) -> i32;
    fn cursor(&self) -> (Point, CursorShape, bool);
    fn mode(&self) -> Mode;
    fn palette_color(&self, index: usize) -> Option<Rgb>;
    fn wraps(&self, line: i32) -> bool;
    fn cell_view(&self, point: Point) -> CellView;
}

macro_rules! cell_view {
    ($cell:expr, $link:expr) => {{
        let cell = $cell;
        CellView {
            character: cell.character(),
            zerowidth: cell.zerowidth().to_vec(),
            spacer: cell.is_spacer(),
            wide: cell.is_wide(),
            foreground: cell.foreground(),
            background: cell.background(),
            underline_color: cell.underline_color(),
            bold: cell.bold(),
            dim: cell.dim(),
            italic: cell.italic(),
            underline: cell.underline(),
            strikeout: cell.strikeout(),
            inverse: cell.inverse(),
            hidden: cell.hidden(),
            link: $link(&cell),
        }
    }};
}

impl View for Screen<'_> {
    fn columns(&self) -> usize {
        Screen::columns(self)
    }

    fn screen_lines(&self) -> usize {
        Screen::screen_lines(self)
    }

    fn topmost_line(&self) -> i32 {
        Screen::topmost_line(self)
    }

    fn bottommost_line(&self) -> i32 {
        Screen::bottommost_line(self)
    }

    fn cursor(&self) -> (Point, CursorShape, bool) {
        let drawn = self.renderable().cursor;
        (self.cursor_point(), drawn.shape, drawn.blinking)
    }

    fn mode(&self) -> Mode {
        Screen::mode(self)
    }

    fn palette_color(&self, index: usize) -> Option<Rgb> {
        self.palette().get(index)
    }

    fn wraps(&self, line: i32) -> bool {
        Screen::wraps(self, line)
    }

    fn cell_view(&self, point: Point) -> CellView {
        cell_view!(self.cell(point), |cell: &crate::emulator::Cell| cell.hyperlink().map(|link| link.uri().to_string()))
    }
}

impl View for Terminal {
    fn columns(&self) -> usize {
        Terminal::columns(self)
    }

    fn screen_lines(&self) -> usize {
        Terminal::screen_lines(self)
    }

    fn topmost_line(&self) -> i32 {
        Terminal::topmost_line(self)
    }

    fn bottommost_line(&self) -> i32 {
        Terminal::bottommost_line(self)
    }

    fn cursor(&self) -> (Point, CursorShape, bool) {
        (self.cursor_point(), self.cursor_shape(), self.cursor_blinking())
    }

    fn mode(&self) -> Mode {
        Terminal::mode(self)
    }

    fn palette_color(&self, index: usize) -> Option<Rgb> {
        self.palette(index)
    }

    fn wraps(&self, line: i32) -> bool {
        Terminal::wraps(self, line)
    }

    fn cell_view(&self, point: Point) -> CellView {
        cell_view!(self.cell(point), |cell: &crate::emulator::vt::CellRef| cell.hyperlink().map(str::to_string))
    }
}

trait Engine {
    fn create(columns: usize, lines: usize) -> Self;
    fn feed(&mut self, bytes: &[u8]);
    fn resize(&mut self, columns: usize, lines: usize);
    fn snapshot(&mut self) -> String;

    fn snapshot_path(case: &Case) -> PathBuf {
        case.snapshot_path()
    }

    fn updated_path(case: &Case) -> PathBuf {
        Self::snapshot_path(case)
    }
}

struct Alacritty {
    emulator: Emulator,
    parser: Parser,
    events: Arc<Mutex<Vec<String>>>,
    size: Arc<Mutex<GridSize>>,
}

impl Engine for Alacritty {
    fn create(columns: usize, lines: usize) -> Self {
        let events = Arc::new(Mutex::new(Vec::new()));
        let size = Arc::new(Mutex::new(grid(columns, lines)));
        let recorded = events.clone();
        let current_size = size.clone();
        let emulator = Emulator::alacritty(&Settings::default(), grid(columns, lines), move |event| {
            let size = *current_size.lock().unwrap();
            if let Some(line) = describe(event, size) {
                recorded.lock().unwrap().push(line);
            }
        });
        Self { emulator, parser: Parser::default(), events, size }
    }

    fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&self.emulator, bytes);
    }

    fn resize(&mut self, columns: usize, lines: usize) {
        self.parser.flush(&self.emulator);
        *self.size.lock().unwrap() = grid(columns, lines);
        self.emulator.resize(grid(columns, lines));
    }

    fn snapshot(&mut self) -> String {
        self.parser.flush(&self.emulator);
        let events = self.events.lock().unwrap().clone();
        render(&self.emulator.lock(), &events)
    }
}

struct Native {
    terminal: Terminal,
    size: GridSize,
    events: Vec<String>,
}

impl Engine for Native {
    fn create(columns: usize, lines: usize) -> Self {
        Self { terminal: Terminal::new(&Settings::default(), grid(columns, lines)), size: grid(columns, lines), events: Vec::new() }
    }

    fn feed(&mut self, bytes: &[u8]) {
        self.terminal.advance(bytes);
        for event in self.terminal.take_events() {
            if let Some(line) = describe(event, self.size) {
                self.events.push(line);
            }
        }
    }

    fn resize(&mut self, columns: usize, lines: usize) {
        self.size = grid(columns, lines);
        self.terminal.resize(self.size);
    }

    fn snapshot(&mut self) -> String {
        render(&self.terminal, &self.events)
    }

    fn snapshot_path(case: &Case) -> PathBuf {
        let native = Self::updated_path(case);
        if native.exists() { native } else { case.snapshot_path() }
    }

    fn updated_path(case: &Case) -> PathBuf {
        case.path.with_file_name(format!("{}.native.snap", case.name))
    }
}

fn run<E: Engine>(case: &Case, chunk: usize) -> String {
    let mut engine = E::create(case.columns, case.lines);
    for step in &case.steps {
        match step {
            Step::Bytes(bytes) => {
                for piece in bytes.chunks(chunk) {
                    engine.feed(piece);
                }
            }
            Step::Resize(columns, lines) => engine.resize(*columns, *lines),
        }
    }
    engine.snapshot()
}

fn color_name(color: Color) -> String {
    match color {
        Color::Indexed(index) => index.to_string(),
        Color::Rgb(rgb) => rgb_name(rgb),
    }
}

fn rgb_name(rgb: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb.r, rgb.g, rgb.b)
}

fn shape_name(shape: CursorShape) -> &'static str {
    match shape {
        CursorShape::Block => "block",
        CursorShape::Underline => "underline",
        CursorShape::Beam => "beam",
        CursorShape::HollowBlock => "hollow-block",
        CursorShape::Hidden => "hidden",
    }
}

fn style(cell: &CellView) -> String {
    let mut parts = Vec::new();
    if cell.foreground != DEFAULT_FOREGROUND {
        parts.push(format!("fg={}", color_name(cell.foreground)));
    }
    if cell.background != DEFAULT_BACKGROUND {
        parts.push(format!("bg={}", color_name(cell.background)));
    }
    if let Some(color) = cell.underline_color {
        parts.push(format!("underline-color={}", color_name(color)));
    }
    let flags = [
        ("bold", cell.bold),
        ("dim", cell.dim),
        ("italic", cell.italic),
        ("underline", cell.underline == Underline::Single),
        ("double-underline", cell.underline == Underline::Double),
        ("curly-underline", cell.underline == Underline::Curly),
        ("dotted-underline", cell.underline == Underline::Dotted),
        ("dashed-underline", cell.underline == Underline::Dashed),
        ("strike", cell.strikeout),
        ("inverse", cell.inverse),
        ("hidden", cell.hidden),
        ("wide", cell.wide),
    ];
    parts.extend(flags.iter().filter(|(_, set)| *set).map(|(name, _)| name.to_string()));
    if let Some(link) = &cell.link {
        parts.push(format!("link={link}"));
    }
    parts.join(" ")
}

fn write_line(output: &mut String, view: &impl View, line: i32) {
    let mut text = String::new();
    let mut runs: Vec<(usize, usize, String)> = Vec::new();
    let mut previous_column = None;
    for column in 0..view.columns() {
        let cell = view.cell_view(Point::new(line, column));
        if cell.spacer {
            continue;
        }
        text.push(cell.character);
        text.extend(&cell.zerowidth);
        let style = style(&cell);
        if !style.is_empty() {
            match runs.last_mut() {
                Some((_, end, last)) if Some(*end) == previous_column && *last == style => *end = column,
                _ => runs.push((column, column, style)),
            }
        }
        previous_column = Some(column);
    }
    let text = text.trim_end_matches(' ');
    let wraps = view.wraps(line);
    if text.is_empty() && runs.is_empty() && !wraps {
        return;
    }
    let _ = writeln!(output, "line {line} {text:?}{}", if wraps { " wraps" } else { "" });
    for (start, end, style) in runs {
        if start == end {
            let _ = writeln!(output, "  {start} {style}");
        } else {
            let _ = writeln!(output, "  {start}-{end} {style}");
        }
    }
}

fn render(view: &impl View, events: &[String]) -> String {
    let mut output = String::new();
    let (cursor, shape, blinking) = view.cursor();
    let _ = writeln!(output, "size {}x{}", view.columns(), view.screen_lines());
    let _ =
        writeln!(output, "cursor {},{} {} {}", cursor.line, cursor.column, shape_name(shape), if blinking { "blinking" } else { "steady" });
    let mode = view.mode();
    let modes = [
        ("alt-screen", mode.alt_screen),
        ("app-cursor", mode.app_cursor),
        ("alternate-scroll", mode.alternate_scroll),
        ("bracketed-paste", mode.bracketed_paste),
        ("focus-reports", mode.focus_reports),
        ("mouse-clicks", mode.mouse_clicks),
        ("mouse-drag", mode.mouse_drag),
        ("mouse-motion", mode.mouse_motion),
        ("sgr-mouse", mode.sgr_mouse),
    ];
    let mut set: Vec<String> = modes.iter().filter(|(_, on)| *on).map(|(name, _)| name.to_string()).collect();
    if mode.kitty_flags != 0 {
        set.push(format!("kitty={}", mode.kitty_flags));
    }
    let _ = writeln!(output, "modes {}", if set.is_empty() { "none".to_string() } else { set.join(" ") });
    for event in events {
        let _ = writeln!(output, "event {event}");
    }
    for index in 0..Palette::SIZE {
        if let Some(rgb) = view.palette_color(index) {
            let _ = writeln!(output, "palette {index} {}", rgb_name(rgb));
        }
    }
    for line in view.topmost_line()..=view.bottommost_line() {
        write_line(&mut output, view, line);
    }
    output
}

fn first_difference(expected: &str, actual: &str) -> String {
    let mut expected_lines = expected.lines();
    let mut actual_lines = actual.lines();
    for number in 1.. {
        match (expected_lines.next(), actual_lines.next()) {
            (None, None) => break,
            (left, right) if left == right => continue,
            (left, right) => {
                return format!("line {number}\n    expected: {}\n    actual:   {}", left.unwrap_or("<end>"), right.unwrap_or("<end>"));
            }
        }
    }
    "identical".to_string()
}

fn relative(path: &Path) -> String {
    path.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap_or(path).display().to_string()
}

fn check_snapshots<E: Engine>(update: bool) {
    let mut failures = Vec::new();
    for case in corpus() {
        let actual = run::<E>(&case, usize::MAX);
        let path = E::snapshot_path(&case);
        match std::fs::read_to_string(&path) {
            Ok(expected) if expected == actual => {}
            _ if update => std::fs::write(E::updated_path(&case), &actual).unwrap(),
            Ok(expected) => failures.push(format!("{}: {}", relative(&path), first_difference(&expected, &actual))),
            Err(_) => failures.push(format!("{}: missing, run with {UPDATE_VARIABLE}=1", relative(&path))),
        }
    }
    assert!(failures.is_empty(), "{} snapshot(s) differ:\n{}", failures.len(), failures.join("\n"));
}

fn check_chunking<E: Engine>() {
    let mut failures = Vec::new();
    for case in corpus() {
        let whole = run::<E>(&case, usize::MAX);
        let split = run::<E>(&case, 1);
        if whole != split {
            failures.push(format!("{}: {}", case.name, first_difference(&whole, &split)));
        }
    }
    assert!(failures.is_empty(), "{} case(s) depend on chunking:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn corpus_matches_snapshots() {
    check_snapshots::<Alacritty>(std::env::var_os(UPDATE_VARIABLE).is_some());
}

#[test]
fn byte_by_byte_feeding_matches_whole_feeding() {
    check_chunking::<Alacritty>();
}

#[test]
fn native_core_matches_snapshots() {
    check_snapshots::<Native>(std::env::var_os(NATIVE_UPDATE_VARIABLE).is_some());
}

#[test]
fn native_core_byte_by_byte_feeding_matches_whole_feeding() {
    check_chunking::<Native>();
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

fn generated_number(random: &mut Random) -> String {
    match random.below(10) {
        0 => String::new(),
        1 => (random.below(300) + 1).to_string(),
        2 => (random.below(70_000)).to_string(),
        _ => random.below(12).to_string(),
    }
}

fn without_background(value: usize) -> usize {
    match value {
        40..=49 | 100..=107 => value - 10,
        other => other,
    }
}

struct Generator {
    lines: usize,
    backgrounds: bool,
    wide: bool,
    alt_screen: bool,
    partial_region: bool,
    combining_last: bool,
}

fn parsed_number(text: &str) -> u32 {
    text.parse::<u32>().unwrap_or(0).min(u16::MAX as u32)
}

impl Generator {
    fn diverges_from_alacritty_by_design(&mut self, prefix: &str, numbers: &[String], intermediate: &str, last: u8) -> bool {
        let first = numbers.first().map_or(0, |number| parsed_number(number));
        match (prefix, intermediate, last) {
            ("?", "", b'h') => {
                self.alt_screen |= numbers.iter().any(|number| number == "1049");
                false
            }
            ("?", "", b'l') => {
                self.alt_screen &= !numbers.iter().any(|number| number == "1049");
                false
            }
            ("", "", b'P') => first > 1 || self.wide,
            ("", "", b'@' | b'X') => self.wide,
            ("", "", b'J') => first == 1,
            ("?", "", b'n') => first == 996,
            ("?", "$", b'p') => first == 2031 || first == 2026,
            (">", "", b'q') => first == 0,
            ("?", "", b'm') => first == 4,
            ("", "", b'b') => self.combining_last,
            ("", "", b'h') => self.wide && numbers.iter().any(|number| parsed_number(number) == 4),
            ("", "", b'A' | b'B' | b'E' | b'F' | b'e' | b'G' | b'`' | b'n') => self.partial_region,
            ("", "", b'r') => {
                let top = first.max(1) as usize;
                let bottom =
                    numbers.get(1).map(|number| parsed_number(number) as usize).filter(|&bottom| bottom != 0).unwrap_or(self.lines);
                let clamped = bottom.min(self.lines);
                if top < bottom && top >= clamped {
                    return true;
                }
                if top < clamped {
                    self.partial_region = top > 1 || clamped < self.lines;
                }
                false
            }
            _ => false,
        }
    }

    fn sequence(&mut self, random: &mut Random, output: &mut Vec<u8>) {
        const WORDS: [&str; 12] = ["hello", "x", "wide 日本語", "e\u{301}", "👍🏽", "a\u{200d}b", "tab\t", "  ", "~", "ok!", "界", "🇨🇷"];
        const NARROW_WORDS: [&str; 8] = ["hello", "x", "e\u{301}", "a\u{200d}b", "tab\t", "  ", "~", "ok!"];
        const CSI_FINALS: &[u8] = b"@ABCDEFGHIJKLMPSTXZabcdefghlmnqrstu`";
        const PREFIXES: [&str; 6] = ["", "", "", "?", ">", "<"];
        const INTERMEDIATES: [&str; 5] = ["", "", "", "$", " "];
        const PRIVATE_MODES: [u16; 22] =
            [1, 3, 6, 7, 12, 25, 1000, 1002, 1003, 1004, 1005, 1006, 1007, 1042, 1049, 2004, 2026, 4, 20, 9, 47, 1048];
        const ESCAPES: [&str; 15] = ["7", "8", "D", "E", "H", "M", "#8", "(0", "(B", ")0", "=", ">", "Z", "*0", "+B"];
        let backgrounds = self.backgrounds;
        match random.below(100) {
            0..=29 => {
                let word = if self.wide { *random.pick(&WORDS) } else { *random.pick(&NARROW_WORDS) };
                self.combining_last = word.ends_with('\u{301}');
                output.extend_from_slice(word.as_bytes());
            }
            30..=39 => output.push(*random.pick(&[b'\r', b'\n', b'\t', 0x08, 0x07, 0x0e, 0x0f, 0x0b, 0x0c, 0x7f, 0x00, 0x18])),
            40..=64 => {
                let prefix = *random.pick(&PREFIXES);
                let numbers: Vec<String> = (0..random.below(4)).map(|_| generated_number(random)).collect();
                let intermediate = *random.pick(&INTERMEDIATES);
                let mut last = *random.pick(CSI_FINALS);
                while !backgrounds && last == b'm' {
                    last = *random.pick(CSI_FINALS);
                }
                if self.diverges_from_alacritty_by_design(prefix, &numbers, intermediate, last) {
                    return;
                }
                output.extend_from_slice(format!("\x1b[{prefix}{}{intermediate}", numbers.join(";")).as_bytes());
                output.push(last);
            }
            65..=74 => {
                let mode = *random.pick(&PRIVATE_MODES);
                let action = *random.pick(&["h", "l", "$p"]);
                if mode == 2026 && action == "$p" {
                    return;
                }
                if mode == 1049 && action != "$p" {
                    self.alt_screen = action == "h";
                }
                output.extend_from_slice(format!("\x1b[?{mode}{action}").as_bytes());
            }
            75..=84 => {
                let attribute = random.below(110);
                let first = random.below(50);
                let second = random.below(110);
                let truecolor = if backgrounds { 48 } else { 38 };
                let forms = [
                    format!("\x1b[{}m", if backgrounds { attribute } else { without_background(attribute) }),
                    format!("\x1b[38;5;{}m", random.below(300)),
                    format!("\x1b[{truecolor};2;{};{};{}m", random.below(256), random.below(256), random.below(300)),
                    format!("\x1b[4:{}m", random.below(6)),
                    format!("\x1b[58:2::{}:{}:{}m", random.below(256), random.below(256), random.below(256)),
                    format!(
                        "\x1b[1;{};{}m",
                        if backgrounds { first } else { without_background(first) },
                        if backgrounds { second } else { without_background(second) }
                    ),
                    "\x1b[m".to_string(),
                ];
                output.extend_from_slice(random.pick(&forms).as_bytes());
            }
            85..=90 => {
                output.push(0x1b);
                output.extend_from_slice(random.pick(&ESCAPES).as_bytes());
            }
            91..=96 => {
                let forms = [
                    "\x1b]0;title\x07".to_string(),
                    "\x1b]2;other\x1b\\".to_string(),
                    format!("\x1b]8;;https://example.com/{}\x07", random.below(3)),
                    "\x1b]8;;\x07".to_string(),
                    format!("\x1b]4;{};rgb:{:02x}/00/ff\x07", random.below(260), random.below(256)),
                    "\x1b]10;?\x07".to_string(),
                    "\x1b]104\x07".to_string(),
                    "\x1b]52;c;aGk=\x07".to_string(),
                    "\x1bPq#0;1;2\x1b\\".to_string(),
                    "\x1b]133;A\x07".to_string(),
                ];
                output.extend_from_slice(random.pick(&forms).as_bytes());
            }
            _ => output.push(*random.pick(&[0x80, 0x9b, 0xc3, 0xe2, 0xff, 0xf0])),
        }
    }
}

fn generated_case(seed: u64) -> Case {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let columns = 2 + random.below(30);
    let lines = 1 + random.below(10);
    let backgrounds = random.below(2) == 0;
    let wide = random.below(2) == 0;
    let mut generator = Generator { lines, backgrounds, wide, alt_screen: false, partial_region: false, combining_last: false };
    let mut current_columns = columns;
    let mut steps = Vec::new();
    let mut bytes = Vec::new();
    for _ in 0..random.below(200) + 20 {
        if random.below(60) == 0 {
            steps.push(Step::Bytes(std::mem::take(&mut bytes)));
            let next = 2 + random.below(30);
            let previous = (current_columns, generator.lines);
            current_columns = if wide && generator.alt_screen {
                current_columns
            } else if backgrounds {
                next.min(current_columns)
            } else {
                next
            };
            generator.lines = 1 + random.below(10);
            if (current_columns, generator.lines) != previous {
                generator.partial_region = false;
            }
            steps.push(Step::Resize(current_columns, generator.lines));
        }
        generator.sequence(&mut random, &mut bytes);
    }
    steps.push(Step::Bytes(bytes));
    Case { name: format!("generated-{seed}"), path: PathBuf::new(), columns, lines, steps }
}

fn escaped(case: &Case) -> String {
    let mut text = format!("#size {}x{}\n", case.columns, case.lines);
    for step in &case.steps {
        match step {
            Step::Bytes(bytes) => text.push_str(&bytes.escape_ascii().to_string()),
            Step::Resize(columns, lines) => text.push_str(&format!("\n#resize {columns}x{lines}\n")),
        }
    }
    text
}

fn comparable(case: &Case) -> (String, String) {
    (run::<Alacritty>(case, usize::MAX), run::<Native>(case, usize::MAX))
}

fn engines_differ(case: &Case) -> bool {
    let (expected, actual) = comparable(case);
    expected != actual
}

fn minimized(mut case: Case) -> Case {
    for index in 0..case.steps.len() {
        let mut chunk = match &case.steps[index] {
            Step::Bytes(bytes) => bytes.len().div_ceil(2),
            Step::Resize(..) => continue,
        };
        while chunk >= 1 {
            let mut offset = 0;
            while let Step::Bytes(bytes) = &case.steps[index]
                && offset < bytes.len()
            {
                let end = (offset + chunk).min(bytes.len());
                let mut candidate = bytes.clone();
                candidate.drain(offset..end);
                let previous = std::mem::replace(&mut case.steps[index], Step::Bytes(candidate));
                if !engines_differ(&case) {
                    case.steps[index] = previous;
                    offset += chunk;
                }
            }
            chunk /= 2;
        }
    }
    case
}

fn unique_styles(bytes: &mut Vec<u8>, seed: u32, count: u32) {
    for index in 0..count {
        let color = (seed + index).wrapping_mul(2_654_435_761);
        let (red, green, blue) = (color >> 24, (color >> 16) & 0xff, (color >> 8) & 0xff);
        bytes.extend(format!("\x1b]8;;https://example.com/{seed}/{index}\x1b\\").bytes());
        bytes.extend(format!("\x1b[38;2;{red};{green};{blue}m\x1b[48;5;{}mw", index % 256).bytes());
        bytes.extend(b"\x1b[0m\x1b]8;;\x1b\\");
        if index % 7 == 0 {
            bytes.extend(b"\r\n");
        }
    }
}

#[test]
fn native_core_matches_alacritty_after_style_compaction() {
    let mut first = b"\x1b[1;38;2;1;2;3m\x1b7\x1b[0m\x1b]8;id=kept;https://example.com/kept\x1b\\\x1b[4;48;2;9;8;7mkept\x1b[K".to_vec();
    first.extend(b"\x1b]8;;\x1b\\\x1b[0m\r\n");
    unique_styles(&mut first, 0, 6_000);
    first.extend(b"\x1b[2J\x1b[3J\x1b[H\x1b[7;38;5;200mstill here\x1b[0m\r\n");
    unique_styles(&mut first, 6_000, 6_000);
    let mut second = b"\x1b[?1049h\x1b[3;38;2;200;100;50malt\x1b[0m\r\n".to_vec();
    unique_styles(&mut second, 12_000, 9_000);
    second.extend(b"\x1b[?1049l\x1b8z\x1b[0m\r\n");
    unique_styles(&mut second, 21_000, 30);
    let case = Case {
        name: "style-compaction".to_string(),
        path: PathBuf::new(),
        columns: 20,
        lines: 6,
        steps: vec![Step::Bytes(first), Step::Resize(24, 5), Step::Bytes(second)],
    };
    let (expected, actual) = comparable(&case);
    assert!(expected == actual, "style compaction changed the screen: {}", first_difference(&expected, &actual));
    assert_eq!(run::<Native>(&case, usize::MAX), run::<Native>(&case, 1));
}

#[test]
fn native_core_matches_alacritty_on_generated_input() {
    let cases: u64 = std::env::var("BRISA_GENERATED_CASES").ok().and_then(|value| value.parse().ok()).unwrap_or(400);
    let mut failures = Vec::new();
    for seed in 0..cases {
        let case = generated_case(seed);
        let whole = run::<Native>(&case, usize::MAX);
        let split = run::<Native>(&case, 1);
        if whole != split {
            failures.push(format!(
                "{} depends on chunking: {}\n    input: {}",
                case.name,
                first_difference(&whole, &split),
                escaped(&case)
            ));
        }
        if engines_differ(&case) {
            let name = case.name.clone();
            let small = minimized(case);
            let (expected, actual) = comparable(&small);
            failures.push(format!("{name}: {}\n    input: {}", first_difference(&expected, &actual), escaped(&small)));
        }
    }
    assert!(
        failures.is_empty(),
        "{} generated case(s) differ:\n{}",
        failures.len(),
        failures.iter().take(5).cloned().collect::<Vec<_>>().join("\n")
    );
}

fn viewport_output(random: &mut Random) -> Vec<u8> {
    const PIECES: [&str; 12] =
        ["word ", "longer text ", "日本", "🚀", "e\u{301}", "\r\n", "\r\n", "\n", "\x1b[2J", "\x1b[3J", "\x1b[?1049h", "\x1b[?1049l"];
    let mut output = Vec::new();
    for _ in 0..random.below(80) {
        let piece = random.pick(&PIECES);
        if piece.starts_with('\x1b') && random.below(4) != 0 {
            continue;
        }
        output.extend_from_slice(piece.as_bytes());
    }
    output
}

#[test]
fn native_core_viewport_matches_alacritty() {
    let scrolls = [
        Scroll::Delta(1),
        Scroll::Delta(-1),
        Scroll::Delta(7),
        Scroll::Delta(-4),
        Scroll::PageUp,
        Scroll::PageDown,
        Scroll::Top,
        Scroll::Bottom,
    ];
    let mut scrolled_steps = 0;
    for seed in 0..300u64 {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let (mut columns, mut lines) = (2 + random.below(20), 1 + random.below(8));
        let settings = Settings { scrollback: random.below(40), ..Settings::default() };
        let emulator = Emulator::alacritty(&settings, grid(columns, lines), |_| {});
        let mut parser = Parser::default();
        let mut terminal = Terminal::new(&settings, grid(columns, lines));
        let mut log = format!("seed {seed}, {columns}x{lines}, scrollback {}", settings.scrollback);
        for step in 0..60 {
            match random.below(5) {
                0 | 1 => {
                    let bytes = viewport_output(&mut random);
                    let _ = write!(log, "\n  feed {:?}", String::from_utf8_lossy(&bytes));
                    parser.advance(&emulator, &bytes);
                    terminal.advance(&bytes);
                }
                2 => {
                    let scroll = *random.pick(&scrolls);
                    let _ = write!(log, "\n  scroll {scroll:?}");
                    emulator.lock().scroll(scroll);
                    terminal.scroll_display(scroll);
                }
                3 => {
                    let line =
                        terminal.topmost_line() + random.below((terminal.bottommost_line() - terminal.topmost_line() + 1) as usize) as i32;
                    let _ = write!(log, "\n  scroll to line {line}");
                    emulator.lock().scroll_to(Point::new(line, 0));
                    terminal.scroll_to_point(Point::new(line, 0));
                }
                _ => {
                    if random.below(2) == 0 {
                        let next = 2 + random.below(20);
                        if !terminal.mode().alt_screen {
                            columns = next;
                        }
                    } else {
                        lines = 1 + random.below(8);
                    }
                    let _ = write!(log, "\n  resize {columns}x{lines}");
                    parser.flush(&emulator);
                    emulator.resize(grid(columns, lines));
                    terminal.resize(grid(columns, lines));
                }
            }
            let expected = emulator.lock().display_offset();
            let actual = terminal.display_offset();
            assert_eq!(expected, actual, "display offset differs after step {step}\n{log}");
            scrolled_steps += usize::from(actual > 0);
        }
        parser.flush(&emulator);
        let expected = render(&emulator.lock(), &[]);
        let actual = render(&terminal, &[]);
        assert!(expected == actual, "screens differ: {}\n{log}", first_difference(&expected, &actual));
    }
    assert!(scrolled_steps > 1_000, "only {scrolled_steps} steps had a scrolled view");
}

fn rendered(screen: &Screen) -> String {
    let mut output = String::new();
    let content = screen.renderable();
    let _ = writeln!(output, "cursor {:?} offset {}", content.cursor, content.display_offset);
    for index in 0..Palette::SIZE {
        if let Some(color) = content.palette.get(index) {
            let _ = writeln!(output, "palette {index} {color:?}");
        }
    }
    for visible in content.cells {
        let cell = visible.cell;
        let _ = writeln!(
            output,
            "{:?} {}:{} {:?}{:?} fg {:?} bg {:?} ul {:?} link {:?} {}{}{}{}{}{}{}{} {:?} {} {}",
            visible.point,
            visible.line,
            visible.column,
            cell.character(),
            cell.zerowidth(),
            cell.foreground(),
            cell.background(),
            cell.underline_color(),
            cell.hyperlink().map(|link| link.uri().to_string()),
            u8::from(cell.is_wide()),
            u8::from(cell.is_spacer()),
            u8::from(cell.wraps()),
            u8::from(cell.bold()),
            u8::from(cell.italic()),
            u8::from(cell.dim()),
            u8::from(cell.inverse()),
            u8::from(cell.hidden()),
            cell.underline(),
            u8::from(cell.strikeout()),
            visible.selected,
        );
    }
    output
}

#[test]
fn native_facade_renders_like_alacritty() {
    let native = Settings::default();
    for seed in 0..400u64 {
        let case = generated_case(seed);
        let alacritty = Emulator::alacritty(&Settings::default(), grid(case.columns, case.lines), |_| {});
        let brisa = Emulator::new(&native, grid(case.columns, case.lines), |_| {});
        let mut parser = Parser::default();
        let mut native_parser = Parser::default();
        for step in &case.steps {
            match step {
                Step::Bytes(bytes) => {
                    parser.advance(&alacritty, bytes);
                    native_parser.advance(&brisa, bytes);
                }
                Step::Resize(columns, lines) => {
                    parser.flush(&alacritty);
                    alacritty.resize(grid(*columns, *lines));
                    brisa.resize(grid(*columns, *lines));
                }
            }
        }
        parser.flush(&alacritty);
        for scroll in [Scroll::Bottom, Scroll::PageUp, Scroll::Delta(-1)] {
            alacritty.lock().scroll(scroll);
            brisa.lock().scroll(scroll);
            let expected = rendered(&alacritty.lock());
            let actual = rendered(&brisa.lock());
            assert!(
                expected == actual,
                "{} renders differently after {scroll:?}: {}\n    input: {}",
                case.name,
                first_difference(&expected, &actual),
                escaped(&case)
            );
        }
    }
}

#[test]
fn native_selection_follows_output_like_alacritty() {
    use crate::emulator::{SelectionKind, Side};
    let native = Settings::default();
    let kinds = [SelectionKind::Simple, SelectionKind::Word, SelectionKind::Lines];
    let mut kept = 0;
    for seed in 0..1_000u64 {
        let case = generated_case(seed);
        let mut random = Random(seed.wrapping_mul(0x2545_f491_4f6c_dd1d) | 1);
        let alacritty = Emulator::alacritty(&Settings::default(), grid(case.columns, case.lines), |_| {});
        let brisa = Emulator::new(&native, grid(case.columns, case.lines), |_| {});
        let mut parser = Parser::default();
        let mut native_parser = Parser::default();
        let mut log = String::new();
        for step in &case.steps {
            if random.below(3) == 0 {
                let screen = brisa.lock();
                let span = (screen.bottommost_line() - screen.topmost_line() + 1) as usize;
                let mut point = || Point::new(screen.topmost_line() + random.below(span) as i32, random.below(screen.columns()));
                let (start, end) = (point(), point());
                drop(screen);
                let kind = *random.pick(&kinds);
                let sides = [Side::Left, Side::Right];
                let (first, second) = (*random.pick(&sides), *random.pick(&sides));
                let _ = write!(log, "\n  select {kind:?} {start:?} {first:?} to {end:?} {second:?}");
                for emulator in [&alacritty, &brisa] {
                    let mut screen = emulator.lock();
                    screen.select(kind, start, first);
                    screen.extend_selection(end, second);
                }
            }
            match step {
                Step::Bytes(bytes) => {
                    let _ = write!(log, "\n  feed {}", bytes.escape_ascii());
                    parser.advance(&alacritty, bytes);
                    native_parser.advance(&brisa, bytes);
                }
                Step::Resize(columns, lines) => {
                    let _ = write!(log, "\n  resize {columns}x{lines}");
                    parser.flush(&alacritty);
                    alacritty.resize(grid(*columns, *lines));
                    brisa.resize(grid(*columns, *lines));
                }
            }
            parser.flush(&alacritty);
            let observe = |emulator: &Emulator| {
                let screen = emulator.lock();
                (screen.has_selection(), screen.selection_text(), screen.selection_range(), rendered(&screen))
            };
            let Ok(expected) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| observe(&alacritty))) else { break };
            let actual = observe(&brisa);
            assert_eq!(expected.0, actual.0, "{}: selection kept differs{log}", case.name);
            if !ends_on_spacer(&brisa.lock()) {
                assert_eq!(expected.1, actual.1, "{}: selection text differs{log}", case.name);
            }
            assert_eq!(expected.2, actual.2, "{}: selection range differs{log}", case.name);
            kept += usize::from(actual.0);
            assert!(expected.3 == actual.3, "{}: selected cells differ: {}{log}", case.name, first_difference(&expected.3, &actual.3));
        }
    }
    assert!(kept > 1_000, "only {kept} steps kept a selection");
}

#[test]
fn native_facade_searches_like_alacritty() {
    use crate::emulator::Regex;
    let native = Settings::default();
    let patterns = ["a", "[0-9]+", "\\w+", "x|y", ".", "Ab"];
    for seed in 0..300u64 {
        let case = generated_case(seed);
        let alacritty = Emulator::alacritty(&Settings::default(), grid(case.columns, case.lines), |_| {});
        let brisa = Emulator::new(&native, grid(case.columns, case.lines), |_| {});
        let mut parser = Parser::default();
        for step in &case.steps {
            match step {
                Step::Bytes(bytes) => {
                    parser.advance(&alacritty, bytes);
                    brisa.feed(bytes);
                }
                Step::Resize(columns, lines) => {
                    parser.flush(&alacritty);
                    alacritty.resize(grid(*columns, *lines));
                    brisa.resize(grid(*columns, *lines));
                }
            }
        }
        parser.flush(&alacritty);
        let (expected, actual) = (alacritty.lock(), brisa.lock());
        if expected.topmost_line() != actual.topmost_line() || has_wide_cells(&actual) || actual.columns() == 2 {
            continue;
        }
        for pattern in patterns {
            let (mut first, mut second) = (Regex::new(pattern).unwrap(), Regex::new(pattern).unwrap());
            let origin = Point::new(actual.bottommost_line(), actual.last_column());
            let found = (expected.search(&mut first, origin, false), actual.search(&mut second, origin, false));
            assert_eq!(found.0, found.1, "{} {pattern:?} downward: {}", case.name, escaped(&case));
            let start = Point::new(actual.topmost_line(), 0);
            let all = (
                expected.matches(&mut first, start, origin).collect::<Vec<_>>(),
                actual.matches(&mut second, start, origin).collect::<Vec<_>>(),
            );
            assert_eq!(all.0, all.1, "{} {pattern:?} matches: {}", case.name, escaped(&case));
            assert_eq!(expected.next_point(origin), actual.next_point(origin));
            assert_eq!(expected.previous_point(start), actual.previous_point(start));
        }
    }
}

fn ends_on_spacer(screen: &Screen) -> bool {
    screen.selection_range().is_some_and(|(_, end)| end.column == screen.last_column() && screen.cell(end).is_spacer())
}

fn has_wide_cells(screen: &Screen) -> bool {
    (screen.topmost_line()..=screen.bottommost_line())
        .any(|line| (0..screen.columns()).any(|column| screen.cell(Point::new(line, column)).is_wide()))
}
