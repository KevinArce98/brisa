use std::collections::BTreeMap;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::Flags;

use crate::shell_stream::{ShellEvent, is_failure, parse_block_uri};

const BLOCK_LIMIT: usize = 1000;
const CONTEXT_SCAN: i32 = 5000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Block {
    pub command: Option<String>,
    pub status: Option<i32>,
}

#[derive(Default)]
pub struct ShellState {
    pub at_prompt: bool,
    pub running: bool,
    pub blocks: BTreeMap<u64, Block>,
    pub last_finished: Option<u64>,
    /// PSReadLine answers Brisa's key requests (see `LineEditor`).
    pub powershell_editor: bool,
    /// Brisa draws history suggestions, as PSReadLine predicts none itself.
    pub suggest: bool,
    /// PSReadLine's history file, which the suggestions come from.
    pub history_file: Option<std::path::PathBuf>,
}

impl ShellState {
    pub fn apply(&mut self, event: ShellEvent) -> Option<u64> {
        match event {
            ShellEvent::AtPrompt => {
                self.at_prompt = true;
                self.running = false;
            }
            ShellEvent::CommandText { block, text } => self.block(block).command = Some(text),
            ShellEvent::CommandStarted { block } => {
                self.at_prompt = false;
                self.running = true;
                self.block(block);
            }
            ShellEvent::CommandFinished { block, status, seconds } => {
                self.running = false;
                self.block(block).status = Some(status);
                self.last_finished = Some(block);
                return seconds;
            }
            ShellEvent::Editor { suggest, history } => {
                self.powershell_editor = true;
                self.suggest = suggest;
                self.history_file = history;
            }
            ShellEvent::Request(_)
            | ShellEvent::Menu { .. }
            | ShellEvent::Region(_)
            | ShellEvent::Directory(_)
            | ShellEvent::Notify { .. }
            | ShellEvent::Progress(_) => {}
        }
        None
    }

    fn block(&mut self, block: u64) -> &mut Block {
        while self.blocks.len() >= BLOCK_LIMIT && !self.blocks.contains_key(&block) {
            self.blocks.pop_first();
        }
        self.blocks.entry(block).or_default()
    }

    pub fn has_failures(&self) -> bool {
        self.blocks.values().any(|block| block.status.is_some_and(is_failure))
    }

    pub fn failed(&self, block: u64) -> bool {
        self.blocks.get(&block).and_then(|block| block.status).is_some_and(is_failure)
    }

    pub fn last_command(&self) -> Option<&str> {
        self.blocks.values().rev().find_map(|block| block.command.as_deref())
    }
}

pub fn row_block<T>(term: &Term<T>, line: Line) -> Option<u64> {
    let row = &term.grid()[line];
    (0..term.columns()).find_map(|column| {
        let cell = &row[Column(column)];
        cell.extra.as_ref()?;
        parse_block_uri(cell.hyperlink()?.uri())
    })
}

fn row_wraps<T>(term: &Term<T>, line: Line) -> bool {
    term.grid()[line][term.grid().last_column()].flags.contains(Flags::WRAPLINE)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Prompt(u64),
    Command(u64),
    Output(u64),
    Unknown,
}

pub fn classify<T>(term: &Term<T>, from: Line, to: Line) -> Vec<(Line, RowKind)> {
    let topmost = term.grid().topmost_line();
    let mut start = from;
    let limit = Line((from.0 - CONTEXT_SCAN).max(topmost.0));
    while start > limit && row_block(term, start).is_none() {
        start -= 1;
    }
    let mut kinds = Vec::new();
    let mut previous = RowKind::Unknown;
    let mut previous_wraps = false;
    let mut line = start;
    while line <= to {
        let kind = match (row_block(term, line), previous) {
            (Some(block), _) => RowKind::Prompt(block),
            (None, RowKind::Prompt(block) | RowKind::Command(block)) if previous_wraps => RowKind::Command(block),
            (None, RowKind::Prompt(block) | RowKind::Command(block) | RowKind::Output(block)) => RowKind::Output(block),
            (None, RowKind::Unknown) => RowKind::Unknown,
        };
        if line >= from {
            kinds.push((line, kind));
        }
        previous = kind;
        previous_wraps = row_wraps(term, line);
        line += 1;
    }
    kinds
}

pub fn input_start<T>(term: &Term<T>) -> Option<(Line, usize)> {
    let grid = term.grid();
    let cursor = grid.cursor.point.line;
    let limit = Line((cursor.0 - 50).max(grid.topmost_line().0));
    let mut line = cursor;
    while line >= limit {
        let row = &grid[line];
        let last = (0..term.columns()).rev().find(|&column| {
            let cell = &row[Column(column)];
            cell.extra.is_some() && cell.hyperlink().is_some_and(|link| parse_block_uri(link.uri()).is_some())
        });
        if let Some(column) = last {
            return Some((line, column + 1));
        }
        line -= 1;
    }
    None
}

/// What has been typed at the prompt, when the cursor sits at its end with
/// nothing after it, so a suggestion can be drawn there.
pub fn typed_input<T>(term: &Term<T>) -> Option<String> {
    let (line, column) = input_start(term)?;
    let grid = term.grid();
    let cursor = grid.cursor.point;
    if cursor.line < line || cursor.line == line && cursor.column.0 < column || cursor.line.0 - line.0 > 20 {
        return None;
    }
    let columns = term.columns();
    let blank = |cell: &alacritty_terminal::term::cell::Cell| cell.c == ' ' || cell.c == '\0';
    if (cursor.column.0..columns).any(|index| !blank(&grid[cursor.line][Column(index)])) {
        return None;
    }
    let mut text = String::new();
    let mut row = line;
    let mut start = column;
    while row <= cursor.line {
        let end = if row == cursor.line { cursor.column.0 } else { columns };
        for index in start..end {
            let cell = &grid[row][Column(index)];
            if !cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                text.push(cell.c);
            }
        }
        start = 0;
        row += 1;
    }
    Some(text)
}

/// The rest of the newest history entry that starts with what was typed.
pub fn suggestion_for(typed: &str, history: &[String]) -> Option<String> {
    if typed.trim().is_empty() {
        return None;
    }
    history.iter().find_map(|entry| {
        let head = entry.get(..typed.len())?;
        (entry.len() > typed.len() && head.eq_ignore_ascii_case(typed)).then(|| entry[typed.len()..].to_string())
    })
}

pub fn edit_sequence<T>(term: &Term<T>, prefix: &str, mode: char, anchor: (usize, usize), target: (usize, usize)) -> Option<String> {
    let (line, column) = input_start(term)?;
    let offset = term.grid().display_offset() as i32;
    let row = |viewport: usize| (viewport as i32 - offset - line.0).clamp(-9999, 9999);
    Some(format!(
        "{prefix}{mode};{column};{};{};{};{};",
        row(anchor.0),
        anchor.1,
        row(target.0),
        target.1
    ))
}

pub fn word_range<T>(term: &Term<T>, line: usize, column: usize) -> Option<(usize, usize, usize)> {
    let offset = term.grid().display_offset() as i32;
    let point = Point::new(Line(line as i32 - offset), Column(column.min(term.grid().last_column().0)));
    let range = Selection::new(SelectionType::Semantic, point, Side::Left).to_range(term)?;
    (range.start.line == range.end.line).then(|| {
        ((range.start.line.0 + offset) as usize, range.start.column.0, range.end.column.0 + 1)
    })
}

pub fn prompt_starts<T>(term: &Term<T>) -> Vec<Line> {
    let grid = term.grid();
    let mut starts = Vec::new();
    let mut previous = None;
    let mut line = grid.topmost_line();
    while line <= grid.bottommost_line() {
        let block = row_block(term, line);
        if block.is_some() && block != previous {
            starts.push(line);
        }
        previous = block;
        line += 1;
    }
    starts
}

pub fn prompt_target<T>(term: &Term<T>, upward: bool) -> Option<Line> {
    let top = Line(-(term.grid().display_offset() as i32));
    let starts = prompt_starts(term);
    if upward {
        starts.into_iter().rev().find(|line| *line < top)
    } else {
        starts.into_iter().find(|line| *line > top)
    }
}

pub fn block_at<T>(term: &Term<T>, line: Line) -> Option<u64> {
    match classify(term, line, line).first()?.1 {
        RowKind::Prompt(block) | RowKind::Command(block) | RowKind::Output(block) => Some(block),
        RowKind::Unknown => None,
    }
}

pub fn output_text<T>(term: &Term<T>, block: u64) -> Option<String> {
    let (first, last) = output_range(term, block)?;
    let text = term.bounds_to_string(Point::new(first, Column(0)), Point::new(last, term.grid().last_column()));
    let trimmed = text.trim_end();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub fn output_range<T>(term: &Term<T>, block: u64) -> Option<(Line, Line)> {
    let grid = term.grid();
    let first_prompt = {
        let mut line = grid.bottommost_line();
        let mut found = None;
        while line >= grid.topmost_line() {
            match row_block(term, line) {
                Some(owner) if owner == block => found = Some(line),
                Some(owner) if owner < block => break,
                _ => {}
            }
            line -= 1;
        }
        found?
    };
    let rows = classify(term, first_prompt, grid.bottommost_line());
    let output: Vec<Line> = rows
        .iter()
        .take_while(|(_, kind)| !matches!(kind, RowKind::Prompt(owner) if *owner != block))
        .filter(|(_, kind)| *kind == RowKind::Output(block))
        .map(|(line, _)| *line)
        .collect();
    Some((*output.first()?, *output.last()?))
}

#[cfg(test)]
mod suggestion_tests {
    use super::suggestion_for;

    #[test]
    fn suggests_the_newest_entry_that_continues_the_typed_text() {
        let history = vec!["git status".to_string(), "git stash pop".to_string(), "GIT LOG".to_string()];
        assert_eq!(suggestion_for("git st", &history).as_deref(), Some("atus"));
        assert_eq!(suggestion_for("git sta", &history[1..]).as_deref(), Some("sh pop"));
        assert_eq!(suggestion_for("git l", &history).as_deref(), Some("OG"));
        assert_eq!(suggestion_for("git status", &history), None);
        assert_eq!(suggestion_for("  ", &history), None);
        assert_eq!(suggestion_for("é", &["éa".to_string(), "e".to_string()]).as_deref(), Some("a"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell_stream::ShellFilter;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::Processor;
    use std::sync::{Arc, Mutex};

    struct Size(usize, usize);

    impl Dimensions for Size {
        fn total_lines(&self) -> usize {
            self.1
        }
        fn screen_lines(&self) -> usize {
            self.1
        }
        fn columns(&self) -> usize {
            self.0
        }
    }

    fn terminal(script: &[u8]) -> Term<VoidListener> {
        let geometry = crate::images::Geometry { columns: 20, lines: 8, cell_width: 10.0, cell_height: 20.0, scale: 1.0 };
        let mut filter = ShellFilter::new(
            "t".into(),
            Arc::new(Mutex::new(geometry)),
            Arc::new(Mutex::new(Default::default())),
        );
        let mut filtered = Vec::new();
        filter.feed(script, &mut filtered);
        let mut term = Term::new(Config::default(), &Size(20, 8), VoidListener);
        let mut processor: Processor = Processor::new();
        processor.advance(&mut term, &filtered);
        term
    }

    const SESSION: &[u8] = b"\x1b]133;A\x07~ $ \x1b]133;B\x07false\r\n\x1b]133;C\x07oops\r\nmore\r\n\x1b]133;D;1\x07\x1b]133;A\x07~ $ \x1b]133;B\x07echo hi\r\n\x1b]133;C\x07hi\r\n\x1b]133;D;0\x07\x1b]133;A\x07~ $ \x1b]133;B\x07";

    #[test]
    fn rows_are_classified_by_their_prompt_marks() {
        let term = terminal(SESSION);
        let kinds: Vec<RowKind> = classify(&term, Line(0), Line(5)).into_iter().map(|(_, kind)| kind).collect();
        assert_eq!(
            kinds,
            vec![
                RowKind::Prompt(1),
                RowKind::Output(1),
                RowKind::Output(1),
                RowKind::Prompt(2),
                RowKind::Output(2),
                RowKind::Prompt(3),
            ]
        );
    }

    #[test]
    fn output_text_spans_the_block() {
        let term = terminal(SESSION);
        assert_eq!(output_text(&term, 1).as_deref(), Some("oops\nmore"));
        assert_eq!(output_text(&term, 2).as_deref(), Some("hi"));
        assert_eq!(output_text(&term, 3), None);
    }

    #[test]
    fn prompts_are_found_for_navigation() {
        let term = terminal(SESSION);
        assert_eq!(prompt_starts(&term), vec![Line(0), Line(3), Line(5)]);
    }

    #[test]
    fn input_starts_after_the_last_prompt_cell() {
        let term = terminal(SESSION);
        assert_eq!(input_start(&term), Some((Line(5), 4)));
    }

    #[test]
    fn wrapped_commands_are_not_output() {
        let term = terminal(b"\x1b]133;A\x07$ \x1b]133;B\x07echo aaaaaaaaaaaaaaaaaaaaaaaa\r\n\x1b]133;C\x07aaaa\r\n");
        let kinds: Vec<RowKind> = classify(&term, Line(0), Line(2)).into_iter().map(|(_, kind)| kind).collect();
        assert_eq!(kinds, vec![RowKind::Prompt(1), RowKind::Command(1), RowKind::Output(1)]);
    }

    #[test]
    fn state_tracks_failures_and_commands() {
        let mut state = ShellState::default();
        state.apply(ShellEvent::CommandText { block: 4, text: "make".into() });
        state.apply(ShellEvent::CommandStarted { block: 4 });
        let seconds = state.apply(ShellEvent::CommandFinished { block: 4, status: 2, seconds: Some(30) });
        assert_eq!(seconds, Some(30));
        assert!(state.failed(4));
        assert_eq!(state.last_command(), Some("make"));
        state.apply(ShellEvent::CommandFinished { block: 5, status: 130, seconds: None });
        assert!(!state.failed(5));
    }
}
