use std::sync::mpsc;
use std::time::Duration;

use super::search::Regex;
use super::{Emulator, Event, GridSize, Parser, Point, Rgb, Scroll, SelectionKind, Settings, Side};

const CASES_VARIABLE: &str = "BRISA_FUZZ_CASES";
const SEED_VARIABLE: &str = "BRISA_FUZZ_SEED";
const DEFAULT_CASES: u64 = 150;
const STEPS_PER_CASE: usize = 40;
const CASE_TIME_LIMIT: Duration = Duration::from_secs(20);
const PATTERNS: [&str; 8] = ["a", "[a-z]+", "界", "e\u{301}", "(ab|ba)*c?", "\\w+\\s", ".", "^$"];

struct Random(u64);

impl Random {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

fn size(random: &mut Random) -> GridSize {
    let columns = if random.chance(30) { 2 + random.below(3) } else { 2 + random.below(80) };
    let lines = if random.chance(30) { 1 + random.below(2) } else { 1 + random.below(30) };
    GridSize { columns, lines, cell_width: 10.0, cell_height: 20.0 }
}

fn number(random: &mut Random) -> String {
    match random.below(10) {
        0 => String::new(),
        1 => "0".to_string(),
        2 => "65535".to_string(),
        3 => "4294967296".to_string(),
        4 => format!("{}", random.below(5)),
        _ => format!("{}", random.below(300)),
    }
}

fn csi(random: &mut Random, output: &mut Vec<u8>) {
    output.extend_from_slice(b"\x1b[");
    if random.chance(30) {
        output.push(random.pick(b"?>=<!"));
    }
    let count = if random.chance(5) { 40 } else { random.below(5) };
    let numbers: Vec<String> = (0..count).map(|_| number(random)).collect();
    output.extend_from_slice(numbers.join(if random.chance(10) { ":" } else { ";" }).as_bytes());
    if random.chance(15) {
        output.push(random.pick(b" !\"$'*+"));
    }
    output.push(0x40 + random.below(0x3f) as u8);
}

fn string_payload(random: &mut Random, output: &mut Vec<u8>) {
    const PREFIXES: [&str; 19] = [
        "0;",
        "2;",
        "4;1;rgb:ff/00/00",
        "4;3;?",
        "8;;http://x",
        "8;id=1;file:///",
        "10;?",
        "11;?",
        "12;#123",
        "52;c;",
        "52;c;?",
        "104;1",
        "133;A",
        "1337;File=inline=1:",
        "7771;3;4;0;brisa:image/1/",
        "7772;1;c;0;0;brisa:image/1/",
        "7772;0;x;99999;2;brisa:image/1/,brisa:image/2/",
        "7772;0;y;0;3;",
        "7771;",
    ];
    output.extend_from_slice(random.pick(&PREFIXES).as_bytes());
    for _ in 0..random.below(40) {
        let byte = if random.chance(80) { b' ' + random.below(95) as u8 } else { random.below(256) as u8 };
        output.push(byte);
    }
}

fn piece(random: &mut Random, output: &mut Vec<u8>) {
    const TEXT: [&str; 14] =
        ["hello", "界界", "e\u{301}", "👍🏽", "a\u{200d}b", "🇨🇷", "\t", "  word", "x", "Ω", "\u{fe0f}", "\u{301}", "❤", "👨\u{200d}👩"];
    const CONTROLS: [u8; 14] = [b'\r', b'\n', b'\t', 0x08, 0x07, 0x0b, 0x0c, 0x0e, 0x0f, 0x18, 0x1a, 0x7f, 0x00, 0x1b];
    const ESCAPES: [&str; 20] = ["7", "8", "D", "E", "H", "M", "c", "#8", "(0", "(B", ")0", "=", ">", "Z", "*0", "+B", "%G", "6", "9", "n"];
    match random.below(100) {
        0..=29 => output.extend_from_slice(random.pick(&TEXT).as_bytes()),
        30..=39 => output.push(random.pick(&CONTROLS)),
        40..=64 => csi(random, output),
        65..=72 => {
            output.extend_from_slice(b"\x1b");
            output.extend_from_slice(random.pick(&ESCAPES).as_bytes());
        }
        73..=82 => {
            output.extend_from_slice(b"\x1b]");
            string_payload(random, output);
            match random.below(4) {
                0 => output.push(0x07),
                1 => output.extend_from_slice(b"\x1b\\"),
                2 => output.push(0x9c),
                _ => {}
            }
        }
        83..=87 => {
            output.extend_from_slice(random.pick(&[&b"\x1bP"[..], b"\x1b_", b"\x1b^", b"\x1bX"]));
            string_payload(random, output);
            output.extend_from_slice(b"\x1b\\");
        }
        88..=91 => {
            let mode = random.pick(&[1u16, 6, 7, 25, 47, 1047, 1048, 1049, 2004, 2026, 2027, 1000, 1006, 4, 20]);
            output.extend_from_slice(format!("\x1b[?{mode}{}", random.pick(&["h", "l", "$p"])).as_bytes());
        }
        92..=95 => output.extend_from_slice(format!("\x1b[{}u", random.pick(&[">1", ">31", "<1", "<99", "=5;2", "?"])).as_bytes()),
        _ => {
            for _ in 0..random.below(64) {
                output.push(random.below(256) as u8);
            }
        }
    }
}

fn point(random: &mut Random, emulator: &Emulator) -> Point {
    let screen = emulator.lock();
    let top = screen.topmost_line();
    let bottom = screen.bottommost_line();
    let line = top + random.below((bottom - top + 1) as usize) as i32;
    Point::new(line, random.below(screen.columns()))
}

fn check_screen(emulator: &Emulator) {
    let screen = emulator.lock();
    let columns = screen.columns();
    let lines = screen.screen_lines();
    let cursor = screen.cursor_point();
    assert!(cursor.column < columns, "cursor column {} outside {columns} columns", cursor.column);
    assert!(cursor.line >= 0 && (cursor.line as usize) < lines, "cursor line {} outside {lines} lines", cursor.line);
    let renderable = screen.renderable();
    let mut count = 0;
    for cell in renderable.cells {
        count += 1;
        assert!(cell.column < columns, "visible cell column {} outside {columns} columns", cell.column);
        assert!(cell.line < lines, "visible cell line {} outside {lines} lines", cell.line);
    }
    assert!(count <= columns * lines, "{count} visible cells on a {columns}x{lines} screen");
}

fn step(random: &mut Random, emulator: &Emulator, parser: &mut Parser) {
    match random.below(100) {
        0..=59 => {
            let mut bytes = Vec::new();
            for _ in 0..1 + random.below(12) {
                piece(random, &mut bytes);
            }
            let mut rest = &bytes[..];
            while !rest.is_empty() {
                let chunk = 1 + random.below(rest.len());
                parser.advance(emulator, &rest[..chunk]);
                rest = &rest[chunk..];
            }
        }
        60..=67 => emulator.resize(size(random)),
        68..=79 => {
            let start = point(random, emulator);
            let end = point(random, emulator);
            let kind = random.pick(&[SelectionKind::Simple, SelectionKind::Word, SelectionKind::Lines]);
            let side = random.pick(&[Side::Left, Side::Right]);
            let mut screen = emulator.lock();
            match random.below(5) {
                0 => screen.select_all(),
                1 => screen.select_lines(start.line.min(end.line), start.line.max(end.line)),
                2 => screen.clear_selection(),
                _ => {
                    screen.select(kind, start, side);
                    screen.extend_selection(end, random.pick(&[Side::Left, Side::Right]));
                }
            }
            let _ = screen.selection_text();
            let _ = screen.selection_range();
            let _ = screen.word_at(start);
            let (first, last) = if (start.line, start.column) <= (end.line, end.column) { (start, end) } else { (end, start) };
            let _ = screen.text(first, last);
        }
        80..=89 => {
            let Some(mut regex) = Regex::new(random.pick(&PATTERNS)) else { return };
            let origin = point(random, emulator);
            let other = point(random, emulator);
            let screen = emulator.lock();
            let _ = screen.search(&mut regex, origin, random.chance(50));
            let (start, end) = if (origin.line, origin.column) <= (other.line, other.column) { (origin, other) } else { (other, origin) };
            let _ = screen.matches(&mut regex, start, end).take(64).count();
            let _ = screen.next_point(origin);
            let _ = screen.previous_point(origin);
        }
        90..=96 => {
            let scroll = match random.below(5) {
                0 => Scroll::Delta(random.below(40) as i32 - 20),
                1 => Scroll::PageUp,
                2 => Scroll::PageDown,
                3 => Scroll::Top,
                _ => Scroll::Bottom,
            };
            emulator.lock().scroll(scroll);
        }
        _ => {
            let target = point(random, emulator);
            let mut screen = emulator.lock();
            if random.chance(50) {
                screen.scroll_to(target);
            } else {
                screen.clear_scrollback();
            }
        }
    }
}

fn answer(event: Event) {
    match event {
        Event::ClipboardLoad(reply) => drop(reply.answer("clip".to_string())),
        Event::ColorRequest(_, reply) => drop(reply.answer(Rgb { r: 1, g: 2, b: 3 })),
        Event::TextAreaSizeRequest(reply) => drop(reply.answer(GridSize { columns: 80, lines: 24, cell_width: 10.0, cell_height: 20.0 })),
        _ => {}
    }
}

fn run_case(seed: u64) {
    let mut random = Random::new(seed);
    let settings = Settings {
        scrollback: random.pick(&[0, 3, 50, 1000]),
        clipboard_read: random.chance(50),
        grapheme_clustering: random.chance(30),
        ..Settings::default()
    };
    let emulator = Emulator::new(&settings, size(&mut random), answer);
    let mut parser = Parser::default();
    for _ in 0..STEPS_PER_CASE {
        step(&mut random, &emulator, &mut parser);
        check_screen(&emulator);
    }
}

fn seeds() -> Vec<u64> {
    if let Some(seed) = std::env::var(SEED_VARIABLE).ok().and_then(|seed| seed.parse().ok()) {
        return vec![seed];
    }
    let cases = std::env::var(CASES_VARIABLE).ok().and_then(|cases| cases.parse().ok()).unwrap_or(DEFAULT_CASES);
    (1..=cases).collect()
}

#[test]
fn random_input_never_panics_or_hangs() {
    let (sender, receiver) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        for seed in seeds() {
            sender.send(Some(seed)).unwrap();
            run_case(seed);
        }
        sender.send(None).unwrap();
    });
    let mut current = None;
    loop {
        match receiver.recv_timeout(CASE_TIME_LIMIT) {
            Ok(Some(seed)) => current = Some(seed),
            Ok(None) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                panic!("case {current:?} ran longer than {CASE_TIME_LIMIT:?}; repeat it with {SEED_VARIABLE}={}", current.unwrap_or(0))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    if worker.join().is_err() {
        panic!("case {current:?} panicked; repeat it with {SEED_VARIABLE}={}", current.unwrap_or(0));
    }
}
