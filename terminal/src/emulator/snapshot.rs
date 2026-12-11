use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::emulator::{Cell, Color, CursorShape, Emulator, Event, GridSize, Palette, Parser, Point, Rgb, Screen, Settings};

const CORPUS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vt");
const UPDATE_VARIABLE: &str = "BRISA_UPDATE_SNAPSHOTS";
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
    let mut paths: Vec<PathBuf> = std::fs::read_dir(CORPUS)
        .unwrap_or_else(|error| panic!("{CORPUS}: {error}"))
        .map(|entry| entry.unwrap().path())
        .collect();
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
        Event::PtyWrite(text) => format!("reply {text:?}"),
        Event::ClipboardStore(text) => format!("clipboard store {text:?}"),
        Event::ClipboardLoad(reply) => format!("clipboard load {:?}", reply.answer("clip".to_string())),
        Event::ColorRequest(index, reply) => {
            format!("color request {index} {:?}", reply.answer(Rgb { r: 0x11, g: 0x22, b: 0x33 }))
        }
        Event::TextAreaSizeRequest(reply) => format!("size request {:?}", reply.answer(size)),
        Event::CursorBlinkingChange => "cursor blinking change".to_string(),
        Event::Wakeup | Event::Exit => return None,
    })
}

fn run(case: &Case, chunk: usize) -> String {
    let events = Arc::new(Mutex::new(Vec::new()));
    let size = Arc::new(Mutex::new(grid(case.columns, case.lines)));
    let recorded = events.clone();
    let current_size = size.clone();
    let emulator = Emulator::new(&Settings::default(), grid(case.columns, case.lines), move |event| {
        let size = *current_size.lock().unwrap();
        if let Some(line) = describe(event, size) {
            recorded.lock().unwrap().push(line);
        }
    });
    let mut parser = Parser::default();
    for step in &case.steps {
        match step {
            Step::Bytes(bytes) => {
                for piece in bytes.chunks(chunk) {
                    parser.advance(&emulator, piece);
                }
            }
            Step::Resize(columns, lines) => {
                *size.lock().unwrap() = grid(*columns, *lines);
                emulator.resize(grid(*columns, *lines));
            }
        }
    }
    let events = events.lock().unwrap().clone();
    snapshot(&emulator.lock(), &events)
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

fn style(cell: &Cell) -> String {
    let mut parts = Vec::new();
    if cell.foreground() != DEFAULT_FOREGROUND {
        parts.push(format!("fg={}", color_name(cell.foreground())));
    }
    if cell.background() != DEFAULT_BACKGROUND {
        parts.push(format!("bg={}", color_name(cell.background())));
    }
    if let Some(color) = cell.underline_color() {
        parts.push(format!("underline-color={}", color_name(color)));
    }
    let flags = [
        ("bold", cell.bold()),
        ("dim", cell.dim()),
        ("italic", cell.italic()),
        ("underline", cell.underlined() && !cell.double_underline()),
        ("double-underline", cell.double_underline()),
        ("strike", cell.strikeout()),
        ("inverse", cell.inverse()),
        ("hidden", cell.hidden()),
        ("wide", cell.is_wide()),
    ];
    parts.extend(flags.iter().filter(|(_, set)| *set).map(|(name, _)| name.to_string()));
    if let Some(link) = cell.hyperlink() {
        parts.push(format!("link={}", link.uri()));
    }
    parts.join(" ")
}

fn write_line(output: &mut String, screen: &Screen, line: i32) {
    let mut text = String::new();
    let mut runs: Vec<(usize, usize, String)> = Vec::new();
    let mut previous_column = None;
    for column in 0..screen.columns() {
        let cell = screen.cell(Point::new(line, column));
        if cell.is_spacer() {
            continue;
        }
        text.push(cell.character());
        text.extend(cell.zerowidth());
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
    let wraps = screen.wraps(line);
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

fn snapshot(screen: &Screen, events: &[String]) -> String {
    let mut output = String::new();
    let cursor = screen.cursor_point();
    let drawn = screen.renderable().cursor;
    let _ = writeln!(output, "size {}x{}", screen.columns(), screen.screen_lines());
    let _ = writeln!(
        output,
        "cursor {},{} {} {}",
        cursor.line,
        cursor.column,
        shape_name(drawn.shape),
        if drawn.blinking { "blinking" } else { "steady" }
    );
    let mode = screen.mode();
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
    let palette = screen.palette();
    for index in 0..Palette::SIZE {
        if let Some(rgb) = palette.get(index) {
            let _ = writeln!(output, "palette {index} {}", rgb_name(rgb));
        }
    }
    for line in screen.topmost_line()..=screen.bottommost_line() {
        write_line(&mut output, screen, line);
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
                return format!(
                    "line {number}\n    expected: {}\n    actual:   {}",
                    left.unwrap_or("<end>"),
                    right.unwrap_or("<end>")
                );
            }
        }
    }
    "identical".to_string()
}

fn relative(path: &Path) -> String {
    path.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap_or(path).display().to_string()
}

#[test]
fn corpus_matches_snapshots() {
    let update = std::env::var_os(UPDATE_VARIABLE).is_some();
    let mut failures = Vec::new();
    for case in corpus() {
        let actual = run(&case, usize::MAX);
        let path = case.snapshot_path();
        match std::fs::read_to_string(&path) {
            Ok(expected) if expected == actual => {}
            _ if update => std::fs::write(&path, &actual).unwrap(),
            Ok(expected) => failures.push(format!("{}: {}", relative(&path), first_difference(&expected, &actual))),
            Err(_) => failures.push(format!("{}: missing, run with {UPDATE_VARIABLE}=1", relative(&path))),
        }
    }
    assert!(failures.is_empty(), "{} snapshot(s) differ:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn byte_by_byte_feeding_matches_whole_feeding() {
    let mut failures = Vec::new();
    for case in corpus() {
        let whole = run(&case, usize::MAX);
        let split = run(&case, 1);
        if whole != split {
            failures.push(format!("{}: {}", case.name, first_difference(&whole, &split)));
        }
    }
    assert!(failures.is_empty(), "{} case(s) depend on chunking:\n{}", failures.len(), failures.join("\n"));
}
