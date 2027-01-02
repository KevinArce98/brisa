use std::collections::BTreeMap;

use crate::emulator::{Point, Screen};
use crate::shell::{LineEditor, ShellKind};
use crate::shell_stream::{ShellEvent, is_failure, parse_block_uri, parse_command_uri};

pub const BLOCK_LIMIT: usize = 1000;
const CONTEXT_SCAN: i32 = 5000;
const LEADING_COLUMNS: usize = 4;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Block {
    pub command: Option<String>,
    pub status: Option<i32>,
}

#[derive(Default)]
pub struct ShellState {
    pub at_prompt: bool,
    pub running: bool,
    running_block: Option<u64>,
    pub blocks: BTreeMap<u64, Block>,
    pub last_finished: Option<u64>,
    pub editor: Option<LineEditor>,
    pub draw_suggestions: bool,
    pub history_file: Option<std::path::PathBuf>,
}

impl ShellState {
    pub fn apply(&mut self, event: ShellEvent) -> Option<u64> {
        match event {
            ShellEvent::AtPrompt => {
                self.at_prompt = true;
                self.running = false;
                self.running_block = None;
            }
            ShellEvent::CommandText { block, text } => self.block(block).command = Some(text),
            ShellEvent::CommandStarted { block } => {
                self.at_prompt = false;
                if !self.running {
                    self.running_block = Some(block);
                }
                self.running = true;
                self.editor = None;
                self.block(block);
            }
            ShellEvent::CommandFinished { block, status, seconds } => {
                if self.running_block.is_none_or(|running| running == block) {
                    self.running = false;
                    self.running_block = None;
                }
                self.block(block).status = Some(status);
                self.last_finished = Some(block);
                return seconds;
            }
            ShellEvent::Editor { editor, draw_suggestions, history_file } => {
                self.editor = Some(editor);
                self.draw_suggestions = draw_suggestions;
                self.history_file = history_file;
            }
            ShellEvent::Request(_)
            | ShellEvent::Menu { .. }
            | ShellEvent::Region(_)
            | ShellEvent::Directory(_)
            | ShellEvent::Notify { .. }
            | ShellEvent::Progress(_)
            | ShellEvent::Status(_)
            | ShellEvent::Reply(_)
            | ShellEvent::ImagesChanged => {}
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
        self.blocks.values().next_back()?.command.as_deref()
    }

    pub fn command_to_run_again(&self, kind: ShellKind) -> Option<&str> {
        let Some((latest, block)) = self.blocks.last_key_value() else {
            return match kind {
                ShellKind::Zsh => Some("fc -e -"),
                ShellKind::Bash => Some("fc -s"),
                _ => None,
            };
        };
        let ran_in_this_shell = self.last_finished == Some(*latest);
        block.command.as_deref().or((kind == ShellKind::Zsh && ran_in_this_shell).then_some("fc -e -"))
    }

    pub fn commands(&self) -> impl Iterator<Item = &str> {
        self.blocks.values().rev().filter_map(|block| block.command.as_deref())
    }
}

pub fn row_block(term: &Screen, line: i32) -> Option<u64> {
    (0..term.columns()).find_map(|column| parse_block_uri(&term.cell(Point::new(line, column)).hyperlink_uri()?))
}

fn command_row(term: &Screen, line: i32) -> Option<u64> {
    parse_command_uri(&term.cell(Point::new(line, 0)).hyperlink_uri()?)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Prompt(u64),
    Command(u64),
    Output(u64),
    Unknown,
}

pub fn classify(term: &Screen, from: i32, to: i32) -> Vec<(i32, RowKind)> {
    let mut start = from;
    let limit = (from - CONTEXT_SCAN).max(term.topmost_line());
    while start > limit && row_block(term, start).is_none() {
        start -= 1;
    }
    let mut kinds = Vec::new();
    let mut previous = RowKind::Unknown;
    let mut previous_wraps = false;
    for line in start..=to {
        let kind = match (row_block(term, line), previous) {
            (Some(block), _) => RowKind::Prompt(block),
            (None, RowKind::Prompt(block) | RowKind::Command(block)) if previous_wraps || command_row(term, line) == Some(block) => {
                RowKind::Command(block)
            }
            (None, RowKind::Prompt(block) | RowKind::Command(block) | RowKind::Output(block)) => RowKind::Output(block),
            (None, RowKind::Unknown) => RowKind::Unknown,
        };
        if line >= from {
            kinds.push((line, kind));
        }
        previous = kind;
        previous_wraps = term.wraps(line);
    }
    kinds
}

pub fn classify_for(term: &Screen, shell: &ShellState, from: i32, to: i32) -> Vec<(i32, RowKind)> {
    let mut kinds = classify(term, from, to);
    let unowned = kinds.iter().take_while(|(_, kind)| *kind == RowKind::Unknown).count();
    let scan_was_cut_short = from - CONTEXT_SCAN > term.topmost_line();
    if unowned == 0 || !scan_was_cut_short {
        return kinds;
    }
    let next_prompt = match kinds.get(unowned) {
        Some((_, RowKind::Prompt(block))) => Some(*block),
        _ => {
            let bottom = term.bottommost_line();
            let scan_end = bottom.min(to.saturating_add(CONTEXT_SCAN));
            let found = (to + 1..=scan_end).find_map(|line| row_block(term, line));
            if found.is_none() && scan_end < bottom {
                return kinds;
            }
            found
        }
    };
    let owner = match next_prompt {
        Some(next) => shell.blocks.range(..next).next_back().map(|(block, _)| *block),
        None => shell.blocks.keys().next_back().copied(),
    };
    if let Some(owner) = owner {
        for (_, kind) in kinds.iter_mut().take(unowned) {
            *kind = RowKind::Output(owner);
        }
    }
    kinds
}

pub fn input_start(term: &Screen) -> Option<(i32, usize)> {
    let cursor = term.cursor_point().line;
    let limit = (cursor - 50).max(term.topmost_line());
    (limit..=cursor).rev().find_map(|line| {
        let last = (0..term.columns())
            .rev()
            .find(|&column| term.cell(Point::new(line, column)).hyperlink_uri().is_some_and(|uri| parse_block_uri(&uri).is_some()))?;
        Some((line, last + 1))
    })
}

pub fn input_ending_at_cursor(term: &Screen) -> Option<String> {
    let (line, column) = input_start(term)?;
    let cursor = term.cursor_point();
    if cursor.line < line || cursor.line == line && cursor.column < column || cursor.line - line > 20 {
        return None;
    }
    let columns = term.columns();
    if (cursor.column..columns).any(|index| !term.cell(Point::new(cursor.line, index)).is_blank()) {
        return None;
    }
    let mut text = String::new();
    let mut start = column;
    for row in line..=cursor.line {
        let end = if row == cursor.line { cursor.column } else { columns };
        for index in start..end {
            let cell = term.cell(Point::new(row, index));
            if !cell.is_spacer() {
                text.push(cell.character());
            }
        }
        start = 0;
    }
    Some(text)
}

pub fn suggestion_for<'a>(typed: &str, history: impl IntoIterator<Item = &'a str>) -> Option<String> {
    if typed.trim().is_empty() {
        return None;
    }
    history.into_iter().find_map(|entry| {
        let head = entry.get(..typed.len())?;
        (entry.len() > typed.len() && head.eq_ignore_ascii_case(typed)).then(|| entry[typed.len()..].to_string())
    })
}

pub fn edit_sequence(term: &Screen, prefix: &str, mode: char, anchor: (usize, usize), target: (usize, usize)) -> Option<String> {
    let (line, column) = input_start(term)?;
    let offset = term.display_offset() as i32;
    let row = |viewport: usize| (viewport as i32 - offset - line).clamp(-9999, 9999);
    Some(format!("{prefix}{mode};{column};{};{};{};{};", row(anchor.0), anchor.1, row(target.0), target.1))
}

pub fn word_range(term: &Screen, line: usize, column: usize) -> Option<(usize, usize, usize)> {
    let offset = term.display_offset() as i32;
    let (start, end) = term.word_at(term.point_at(line, column.min(term.last_column())))?;
    (start.line == end.line).then(|| ((start.line + offset) as usize, start.column, end.column + 1))
}

pub fn prompt_starts(term: &Screen) -> Vec<i32> {
    let mut starts = Vec::new();
    let mut previous = None;
    for line in term.topmost_line()..=term.bottommost_line() {
        let block = row_block(term, line);
        if block.is_some() && block != previous {
            starts.push(line);
        }
        previous = block;
    }
    starts
}

fn leading_block(term: &Screen, line: i32) -> Option<u64> {
    (0..term.columns().min(LEADING_COLUMNS)).find_map(|column| parse_block_uri(&term.cell(Point::new(line, column)).hyperlink_uri()?))
}

pub fn prompt_marks(term: &Screen, shell: &ShellState) -> Vec<(i32, bool)> {
    let mut marks = Vec::new();
    let mut previous = None;
    for line in term.topmost_line()..=term.bottommost_line() {
        let block = leading_block(term, line);
        if let Some(block) = block
            && previous != Some(block)
        {
            marks.push((line, shell.failed(block)));
        }
        previous = block;
    }
    marks
}

pub fn prompt_target(term: &Screen, upward: bool) -> Option<i32> {
    let top = -(term.display_offset() as i32);
    let starts = prompt_starts(term);
    if upward { starts.into_iter().rev().find(|line| *line < top) } else { starts.into_iter().find(|line| *line > top) }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub prompt: i32,
    pub text: String,
    pub failed: bool,
}

pub fn sticky_header(term: &Screen, shell: &ShellState) -> Option<Header> {
    if shell.blocks.is_empty() || term.mode().alt_screen {
        return None;
    }
    let top = -(term.display_offset() as i32);
    let topmost = term.topmost_line();
    if leading_block(term, top).is_some() {
        return None;
    }
    let limit = (top - CONTEXT_SCAN).max(topmost);
    let (found, block) = (limit..top).rev().find_map(|line| Some((line, leading_block(term, line)?)))?;
    let mut prompt = found;
    while prompt > topmost && leading_block(term, prompt - 1) == Some(block) {
        prompt -= 1;
    }
    let mut end = found;
    while end < top && (term.wraps(end) || leading_block(term, end + 1) == Some(block)) {
        end += 1;
    }
    if end >= top {
        return None;
    }
    let typed = shell.blocks.get(&block)?.command.as_deref().map(str::trim).filter(|command| !command.is_empty()).map(str::to_string);
    let text = typed.unwrap_or_else(|| term.text(Point::new(found, 0), Point::new(end, term.last_column())).replace('\n', " "));
    let mut lines = text.trim().lines();
    let first = lines.next()?.trim_end();
    let text = if lines.next().is_some() { format!("{first} …") } else { first.to_string() };
    Some(Header { prompt, text, failed: shell.failed(block) })
}

pub fn block_at(term: &Screen, line: i32) -> Option<u64> {
    match classify(term, line, line).first()?.1 {
        RowKind::Prompt(block) | RowKind::Command(block) | RowKind::Output(block) => Some(block),
        RowKind::Unknown => None,
    }
}

pub fn output_text(term: &Screen, block: u64) -> Option<String> {
    let (first, last) = output_range(term, block)?;
    let text = term.text(Point::new(first, 0), Point::new(last, term.last_column()));
    let trimmed = text.trim_end();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub fn output_range(term: &Screen, block: u64) -> Option<(i32, i32)> {
    let bottom = term.bottommost_line();
    let mut first_prompt = None;
    for line in (term.topmost_line()..=bottom).rev() {
        match row_block(term, line) {
            Some(owner) if owner == block => first_prompt = Some(line),
            Some(owner) if owner < block => break,
            _ => {}
        }
    }
    let rows = classify(term, first_prompt?, bottom);
    let output: Vec<i32> = rows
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
        let history = ["git status", "git stash pop", "GIT LOG"];
        assert_eq!(suggestion_for("git st", history).as_deref(), Some("atus"));
        assert_eq!(suggestion_for("git sta", history[1..].iter().copied()).as_deref(), Some("sh pop"));
        assert_eq!(suggestion_for("git l", history).as_deref(), Some("OG"));
        assert_eq!(suggestion_for("git status", history), None);
        assert_eq!(suggestion_for("  ", history), None);
        assert_eq!(suggestion_for("é", ["éa", "e"]).as_deref(), Some("a"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulator::Emulator;
    use crate::shell::ShellKind;
    use crate::shell_stream::ShellFilter;
    use std::sync::{Arc, Mutex};

    fn terminal(script: &[u8]) -> Emulator {
        let geometry = crate::images::Geometry { columns: 20, lines: 8, cell_width: 10.0, cell_height: 20.0, scale: 1.0 };
        let mut filter = ShellFilter::new("t".into(), Arc::new(Mutex::new(geometry)), Arc::new(Mutex::new(Default::default())));
        let mut filtered = Vec::new();
        filter.feed(script, &mut filtered);
        let term = Emulator::headless(20, 8);
        term.feed(&filtered);
        term
    }

    const SESSION: &[u8] = b"\x1b]133;A\x07~ $ \x1b]133;B\x07false\r\n\x1b]133;C\x07oops\r\nmore\r\n\x1b]133;D;1\x07\x1b]133;A\x07~ $ \x1b]133;B\x07echo hi\r\n\x1b]133;C\x07hi\r\n\x1b]133;D;0\x07\x1b]133;A\x07~ $ \x1b]133;B\x07";

    #[test]
    fn a_command_of_several_lines_is_not_part_of_its_output() {
        let term = terminal(
            b"\x1b]133;A\x07~ $ \x1b]133;B\x07for i in 1 2; do\r\n  echo $i\r\n\r\ndone\r\n\x1b]133;C\x071\r\n2\r\n\x1b]133;D;0\x07\x1b]133;A\x07~ $ \x1b]133;B\x07",
        );
        let term = term.lock();
        let kinds: Vec<RowKind> = classify(&term, 0, 6).into_iter().map(|(_, kind)| kind).collect();
        let command = RowKind::Command(1);
        assert_eq!(kinds, [RowKind::Prompt(1), command, command, command, RowKind::Output(1), RowKind::Output(1), RowKind::Prompt(2)]);
        assert_eq!(output_text(&term, 1).as_deref(), Some("1\n2"));
    }

    #[test]
    fn programs_cannot_mark_their_output_as_the_command() {
        let term = terminal(
            b"\x1b]133;A\x07~ $ \x1b]133;B\x07cat x\r\n\x1b]133;C\x07one\r\ntwo\r\n\x1b]7773;brisa:block/1;brisa:command/1\x07three\r\n",
        );
        assert_eq!(output_text(&term.lock(), 1).as_deref(), Some("one\ntwo\nthree"));
    }

    #[test]
    fn rows_are_classified_by_their_prompt_marks() {
        let term = terminal(SESSION);
        let kinds: Vec<RowKind> = classify(&term.lock(), 0, 5).into_iter().map(|(_, kind)| kind).collect();
        assert_eq!(
            kinds,
            vec![RowKind::Prompt(1), RowKind::Output(1), RowKind::Output(1), RowKind::Prompt(2), RowKind::Output(2), RowKind::Prompt(3),]
        );
    }

    #[test]
    fn output_text_spans_the_block() {
        let term = terminal(SESSION);
        let term = term.lock();
        assert_eq!(output_text(&term, 1).as_deref(), Some("oops\nmore"));
        assert_eq!(output_text(&term, 2).as_deref(), Some("hi"));
        assert_eq!(output_text(&term, 3), None);
    }

    #[test]
    fn prompts_are_found_for_navigation() {
        let term = terminal(SESSION);
        assert_eq!(prompt_starts(&term.lock()), vec![0, 3, 5]);
    }

    #[test]
    fn prompt_marks_flag_the_prompts_of_failed_commands() {
        let term = terminal(SESSION);
        let mut shell = ShellState::default();
        shell.apply(ShellEvent::CommandFinished { block: 1, status: 1, seconds: None });
        shell.apply(ShellEvent::CommandFinished { block: 2, status: 0, seconds: None });
        assert_eq!(prompt_marks(&term.lock(), &shell), vec![(0, true), (3, false), (5, false)]);
    }

    #[test]
    fn input_starts_after_the_last_prompt_cell() {
        let term = terminal(SESSION);
        assert_eq!(input_start(&term.lock()), Some((5, 4)));
    }

    #[test]
    fn wrapped_commands_are_not_output() {
        let term = terminal(b"\x1b]133;A\x07$ \x1b]133;B\x07echo aaaaaaaaaaaaaaaaaaaaaaaa\r\n\x1b]133;C\x07aaaa\r\n");
        let kinds: Vec<RowKind> = classify(&term.lock(), 0, 2).into_iter().map(|(_, kind)| kind).collect();
        assert_eq!(kinds, vec![RowKind::Prompt(1), RowKind::Command(1), RowKind::Output(1)]);
    }

    fn long_session(command: &str, lines: usize) -> Emulator {
        let mut script = format!("\x1b]133;A\x07$ \x1b]133;B\x07{command}\r\n\x1b]133;C\x07").into_bytes();
        for number in 1..=lines {
            script.extend_from_slice(format!("{number}\r\n").as_bytes());
        }
        terminal(&script)
    }

    #[test]
    fn the_header_names_the_command_whose_prompt_scrolled_away() {
        let term = long_session("seq 12", 12);
        let mut shell = ShellState::default();
        assert_eq!(sticky_header(&term.lock(), &shell), None);
        shell.apply(ShellEvent::CommandStarted { block: 1 });
        assert_eq!(sticky_header(&term.lock(), &shell), Some(Header { prompt: -6, text: "$ seq 12".into(), failed: false }));
        shell.apply(ShellEvent::CommandText { block: 1, text: "seq 12\necho done\n".into() });
        shell.apply(ShellEvent::CommandFinished { block: 1, status: 1, seconds: None });
        assert_eq!(sticky_header(&term.lock(), &shell), Some(Header { prompt: -6, text: "seq 12 …".into(), failed: true }));
    }

    #[test]
    fn no_header_while_the_prompt_or_its_command_is_at_the_top() {
        let mut shell = ShellState::default();
        shell.apply(ShellEvent::CommandStarted { block: 1 });
        assert_eq!(sticky_header(&terminal(SESSION).lock(), &shell), None);

        let term = long_session("echo aaaaaaaaaaaaaaaaaaaaaaaa", 12);
        let mut screen = term.lock();
        let header = sticky_header(&screen, &shell).expect("the command scrolled away");
        assert_eq!(header.prompt, -7);
        screen.scroll(crate::emulator::Scroll::Delta(7));
        assert_eq!(sticky_header(&screen, &shell), None);
        screen.scroll(crate::emulator::Scroll::Delta(-1));
        assert_eq!(sticky_header(&screen, &shell), None);
        screen.scroll(crate::emulator::Scroll::Delta(-1));
        assert_eq!(sticky_header(&screen, &shell).map(|header| header.prompt), Some(-7));
        drop(screen);

        term.feed(b"\x1b[?1049h");
        assert_eq!(sticky_header(&term.lock(), &shell), None);
    }

    #[test]
    fn long_output_keeps_its_block_beyond_the_scan_window() {
        let mut script = b"\x1b]133;A\x07$ \x1b]133;B\x07seq\r\n\x1b]133;C\x07".to_vec();
        for number in 0..6000 {
            script.extend_from_slice(format!("{number}\r\n").as_bytes());
        }
        script.extend_from_slice(b"\x1b]133;D;1\x07\x1b]133;A\x07$ \x1b]133;B\x07");
        let term = terminal(&script);
        let mut state = ShellState::default();
        state.apply(ShellEvent::CommandStarted { block: 1 });
        state.apply(ShellEvent::CommandFinished { block: 1, status: 1, seconds: None });
        let term = term.lock();
        let kinds: Vec<RowKind> = classify_for(&term, &state, 0, 7).into_iter().map(|(_, kind)| kind).collect();
        assert_eq!(kinds[..7], [RowKind::Output(1); 7]);
        assert_eq!(kinds[7], RowKind::Prompt(2));
        assert_eq!(classify(&term, 0, 0)[0].1, RowKind::Unknown);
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

    #[test]
    fn running_again_never_picks_an_older_command() {
        let mut state = ShellState::default();
        assert_eq!(state.command_to_run_again(ShellKind::Zsh), Some("fc -e -"));
        assert_eq!(state.command_to_run_again(ShellKind::Bash), Some("fc -s"));
        assert_eq!(state.command_to_run_again(ShellKind::Fish), None);
        state.apply(ShellEvent::CommandText { block: 1, text: "rm -rf build".into() });
        state.apply(ShellEvent::CommandStarted { block: 1 });
        state.apply(ShellEvent::CommandFinished { block: 1, status: 0, seconds: None });
        assert_eq!(state.command_to_run_again(ShellKind::Bash), Some("rm -rf build"));
        state.apply(ShellEvent::CommandStarted { block: 2 });
        state.apply(ShellEvent::CommandFinished { block: 2, status: 0, seconds: None });
        assert_eq!(state.last_command(), None);
        assert_eq!(state.command_to_run_again(ShellKind::Zsh), Some("fc -e -"));
        assert_eq!(state.command_to_run_again(ShellKind::Bash), None);
        assert_eq!(state.command_to_run_again(ShellKind::Fish), None);
    }

    #[test]
    fn a_restored_command_without_text_is_not_replaced_by_the_shell_history() {
        let mut state = ShellState::default();
        state.blocks.insert(3, Block { command: Some("make".into()), status: Some(0) });
        assert_eq!(state.command_to_run_again(ShellKind::Zsh), Some("make"));
        state.blocks.insert(4, Block { command: None, status: Some(0) });
        assert_eq!(state.command_to_run_again(ShellKind::Zsh), None);
    }

    #[test]
    fn the_line_editor_is_announced_again_at_each_prompt() {
        let mut state = ShellState::default();
        state.apply(ShellEvent::Editor { editor: LineEditor::Bash, draw_suggestions: true, history_file: None });
        assert_eq!(state.editor, Some(LineEditor::Bash));
        state.apply(ShellEvent::CommandText { block: 1, text: "exec zsh".into() });
        state.apply(ShellEvent::CommandStarted { block: 1 });
        assert_eq!(state.editor, None);
        state.apply(ShellEvent::CommandText { block: 2, text: "make".into() });
        assert_eq!(state.commands().collect::<Vec<_>>(), ["make", "exec zsh"]);
    }
}
