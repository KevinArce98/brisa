use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write;
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::blocks::ShellState;
use crate::config::builtin_themes;
use crate::emulator::vt::Terminal;
use crate::emulator::{Emulator, Engine, GridSize, Parser, Settings};
use crate::frame::{self, CellMetrics, FrameCache, FrameInput};

const WORDS: [&str; 17] = [
    "build",
    "error",
    "warning",
    "src/main.rs",
    "Compiling",
    "finished",
    "test",
    "ok",
    "0x7ffe12a4",
    "GET",
    "/api/v1/users",
    "200",
    "ms",
    "debug",
    "cache",
    "miss",
    "hit",
];
const COLORS: [u8; 7] = [31, 32, 33, 34, 35, 36, 90];
const ALACRITTY: Settings = Settings {
    scrollback: 10_000,
    cursor_shape: crate::emulator::CursorShape::Block,
    cursor_blinks: false,
    clipboard_read: false,
    engine: Engine::Alacritty,
};
const PLAIN_LINES: usize = 400_000;
const COLORED_LINES: usize = 200_000;
const READ_CHUNK: usize = 64 * 1024;
const PARSE_COLUMNS: usize = 120;
const PARSE_LINES: usize = 40;
const PARSE_RUNS: usize = 5;
const MEMORY_COLUMNS: usize = 200;
const MEMORY_LINES: usize = 50;
const FRAME_COLUMNS: usize = 200;
const FRAME_LINES: usize = 50;
const FRAME_RUNS: usize = 300;

struct CountingAllocator;

static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            LIVE_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            LIVE_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let moved = unsafe { System.realloc(pointer, layout, new_size) };
        if !moved.is_null() {
            LIVE_BYTES.fetch_add(new_size, Ordering::Relaxed);
            LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
        }
        moved
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
        LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
    }
}

fn live_bytes() -> usize {
    LIVE_BYTES.load(Ordering::Relaxed)
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[(self.next() % items.len() as u64) as usize]
    }
}

fn plain_output(newline: &str) -> Vec<u8> {
    let mut random = Random(7);
    let mut output = String::with_capacity(PLAIN_LINES * 80);
    for index in 0..PLAIN_LINES {
        let _ = write!(output, "{index:07}");
        for _ in 0..10 {
            output.push(' ');
            output.push_str(random.pick(&WORDS));
        }
        output.push_str(newline);
    }
    output.into_bytes()
}

fn colored_output(newline: &str) -> Vec<u8> {
    let mut random = Random(7);
    let mut output = String::with_capacity(COLORED_LINES * 190);
    for index in 0..COLORED_LINES {
        let _ = write!(output, "\x1b[2m{index:07}\x1b[0m");
        for _ in 0..10 {
            let color = random.pick(&COLORS);
            let word = random.pick(&WORDS);
            let _ = write!(output, " \x1b[{color}m{word}\x1b[0m");
        }
        output.push_str(newline);
    }
    output.into_bytes()
}

fn full_width_output(columns: usize, rows: usize, colored: bool) -> Vec<u8> {
    let mut random = Random(7);
    let mut output = String::new();
    for _ in 0..rows {
        let mut width = 0;
        while width < columns {
            let word = random.pick(&WORDS);
            let visible = &word[..word.len().min(columns - width)];
            if colored {
                let color = random.pick(&COLORS);
                let _ = write!(output, "\x1b[{color}m{visible}\x1b[0m");
            } else {
                output.push_str(visible);
            }
            width += visible.len();
            if width < columns {
                output.push(' ');
                width += 1;
            }
        }
        output.push_str("\r\n");
    }
    output.into_bytes()
}

const UNICODE_WORDS: [&str; 12] =
    ["café", "naïve", "错误", "日本語", "한국어", "✅", "🚀", "│", "─", "→", "Ünïcödé", "ok"];
const UNICODE_LINES: usize = 200_000;
const TUI_FRAMES: usize = 3_000;

fn unicode_output() -> Vec<u8> {
    let mut random = Random(7);
    let mut output = String::with_capacity(UNICODE_LINES * 90);
    for index in 0..UNICODE_LINES {
        let _ = write!(output, "{index:07}");
        for _ in 0..10 {
            output.push(' ');
            output.push_str(random.pick(&UNICODE_WORDS));
            output.push(' ');
            output.push_str(random.pick(&WORDS));
        }
        output.push_str("\r\n");
    }
    output.into_bytes()
}

fn tui_output() -> Vec<u8> {
    let mut random = Random(7);
    let mut output = String::new();
    for frame in 0..TUI_FRAMES {
        output.push_str("\x1b[?25l\x1b[H");
        for row in 0..PARSE_LINES {
            let _ = write!(output, "\x1b[{};1H\x1b[7m{:>5}\x1b[0m ", row + 1, frame + row);
            let mut width = 6;
            while width + 12 < PARSE_COLUMNS {
                let color = random.pick(&COLORS);
                let word = random.pick(&WORDS);
                let _ = write!(output, "\x1b[{color}m{word:<11}\x1b[0m ");
                width += 12;
            }
            output.push_str("\x1b[K");
        }
        let _ = write!(output, "\x1b[{};{}H\x1b[?25h", PARSE_LINES, PARSE_COLUMNS / 2);
    }
    output.into_bytes()
}

fn region_output() -> Vec<u8> {
    let mut output = format!("\x1b[2;{}r\x1b[{};1H", PARSE_LINES - 1, PARSE_LINES - 1).into_bytes();
    output.extend(plain_output("\r\n"));
    output.extend_from_slice(b"\x1b[r");
    output
}

fn grid(columns: usize, lines: usize) -> GridSize {
    GridSize { columns, lines, cell_width: 8.0, cell_height: 16.0 }
}

struct Timing {
    best: Duration,
    median: Duration,
}

fn measure(runs: usize, mut run: impl FnMut() -> Duration) -> Timing {
    run();
    let mut samples: Vec<Duration> = (0..runs).map(|_| run()).collect();
    samples.sort();
    Timing { best: samples[0], median: samples[samples.len() / 2] }
}

fn report_throughput(label: &str, bytes: usize, timing: Timing) {
    let megabytes = bytes as f64 / 1_000_000.0;
    println!(
        "{label:<18} {megabytes:5.1} MB   best {:.3} s   median {:.3} s   {:.0} MB/s",
        timing.best.as_secs_f64(),
        timing.median.as_secs_f64(),
        megabytes / timing.median.as_secs_f64()
    );
}

fn parse_once(output: &[u8]) -> Duration {
    let emulator = Emulator::new(&ALACRITTY, grid(PARSE_COLUMNS, PARSE_LINES), |_| {});
    let mut parser = Parser::default();
    let start = Instant::now();
    for chunk in output.chunks(READ_CHUNK) {
        parser.advance(&emulator, chunk);
    }
    let elapsed = start.elapsed();
    assert_eq!(emulator.lock().topmost_line(), -(Settings::default().scrollback as i32));
    elapsed
}

fn native_parse_once(output: &[u8]) -> Duration {
    let mut terminal = Terminal::new(&Settings::default(), grid(PARSE_COLUMNS, PARSE_LINES));
    let start = Instant::now();
    for chunk in output.chunks(READ_CHUNK) {
        terminal.advance(chunk);
    }
    let elapsed = start.elapsed();
    assert_eq!(terminal.topmost_line(), -(Settings::default().scrollback as i32));
    elapsed
}

#[test]
#[ignore]
fn native_parse_plain() {
    let output = plain_output("\r\n");
    report_throughput("native plain", output.len(), measure(PARSE_RUNS, || native_parse_once(&output)));
}

#[test]
#[ignore]
fn native_parse_colored() {
    let output = colored_output("\r\n");
    report_throughput("native colored", output.len(), measure(PARSE_RUNS, || native_parse_once(&output)));
}

fn compare_engines(label: &str, output: &[u8]) {
    let alacritty = measure(PARSE_RUNS, || {
        let emulator = Emulator::new(&ALACRITTY, grid(PARSE_COLUMNS, PARSE_LINES), |_| {});
        let mut parser = Parser::default();
        let start = Instant::now();
        for chunk in output.chunks(READ_CHUNK) {
            parser.advance(&emulator, chunk);
        }
        let elapsed = start.elapsed();
        black_box(emulator.lock().cursor_point());
        elapsed
    });
    report_throughput(&format!("parse {label}"), output.len(), alacritty);
    let native = measure(PARSE_RUNS, || {
        let mut terminal = Terminal::new(&Settings::default(), grid(PARSE_COLUMNS, PARSE_LINES));
        let start = Instant::now();
        for chunk in output.chunks(READ_CHUNK) {
            terminal.advance(chunk);
        }
        let elapsed = start.elapsed();
        black_box(terminal.cursor_point());
        elapsed
    });
    report_throughput(&format!("native {label}"), output.len(), native);
}

fn truecolor_output(columns: usize, rows: usize) -> Vec<u8> {
    let mut random = Random(7);
    let mut output = String::new();
    for _ in 0..rows {
        let mut width = 0;
        while width < columns {
            let word = random.pick(&WORDS);
            let visible = &word[..word.len().min(columns - width)];
            let color = random.next();
            let _ = write!(output, "\x1b[38;2;{};{};{}m{visible}\x1b[0m", color as u8, (color >> 8) as u8, (color >> 16) as u8);
            width += visible.len();
            if width < columns {
                output.push(' ');
                width += 1;
            }
        }
        output.push_str("\r\n");
    }
    output.into_bytes()
}

#[test]
#[ignore]
fn truecolor_memory() {
    let rows = 5 * (Settings::default().scrollback + MEMORY_LINES);
    let output = truecolor_output(MEMORY_COLUMNS, rows);
    let report = |label: &str, bytes: usize| {
        println!(
            "{label:<18} {MEMORY_COLUMNS}x{MEMORY_LINES} + {} scrollback   {:.1} MB of RGB words   full {:.1} MB",
            Settings::default().scrollback,
            output.len() as f64 / 1_000_000.0,
            bytes as f64 / 1_000_000.0
        );
    };
    let before = live_bytes();
    let mut parser = Parser::default();
    let emulator = Emulator::new(&ALACRITTY, grid(MEMORY_COLUMNS, MEMORY_LINES), |_| {});
    for chunk in output.chunks(READ_CHUNK) {
        parser.advance(&emulator, chunk);
    }
    report("memory truecolor", live_bytes().saturating_sub(before));
    drop(emulator);
    drop(parser);
    let before = live_bytes();
    let mut terminal = Terminal::new(&Settings::default(), grid(MEMORY_COLUMNS, MEMORY_LINES));
    for chunk in output.chunks(READ_CHUNK) {
        terminal.advance(chunk);
    }
    report("native truecolor", live_bytes().saturating_sub(before));
}

#[test]
#[ignore]
fn truecolor() {
    compare_engines("truecolor", &truecolor_output(PARSE_COLUMNS, COLORED_LINES / 2));
}

#[test]
#[ignore]
fn unicode() {
    compare_engines("unicode", &unicode_output());
}

#[test]
#[ignore]
fn tui() {
    compare_engines("tui", &tui_output());
}

#[test]
#[ignore]
fn scroll_region() {
    compare_engines("region", &region_output());
}

fn report_native_memory(label: &str, colored: bool) {
    let rows = Settings::default().scrollback + MEMORY_LINES;
    let output = full_width_output(MEMORY_COLUMNS, rows, colored);
    let before = live_bytes();
    let mut terminal = Terminal::new(&Settings::default(), grid(MEMORY_COLUMNS, MEMORY_LINES));
    let empty = live_bytes().saturating_sub(before);
    for chunk in output.chunks(READ_CHUNK) {
        terminal.advance(chunk);
    }
    let full = live_bytes().saturating_sub(before);
    assert_eq!(terminal.topmost_line(), -(Settings::default().scrollback as i32));
    println!(
        "{label:<18} {MEMORY_COLUMNS}x{MEMORY_LINES} + {} scrollback   empty {:.0} KB   full {:.1} MB   {:.1} bytes/cell",
        Settings::default().scrollback,
        empty as f64 / 1_000.0,
        full as f64 / 1_000_000.0,
        full as f64 / (rows * MEMORY_COLUMNS) as f64
    );
}

#[test]
#[ignore]
fn native_pane_memory() {
    report_native_memory("native memory", false);
    report_native_memory("native colored", true);
}

#[test]
#[ignore]
fn parse_plain() {
    let output = plain_output("\r\n");
    report_throughput("parse plain", output.len(), measure(PARSE_RUNS, || parse_once(&output)));
}

#[test]
#[ignore]
fn parse_colored() {
    let output = colored_output("\r\n");
    report_throughput("parse colored", output.len(), measure(PARSE_RUNS, || parse_once(&output)));
}

fn report_pane_memory(label: &str, colored: bool) {
    let rows = Settings::default().scrollback + MEMORY_LINES;
    let output = full_width_output(MEMORY_COLUMNS, rows, colored);
    let before = live_bytes();
    let mut parser = Parser::default();
    let parser_bytes = live_bytes().saturating_sub(before);
    let emulator = Emulator::new(&ALACRITTY, grid(MEMORY_COLUMNS, MEMORY_LINES), |_| {});
    let empty = live_bytes().saturating_sub(before);
    for chunk in output.chunks(READ_CHUNK) {
        parser.advance(&emulator, chunk);
    }
    let full = live_bytes().saturating_sub(before);
    assert_eq!(emulator.lock().topmost_line(), -(Settings::default().scrollback as i32));
    println!(
        "{label:<18} {MEMORY_COLUMNS}x{MEMORY_LINES} + {} scrollback   parser {:.0} KB   empty {:.0} KB   full {:.1} MB   {:.1} bytes/cell",
        Settings::default().scrollback,
        parser_bytes as f64 / 1_000.0,
        empty as f64 / 1_000.0,
        full as f64 / 1_000_000.0,
        (full - parser_bytes) as f64 / (rows * MEMORY_COLUMNS) as f64
    );
}

#[test]
#[ignore]
fn pane_memory() {
    report_pane_memory("memory plain", false);
    report_pane_memory("memory colored", true);
}

fn report_frame_build(label: &str, colored: bool, engine: Engine) {
    let emulator = Emulator::new(&Settings { engine, ..Settings::default() }, grid(FRAME_COLUMNS, FRAME_LINES), |_| {});
    emulator.feed(&full_width_output(FRAME_COLUMNS, FRAME_LINES * 2, colored));
    let themes = builtin_themes();
    let shell = ShellState::default();
    let input = FrameInput {
        theme: &themes[0],
        cell: CellMetrics { width: 8.0, height: 16.0, font_size: 13.0 },
        origin: (0.0, 0.0),
        padding: 8.0,
        scale: 2.0,
        focused: true,
        blink_visible: true,
        shell: &shell,
        matches: &[],
        current_match: None,
    };
    let screen = emulator.lock();
    let timing = measure(FRAME_RUNS, || {
        let start = Instant::now();
        black_box(frame::build(&screen, &input, &mut FrameCache::default()));
        start.elapsed()
    });
    let mut cache = FrameCache::default();
    let mut focused = true;
    let redrawn = measure(FRAME_RUNS, || {
        focused = !focused;
        let input = FrameInput { focused, ..input };
        let start = Instant::now();
        black_box(frame::build(&screen, &input, &mut cache));
        start.elapsed()
    });
    let unchanged = measure(FRAME_RUNS, || {
        let start = Instant::now();
        black_box(frame::build(&screen, &input, &mut cache));
        start.elapsed()
    });
    println!(
        "{label:<18} {FRAME_COLUMNS}x{FRAME_LINES}   best {:.0} µs   median {:.0} µs   redrawn {:.0} µs   unchanged {:.0} µs",
        timing.best.as_secs_f64() * 1_000_000.0,
        timing.median.as_secs_f64() * 1_000_000.0,
        redrawn.median.as_secs_f64() * 1_000_000.0,
        unchanged.median.as_secs_f64() * 1_000_000.0
    );
}

#[test]
#[ignore]
fn frame_build() {
    report_frame_build("frame plain", false, Engine::Alacritty);
    report_frame_build("frame colored", true, Engine::Alacritty);
    report_frame_build("native frame plain", false, Engine::Brisa);
    report_frame_build("native frame color", true, Engine::Brisa);
}

#[cfg(unix)]
mod pty {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use super::{PARSE_COLUMNS, PARSE_LINES, colored_output, grid, measure, plain_output, report_throughput};
    use crate::emulator::{Command, Emulator, Engine, Event, Settings};
    use crate::images::{Geometry, ImageStore};
    use crate::shell_stream::ShellFilter;

    const RUNS: usize = 3;

    struct DataFile(PathBuf);

    impl DataFile {
        fn write(name: &str, bytes: &[u8]) -> Self {
            let path = std::env::temp_dir().join(format!("brisa-bench-{}-{name}.txt", std::process::id()));
            std::fs::write(&path, bytes).unwrap();
            Self(path)
        }
    }

    impl Drop for DataFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn cat_until_cursor_report(path: &Path, engine: Engine) -> Duration {
        let (replied, reply) = mpsc::channel();
        let size = grid(PARSE_COLUMNS, PARSE_LINES);
        let emulator = Emulator::new(&Settings { engine, ..Settings::default() }, size, move |event| {
            if let Event::PtyWrite(_) = event {
                let _ = replied.send(());
            }
        });
        let geometry = Geometry { columns: PARSE_COLUMNS, lines: PARSE_LINES, cell_width: 8.0, cell_height: 16.0, scale: 1.0 };
        let mut filter = ShellFilter::new(
            "bench".to_string(),
            Arc::new(Mutex::new(geometry)),
            Arc::new(Mutex::new(ImageStore::default())),
        );
        let command = Command {
            program: "/bin/sh".to_string(),
            args: vec![
                "-c".to_string(),
                "cat \"$1\"; printf '\\033[6n'; exec sleep 60".to_string(),
                "sh".to_string(),
                path.to_string_lossy().into_owned(),
            ],
            working_directory: None,
            env: HashMap::new(),
        };
        let start = Instant::now();
        let pty = emulator
            .spawn(
                command,
                size,
                0,
                Box::new(move |input, output| {
                    filter.feed(input, output);
                    filter.take_events();
                }),
            )
            .unwrap();
        reply.recv_timeout(Duration::from_secs(60)).expect("terminal never answered ESC[6n");
        let elapsed = start.elapsed();
        pty.shutdown();
        elapsed
    }

    #[test]
    #[ignore]
    fn pty_plain() {
        let output = plain_output("\n");
        let file = DataFile::write("plain", &output);
        report_throughput("pty plain", output.len(), measure(RUNS, || cat_until_cursor_report(&file.0, Engine::Alacritty)));
        report_throughput("native pty plain", output.len(), measure(RUNS, || cat_until_cursor_report(&file.0, Engine::Brisa)));
    }

    #[test]
    #[ignore]
    fn pty_colored() {
        let output = colored_output("\n");
        let file = DataFile::write("colored", &output);
        report_throughput("pty colored", output.len(), measure(RUNS, || cat_until_cursor_report(&file.0, Engine::Alacritty)));
        report_throughput("native pty color", output.len(), measure(RUNS, || cat_until_cursor_report(&file.0, Engine::Brisa)));
    }
}
