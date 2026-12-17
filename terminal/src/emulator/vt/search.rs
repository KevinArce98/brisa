use std::error::Error;
use std::ops::RangeInclusive;

use regex_automata::hybrid::LazyStateID;
use regex_automata::hybrid::dfa::{Builder, Cache, Config, DFA};
use regex_automata::nfa::thompson::Config as ThompsonConfig;
use regex_automata::util::syntax::Config as SyntaxConfig;
use regex_automata::{Anchored, Input, MatchKind};

use super::Terminal;
use crate::emulator::{Point, Side};

pub type Match = RangeInclusive<Point>;

const LOOKAHEAD_AFTER_MATCH: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
}

pub struct RegexSearch {
    match_end: LazyDfa,
    match_start: LazyDfa,
}

impl RegexSearch {
    pub fn new(pattern: &str) -> Option<Self> {
        let has_uppercase = pattern.chars().any(char::is_uppercase);
        let syntax = SyntaxConfig::new().case_insensitive(!has_uppercase);
        let config = Config::new().minimum_cache_clear_count(Some(3)).minimum_bytes_per_state(Some(10));
        let thompson = ThompsonConfig::new().nfa_size_limit(Some(config.get_cache_capacity()));
        let match_start = LazyDfa::new(pattern, &config, syntax, &thompson, Pass::MatchStart, true)?;
        let has_empty = match_start.dfa.get_nfa().has_empty();
        let match_end = LazyDfa::new(pattern, &config, syntax, &thompson, Pass::MatchEnd, has_empty)?;
        Some(Self { match_end, match_start })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    MatchEnd,
    MatchStart,
}

struct LazyDfa {
    dfa: DFA,
    cache: Cache,
    pass: Pass,
    match_all: bool,
    looks_around: bool,
}

impl LazyDfa {
    fn new(pattern: &str, config: &Config, syntax: SyntaxConfig, thompson: &ThompsonConfig, pass: Pass, match_all: bool) -> Option<Self> {
        let thompson = thompson.clone().reverse(pass == Pass::MatchStart);
        let match_kind = if match_all { MatchKind::All } else { MatchKind::LeftmostFirst };
        let config = config.clone().match_kind(match_kind);
        let dfa = Builder::new().configure(config).syntax(syntax).thompson(thompson).build(pattern).ok()?;
        let cache = dfa.create_cache();
        let looks_around = !dfa.get_nfa().look_set_any().is_empty();
        Some(Self { dfa, cache, pass, match_all, looks_around })
    }
}

pub fn search_next(terminal: &Terminal, regex: &mut RegexSearch, origin: Point, direction: Direction, side: Side) -> Option<Match> {
    let origin = expand_wide(terminal, origin, direction);
    match direction {
        Direction::Right => next_match_right(terminal, regex, origin, side),
        Direction::Left => previous_match(terminal, regex, origin, side),
    }
}

pub fn next_point(terminal: &Terminal, point: Point) -> Point {
    let columns = terminal.columns();
    let line = point.line + ((point.column + 1) / columns) as i32;
    let column = ((point.column + 1) % columns).min(last_column(terminal));
    Point::new(wrapped_line(terminal, line), column)
}

pub fn previous_point(terminal: &Terminal, point: Point) -> Point {
    let (line, column) = step_back(terminal, point);
    Point::new(wrapped_line(terminal, line), column)
}

fn previous_point_in_grid(terminal: &Terminal, point: Point) -> Point {
    let (line, column) = step_back(terminal, point);
    if line < terminal.topmost_line() {
        Point::new(terminal.topmost_line(), 0)
    } else if line > terminal.bottommost_line() {
        Point::new(terminal.bottommost_line(), last_column(terminal))
    } else {
        Point::new(line, column)
    }
}

fn step_back(terminal: &Terminal, point: Point) -> (i32, usize) {
    let columns = terminal.columns();
    let line_changes = columns.saturating_sub(point.column) / columns;
    let column = ((columns + point.column - 1) % columns).min(last_column(terminal));
    (point.line - line_changes as i32, column)
}

fn wrapped_line(terminal: &Terminal, line: i32) -> i32 {
    let screen_lines = terminal.screen_lines() as i32;
    let total_lines = total_lines(terminal) as i32;
    if line >= screen_lines {
        terminal.topmost_line() + (line - screen_lines) % total_lines
    } else {
        terminal.bottommost_line() + (line - screen_lines + 1) % total_lines
    }
}

fn total_lines(terminal: &Terminal) -> usize {
    (terminal.screen_lines() as i32 - terminal.topmost_line()) as usize
}

fn row_above(terminal: &Terminal, line: i32) -> i32 {
    if line == terminal.topmost_line() { terminal.bottommost_line() } else { line - 1 }
}

fn last_column(terminal: &Terminal) -> usize {
    terminal.columns() - 1
}

fn is_leading_spacer(terminal: &Terminal, point: Point) -> bool {
    point.column == last_column(terminal) && terminal.cell(point).is_leading_spacer()
}

fn expand_wide(terminal: &Terminal, mut point: Point, direction: Direction) -> Point {
    let cell = terminal.cell(point);
    match direction {
        Direction::Right if is_leading_spacer(terminal, point) && point.line < terminal.bottommost_line() => {
            point.column = 1;
            point.line += 1;
        }
        Direction::Right if cell.is_wide() => {
            point.column = (point.column + 1).min(last_column(terminal));
        }
        Direction::Left if cell.is_wide() || (cell.is_trailing_spacer() && point.column > 0) => {
            if cell.is_trailing_spacer() {
                point.column -= 1;
            }
            let previous = previous_point_in_grid(terminal, point);
            if is_leading_spacer(terminal, previous) {
                point = previous;
            }
        }
        _ => {}
    }
    point
}

fn line_start(terminal: &Terminal, mut point: Point) -> Point {
    while point.line > terminal.topmost_line() && terminal.wraps(point.line - 1) {
        point.line -= 1;
    }
    point.column = 0;
    point
}

fn line_end(terminal: &Terminal, mut point: Point) -> Point {
    while point.line + 1 < terminal.screen_lines() as i32 && terminal.wraps(point.line) {
        point.line += 1;
    }
    point.column = last_column(terminal);
    point
}

fn match_side(found: &Match, side: Side) -> Point {
    match side {
        Side::Right => *found.end(),
        Side::Left => *found.start(),
    }
}

fn next_match_right(terminal: &Terminal, regex: &mut RegexSearch, origin: Point, side: Side) -> Option<Match> {
    let start = line_start(terminal, origin);
    let end = previous_point(terminal, start);
    let beyond_origin = |found: &Match| {
        let point = match_side(found, side);
        point.line < start.line || point.line > origin.line || (point.line == origin.line && point.column >= origin.column)
    };
    first_match_beyond_origin(Matches::new(terminal, regex, start, end), beyond_origin)
}

fn previous_match(terminal: &Terminal, regex: &mut RegexSearch, origin: Point, side: Side) -> Option<Match> {
    let origin_line = line_start(terminal, origin);
    let before_origin = |found: &Match| match_side(found, side) <= origin;
    if let Some(found) = last_match_in_line(terminal, regex, origin_line, before_origin) {
        return Some(found);
    }
    let mut start = line_start(terminal, previous_point(terminal, origin_line));
    while start != origin_line {
        if let Some(found) = last_match_in_line(terminal, regex, start, |_| true) {
            return Some(found);
        }
        start = line_start(terminal, previous_point(terminal, start));
    }
    last_match_in_line(terminal, regex, origin_line, |_| true)
}

fn last_match_in_line(terminal: &Terminal, regex: &mut RegexSearch, start: Point, accept: impl Fn(&Match) -> bool) -> Option<Match> {
    let end = line_end(terminal, start);
    let mut last: Option<Match> = None;
    for found in Matches::new(terminal, regex, start, end) {
        let after_last = last.as_ref().map_or(*found.start() >= start, |last| found.start() > last.end());
        if !after_last || *found.end() > end || !accept(&found) {
            break;
        }
        last = Some(found);
    }
    last
}

fn first_match_beyond_origin(mut matches: Matches, beyond_origin: impl Fn(&Match) -> bool) -> Option<Match> {
    let first = matches.next()?;
    if beyond_origin(&first) {
        return Some(first);
    }
    let mut checkpoint = matches.point;
    let mut steps_since_checkpoint = 0;
    let mut steps_until_next_checkpoint = 1;
    while let Some(found) = matches.next() {
        if beyond_origin(&found) {
            return Some(found);
        }
        if matches.point == checkpoint {
            break;
        }
        steps_since_checkpoint += 1;
        if steps_since_checkpoint == steps_until_next_checkpoint {
            checkpoint = matches.point;
            steps_since_checkpoint = 0;
            steps_until_next_checkpoint *= 2;
        }
    }
    Some(first)
}

fn search_right(terminal: &Terminal, regex: &mut RegexSearch, start: Point, end: Point) -> Option<Match> {
    let match_end = find_far_side(terminal, start, end, &mut regex.match_end)?;
    let match_start = find_far_side(terminal, match_end, start, &mut regex.match_start)?;
    Some(match_start..=match_end)
}

fn find_far_side(terminal: &Terminal, start: Point, end: Point, automaton: &mut LazyDfa) -> Option<Point> {
    let walked = match automaton.looks_around {
        true => walk::<true>(terminal, start, end, automaton),
        false => walk::<false>(terminal, start, end, automaton),
    };
    walked.ok().flatten()
}

fn step(terminal: &Terminal, point: &mut Point, direction: Direction) -> bool {
    let last_column = last_column(terminal);
    match direction {
        Direction::Right => {
            if *point >= Point::new(terminal.bottommost_line(), last_column) {
                return false;
            }
            if point.column >= last_column {
                *point = Point::new(point.line + 1, 0);
            } else {
                point.column += 1;
            }
        }
        Direction::Left => {
            if *point <= Point::new(terminal.topmost_line(), 0) {
                return false;
            }
            if point.column == 0 {
                *point = Point::new(point.line - 1, last_column);
            } else {
                point.column -= 1;
            }
        }
    }
    true
}

fn skip_wide(terminal: &Terminal, position: &mut Point, character_point: &mut Point, direction: Direction) {
    let cell = terminal.cell(*character_point);
    match direction {
        Direction::Right if cell.is_wide() && position.column < last_column(terminal) => {
            step(terminal, position, direction);
        }
        Direction::Right if is_leading_spacer(terminal, *character_point) => {
            if step(terminal, position, direction) {
                *character_point = *position;
            }
            step(terminal, position, direction);
        }
        Direction::Left if cell.is_trailing_spacer() && character_point.column > 0 => {
            if step(terminal, position, direction) {
                *character_point = *position;
            }
            let previous = previous_point_in_grid(terminal, *position);
            if is_leading_spacer(terminal, previous) {
                step(terminal, position, direction);
            }
        }
        _ => {}
    }
}

fn adjacent_character(terminal: &Terminal, point: Point, toward: Direction) -> Option<char> {
    let mut neighbor = point;
    loop {
        let line = neighbor.line;
        if !step(terminal, &mut neighbor, toward) {
            return None;
        }
        let same_logical_line = match toward {
            Direction::Right => neighbor.line == line || terminal.wraps(line),
            Direction::Left => neighbor.line == line || terminal.wraps(neighbor.line),
        };
        if !same_logical_line {
            return None;
        }
        let cell = terminal.cell(neighbor);
        if !cell.is_spacer() {
            return Some(cell.character());
        }
    }
}

#[inline]
fn walked_bytes(character: char, direction: Direction, buffer: &mut [u8; 4]) -> &[u8] {
    let length = character.encode_utf8(buffer).len();
    let bytes = &mut buffer[..length];
    if direction == Direction::Left {
        bytes.reverse();
    }
    bytes
}

fn byte_before(terminal: &Terminal, character_point: Point, direction: Direction) -> Option<u8> {
    let toward = if direction == Direction::Right { Direction::Left } else { Direction::Right };
    let character = adjacent_character(terminal, character_point, toward)?;
    walked_bytes(character, direction, &mut [0; 4]).last().copied()
}

fn byte_after(terminal: &Terminal, character_point: Point, direction: Direction) -> Option<u8> {
    let character = adjacent_character(terminal, character_point, direction)?;
    walked_bytes(character, direction, &mut [0; 4]).first().copied()
}

#[inline]
fn start_state(dfa: &DFA, cache: &mut Cache, anchored: Anchored, context: Option<u8>) -> Result<LazyStateID, Box<dyn Error>> {
    let state = match context {
        Some(byte) => dfa.start_state_forward(cache, &Input::new(&[byte]).range(1..).anchored(anchored)),
        None => dfa.start_state_forward(cache, &Input::new(&[]).anchored(anchored)),
    };
    Ok(state?)
}

fn walk<const LOOKS_AROUND: bool>(
    terminal: &Terminal,
    start: Point,
    end: Point,
    automaton: &mut LazyDfa,
) -> Result<Option<Point>, Box<dyn Error>> {
    let topmost_line = terminal.topmost_line();
    let screen_lines = terminal.screen_lines() as i32;
    let last_column = last_column(terminal);
    let searching = automaton.pass == Pass::MatchEnd;
    let direction = if searching { Direction::Right } else { Direction::Left };
    let lookahead_after_match = if searching { LOOKAHEAD_AFTER_MATCH } else { usize::MAX };
    let anchored = if automaton.match_all { Anchored::Yes } else { Anchored::No };
    let context_before = |point: Point| if LOOKS_AROUND { byte_before(terminal, point, direction) } else { None };
    let context_after = |point: Point| if LOOKS_AROUND { byte_after(terminal, point, direction) } else { None };
    let LazyDfa { dfa, cache, .. } = automaton;

    let mut position = start;
    let mut character_point = start;
    skip_wide(terminal, &mut position, &mut character_point, direction);
    let mut state = start_state(dfa, cache, anchored, context_before(character_point))?;
    let mut character = terminal.cell(character_point).character();
    let mut point = position;
    let mut last_point = point;
    let mut consumed_bytes = 0;
    let mut regex_match = None;
    let mut done = start == end;
    let mut remaining_cells = total_lines(terminal) * terminal.columns();
    let mut cells_since_match = 0;
    let mut retry_at_next_character = false;

    'outer: loop {
        if std::mem::take(&mut retry_at_next_character) {
            state = start_state(dfa, cache, anchored, context_before(character_point))?;
            consumed_bytes = 0;
        }
        let mut buffer = [0; 4];
        let bytes = walked_bytes(character, direction, &mut buffer);
        for (index, &byte) in bytes.iter().enumerate() {
            state = dfa.next_state(cache, state, byte)?;
            consumed_bytes += 1;
            if index == 0 && state.is_match() {
                regex_match = Some(last_point);
                cells_since_match = 0;
            } else if state.is_dead() {
                if searching && regex_match.is_none() && consumed_bytes != 2 {
                    retry_at_next_character = true;
                    break;
                }
                if consumed_bytes != 2 {
                    break 'outer;
                }
                state = start_state(dfa, cache, anchored, context_before(character_point))?;
                consumed_bytes = 0;
                regex_match = None;
                if index == 0 {
                    continue 'outer;
                }
            }
        }

        if point == end || done || remaining_cells == 0 {
            state = match context_after(character_point) {
                Some(byte) => dfa.next_state(cache, state, byte)?,
                None => dfa.next_eoi_state(cache, state)?,
            };
            if state.is_match() {
                regex_match = Some(point);
            } else if consumed_bytes == 1 {
                regex_match = None;
            }
            break;
        }
        if regex_match.is_some() {
            cells_since_match += 1;
            if cells_since_match > lookahead_after_match {
                break;
            }
        }

        remaining_cells -= 1;
        if !step(terminal, &mut position, direction) {
            position = Point::new(topmost_line - point.line + screen_lines - 1, last_column - point.column);
        }
        done = position == end;
        character_point = position;
        skip_wide(terminal, &mut position, &mut character_point, direction);
        character = terminal.cell(character_point).character();
        last_point = std::mem::replace(&mut point, position);

        let same_row = point.line == last_point.line
            && match direction {
                Direction::Right => point.column > last_point.column,
                Direction::Left => point.column < last_point.column,
            };
        let line_breaks = || match direction {
            Direction::Right => !terminal.wraps(last_point.line),
            Direction::Left => !terminal.wraps(row_above(terminal, last_point.line)),
        };
        if !same_row && line_breaks() {
            state = dfa.next_eoi_state(cache, state)?;
            if state.is_match() {
                regex_match = Some(last_point);
            }
            match regex_match {
                Some(_) if (!state.is_dead() || consumed_bytes > 1) && consumed_bytes != 0 => break,
                _ => {
                    state = start_state(dfa, cache, anchored, None)?;
                    consumed_bytes = 0;
                    regex_match = None;
                }
            }
        }
    }

    Ok(regex_match)
}

pub struct Matches<'a> {
    terminal: &'a Terminal,
    regex: &'a mut RegexSearch,
    point: Point,
    end: Point,
    done: bool,
}

impl<'a> Matches<'a> {
    pub fn new(terminal: &'a Terminal, regex: &'a mut RegexSearch, start: Point, end: Point) -> Self {
        Self { terminal, regex, point: start, end, done: false }
    }
}

impl Iterator for Matches<'_> {
    type Item = Match;

    fn next(&mut self) -> Option<Match> {
        if self.done {
            return None;
        }
        if self.point == self.end {
            self.done = true;
        }
        let found = search_right(self.terminal, self.regex, self.point, self.end)?;
        self.point = *found.end();
        if found.contains(&self.end) {
            self.done = true;
        } else {
            self.point = next_point(self.terminal, expand_wide(self.terminal, self.point, Direction::Right));
        }
        Some(found)
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Debug;
    use std::time::{Duration, Instant};

    use alacritty_terminal::index::Direction as AlacrittyDirection;
    use alacritty_terminal::term::search::RegexSearch as AlacrittyRegexSearch;
    use regex_automata::hybrid::regex::{Cache as HybridCache, Regex as HybridRegex};

    use super::*;
    use crate::emulator::{Emulator, GridSize, Regex, Screen, Settings};
    use crate::search::escape;

    const MATCH_LIMIT: usize = 300;
    const WORDS: [&str; 30] = [
        "foo",
        "Foo",
        "FOO",
        "bar",
        "Bar",
        "hello",
        "World",
        "a",
        "ab",
        "abc",
        "x1",
        "test_42",
        "über",
        "Straße",
        "naïve",
        "日本語",
        "界",
        "漢字テスト",
        "👍",
        "🎉",
        "👍🏽",
        "ｆｕｌｌ",
        "e\u{301}",
        "a\u{308}b",
        "a\u{200d}b",
        "foo.bar",
        "(x)",
        "[y]",
        "a+b",
        "$HOME",
    ];
    const PUNCTUATION: [&str; 14] = [".", ",", "-", "(", ")", "!", "?", "/", ":", "_", "$", "^", "*", "|"];
    const EDITS: [&str; 8] = ["\x1b[3D", "\x1b[2C", "\x1b[A", "\x1b[K", "\x1b[1K", "\x1b[31m", "\x1b[0m", "\x1b[1;4m"];
    const FIXED_PATTERNS: [&str; 104] = [
        "foo",
        "Foo",
        "FOO",
        "fOo",
        "bar",
        "o",
        "a",
        "ab",
        "hello",
        "HELLO",
        "world",
        "x1",
        "42",
        "über",
        "ÜBER",
        "straße",
        "日本",
        "語",
        "界",
        "👍",
        "🎉",
        "ｆ",
        "e\u{301}",
        "e",
        "\\w+",
        "\\W+",
        "\\d+",
        "[0-9]+",
        "[a-z]+",
        "[A-Z][a-z]+",
        "foo|bar",
        "bar|foo",
        "o+",
        "a.*b",
        "o.*o",
        "f.*o",
        ".",
        "..",
        ".+",
        "\\s+",
        " ",
        "  ",
        "\\t",
        "\t",
        "^foo",
        "foo$",
        "^",
        "$",
        "^\\w+",
        "\\w+$",
        "^.",
        ".$",
        "x*",
        "a?",
        "(foo)?bar",
        "[^ ]+",
        "\\p{Han}+",
        "\\x{1F44D}",
        "foo\\s*bar",
        "(?-u:\\b)foo",
        "\\bfoo\\b",
        "[",
        "(",
        "a{2,}",
        "(?i)FOO",
        "(?-i)foo",
        ".{5,}",
        "foo\\.bar",
        "\\(x\\)",
        "\\$HOME",
        "a\\+b",
        "\\^",
        "--",
        "",
        "|",
        "a|",
        "(?m)^foo",
        "(?m)foo$",
        "(?s).+",
        "\\n",
        "[[:alpha:]]+",
        "[[:digit:]]{2}",
        "[[:punct:]]",
        "(?-u)\\w+",
        "(?-u:.)",
        "\\A\\w",
        "\\w\\z",
        "[^\\x00-\\x7F]+",
        "o\\s+\\w",
        "1\\d*",
        "ab|abc",
        "abc|ab",
        "(a|ab)(c|bcd)",
        "\\S+\\s\\S+",
        "日本語|界",
        "本.",
        ".日",
        "👍.",
        "[👍🎉]+",
        "ｆｕｌｌ",
        "e\\p{M}",
        "\\w+\\s+\\w+",
        "[\\t ]+",
        "x1|test_42",
    ];
    const FRAGMENTS: [&str; 20] = [
        "foo", "\\w", "\\w+", "[0-9]", "\\s", ".", "o", "a|b", "(ab)+", "x?", "^", "$", "日", "\\p{Han}", "[a-f]{2}", " ", "\\t", "[^a]",
        ".*", "\\d*",
    ];

    const LONG_LINE_PATTERNS: [&str; 14] =
        ["a", "[a-z]+", "界", "e\u{301}", "(ab|ba)*c?", "\\w+\\s", ".", "^$", "\\w+", ".+", "x*", "o+", "\\p{Han}+", "👍."];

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

        fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
            &items[self.below(items.len())]
        }

        fn one_in(&mut self, count: usize) -> bool {
            self.below(count) == 0
        }
    }

    struct Pattern {
        text: String,
        alacritty: Option<Regex>,
        direct_alacritty: Option<AlacrittyRegexSearch>,
        native: Option<RegexSearch>,
        lines: Option<LineRegex>,
    }

    impl Pattern {
        fn new(text: String) -> Self {
            let native = RegexSearch::new(&text);
            Self {
                alacritty: Regex::new(&text),
                direct_alacritty: AlacrittyRegexSearch::new(&text).ok(),
                lines: native.as_ref().filter(|native| !matches_empty_without_looking_around(native)).and_then(|_| LineRegex::new(&text)),
                native,
                text,
            }
        }
    }

    fn matches_empty_without_looking_around(native: &RegexSearch) -> bool {
        let nfa = native.match_start.dfa.get_nfa();
        nfa.has_empty() && nfa.look_set_any().is_empty()
    }

    fn alacritty_misses_line_breaks(terminal: &Terminal) -> bool {
        (terminal.topmost_line()..=terminal.bottommost_line()).any(|line| {
            let next = if line == terminal.bottommost_line() { terminal.topmost_line() } else { line + 1 };
            let ends_wide = terminal.cell(Point::new(line, last_column(terminal))).is_trailing_spacer();
            !terminal.wraps(line) && (ends_wide || terminal.cell(Point::new(next, 0)).is_wide())
        }) || terminal.columns() == 2
    }

    struct LineText {
        bytes: Vec<u8>,
        characters: Vec<(usize, Point)>,
    }

    impl LineText {
        fn new(terminal: &Terminal, start: Point, end: Point) -> Self {
            let mut text = Self { bytes: Vec::new(), characters: Vec::new() };
            for line in start.line..=end.line {
                for column in 0..terminal.columns() {
                    let point = Point::new(line, column);
                    let cell = terminal.cell(point);
                    if !cell.is_spacer() {
                        text.characters.push((text.bytes.len(), point));
                        text.bytes.extend(cell.character().to_string().bytes());
                    }
                }
            }
            text
        }

        fn byte_at_or_after(&self, point: Point) -> usize {
            self.characters.iter().find(|(_, cell)| *cell >= point).map_or(self.bytes.len(), |(byte, _)| *byte)
        }

        fn byte_after(&self, point: Point) -> usize {
            let next = self.characters.partition_point(|(_, cell)| *cell <= point);
            self.characters.get(next).map_or(self.bytes.len(), |(byte, _)| *byte)
        }

        fn cells(&self, terminal: &Terminal, start: usize, end: usize) -> Match {
            let first = self.characters.iter().find(|(byte, _)| *byte == start).map(|(_, cell)| *cell).unwrap();
            let last = self.characters.iter().rev().find(|(byte, _)| *byte < end).map(|(_, cell)| *cell).unwrap();
            let last = if terminal.cell(last).is_wide() { Point::new(last.line, last.column + 1) } else { last };
            let leading_spacer = Point::new(first.line - 1, last_column(terminal));
            let first = if first.column == 0 && first.line > terminal.topmost_line() && is_leading_spacer(terminal, leading_spacer) {
                leading_spacer
            } else {
                first
            };
            first..=last
        }
    }

    struct LineRegex {
        regex: HybridRegex,
        cache: HybridCache,
    }

    impl LineRegex {
        fn new(pattern: &str) -> Option<Self> {
            let syntax = SyntaxConfig::new().case_insensitive(!pattern.chars().any(char::is_uppercase));
            let regex = HybridRegex::builder().syntax(syntax).build(pattern).ok()?;
            let cache = regex.create_cache();
            Some(Self { regex, cache })
        }

        fn matches(&mut self, terminal: &Terminal, start: Point, end: Point) -> Vec<Match> {
            let mut found = Vec::new();
            let mut line = line_start(terminal, start);
            loop {
                let last = line_end(terminal, line);
                let text = LineText::new(terminal, line, last);
                let range = text.byte_at_or_after(start)..text.byte_after(end);
                if range.start < range.end {
                    for bytes in self.regex.find_iter(&mut self.cache, Input::new(&text.bytes).range(range)) {
                        if !bytes.is_empty() {
                            found.push(text.cells(terminal, bytes.start(), bytes.end()));
                        }
                    }
                }
                if last >= end || last.line >= terminal.bottommost_line() {
                    return found;
                }
                line = Point::new(last.line + 1, 0);
            }
        }
    }

    enum Reference<'a> {
        Alacritty(&'a mut Regex, Option<&'a mut AlacrittyRegexSearch>),
        Lines(&'a mut LineRegex),
    }

    struct Comparison<'a> {
        screen: &'a Screen<'a>,
        terminal: &'a Terminal,
        input: String,
        failures: Vec<String>,
    }

    impl Comparison<'_> {
        fn check<T: PartialEq + Debug>(&mut self, operation: impl FnOnce() -> String, expected: T, actual: T) -> bool {
            if expected == actual {
                return true;
            }
            self.failures.push(format!("{}\n    expected: {expected:?}\n    native:   {actual:?}\n    input: {}", operation(), self.input));
            false
        }
    }

    fn grid_size(columns: usize, lines: usize) -> GridSize {
        GridSize { columns, lines, cell_width: 10.0, cell_height: 20.0 }
    }

    fn native_terminal(columns: usize, lines: usize, bytes: &[u8]) -> Terminal {
        let mut terminal = Terminal::new(&Settings::default(), grid_size(columns, lines));
        terminal.advance(bytes);
        terminal
    }

    fn alacritty_emulator(columns: usize, lines: usize, bytes: &[u8]) -> Emulator {
        let emulator = Emulator::alacritty_headless(columns, lines);
        emulator.feed(bytes);
        emulator
    }

    fn native_search(terminal: &Terminal, regex: &mut RegexSearch, origin: Point, upward: bool) -> Option<Match> {
        let (direction, side) = if upward { (Direction::Left, Side::Right) } else { (Direction::Right, Side::Left) };
        search_next(terminal, regex, origin, direction, side)
    }

    fn matches_by_logical_line(comparison: &Comparison, reference: &mut Reference) -> Vec<Match> {
        let terminal = comparison.terminal;
        let (top, bottom) = (Point::new(terminal.topmost_line(), 0), Point::new(terminal.bottommost_line(), last_column(terminal)));
        if let Reference::Lines(lines) = reference {
            return lines.matches(terminal, top, bottom);
        }
        let mut found = Vec::new();
        let mut start = top;
        loop {
            let end = line_end(terminal, start);
            found.extend(expected_matches(comparison, reference, start, end).unwrap_or_default());
            if end.line >= terminal.bottommost_line() {
                return found;
            }
            start = Point::new(end.line + 1, 0);
        }
    }

    fn expected_matches(comparison: &Comparison, reference: &mut Reference, start: Point, end: Point) -> Option<Vec<Match>> {
        match reference {
            Reference::Alacritty(regex, _) => (start < end).then(|| {
                let mut expected = Vec::new();
                for found in comparison.screen.matches(regex, start, end).take(MATCH_LIMIT) {
                    let reaches_end = found.contains(&end);
                    expected.push(found);
                    if reaches_end {
                        break;
                    }
                }
                expected
            }),
            Reference::Lines(lines) => {
                let terminal = comparison.terminal;
                let ordinary = |point: Point| !terminal.cell(point).is_spacer();
                (start <= end && ordinary(start) && ordinary(end) && !has_broken_wide_cell(terminal))
                    .then(|| lines.matches(terminal, start, end).into_iter().take(MATCH_LIMIT).collect())
            }
        }
    }

    fn expected_previous_match(terminal: &Terminal, all: &[Match], origin: Point, side: Side) -> Option<Match> {
        let origin = expand_wide(terminal, origin, Direction::Left);
        all.iter().rev().find(|found| match_side(found, side) <= origin).or(all.last()).cloned()
    }

    fn expected_next_match(terminal: &Terminal, all: &[Match], origin: Point, side: Side) -> Option<Match> {
        let origin = expand_wide(terminal, origin, Direction::Right);
        all.iter().find(|found| match_side(found, side) >= origin).or(all.first()).cloned()
    }

    fn expected_search_next(
        comparison: &Comparison,
        reference: &mut Reference,
        all: &[Match],
        origin: Point,
        direction: Direction,
        side: Side,
    ) -> Option<Option<Match>> {
        match (direction, reference) {
            (Direction::Left, _) => Some(expected_previous_match(comparison.terminal, all, origin, side)),
            (Direction::Right, Reference::Lines(_)) => Some(expected_next_match(comparison.terminal, all, origin, side)),
            (Direction::Right, Reference::Alacritty(_, direct)) => direct.as_mut().map(|direct| {
                comparison
                    .screen
                    .alacritty()
                    .search_next(direct, origin.to_term(), AlacrittyDirection::Right, side.to_term(), None)
                    .map(|found| Point::from_term(*found.start())..=Point::from_term(*found.end()))
            }),
        }
    }

    fn expected_search(comparison: &Comparison, reference: &mut Reference, all: &[Match], origin: Point, upward: bool) -> Option<Match> {
        let (direction, side) = if upward { (Direction::Left, Side::Right) } else { (Direction::Right, Side::Left) };
        match (upward, reference) {
            (false, Reference::Alacritty(regex, _)) => comparison.screen.search(regex, origin, false),
            (_, reference) => expected_search_next(comparison, reference, all, origin, direction, side).flatten(),
        }
    }

    fn random_point(random: &mut Random, terminal: &Terminal) -> Point {
        let line = terminal.topmost_line() + random.below(total_lines(terminal)) as i32;
        Point::new(line, random.below(terminal.columns()))
    }

    fn follows_leading_spacer(terminal: &Terminal, point: Point) -> bool {
        point.column == 0
            && point.line > terminal.topmost_line()
            && terminal.cell(Point::new(point.line - 1, last_column(terminal))).is_leading_spacer()
    }

    fn is_broken_wide_cell(terminal: &Terminal, point: Point) -> bool {
        let last_column = last_column(terminal);
        let cell = terminal.cell(point);
        let previous = (point.column > 0).then(|| terminal.cell(Point::new(point.line, point.column - 1)));
        let next = (point.column < last_column).then(|| terminal.cell(Point::new(point.line, point.column + 1)));
        let next_line_starts_wide =
            point.line < terminal.bottommost_line() && terminal.wraps(point.line) && terminal.cell(Point::new(point.line + 1, 0)).is_wide();
        (cell.is_wide() && next.is_some_and(|next| !next.is_trailing_spacer()))
            || (cell.is_trailing_spacer() && !previous.is_some_and(|previous| previous.is_wide()))
            || (cell.is_leading_spacer() && (point.column != last_column || !next_line_starts_wide))
    }

    fn has_broken_wide_cell(terminal: &Terminal) -> bool {
        (terminal.topmost_line()..=terminal.bottommost_line())
            .any(|line| (0..terminal.columns()).any(|column| is_broken_wide_cell(terminal, Point::new(line, column))))
    }

    fn wraps_from_top_to_bottom(terminal: &Terminal) -> bool {
        (terminal.topmost_line()..terminal.bottommost_line()).all(|line| terminal.wraps(line))
    }

    fn generated_content(random: &mut Random) -> Vec<u8> {
        let mut output = String::new();
        for _ in 0..random.below(300) {
            match random.below(100) {
                0..=39 => output.push_str(random.pick::<&str>(&WORDS)),
                40..=51 => output.push_str(&random.below(100_000).to_string()),
                52..=61 => output.push_str(random.pick::<&str>(&PUNCTUATION)),
                62..=71 => output.push_str(&" ".repeat(1 + random.below(3))),
                72..=81 => output.push_str("\r\n"),
                82..=84 => output.push('\n'),
                85..=86 => output.push('\r'),
                87..=89 => output.push('\t'),
                90..=95 => {
                    let word = *random.pick(&WORDS);
                    output.push_str(&word.repeat(3 + random.below(8)));
                }
                _ => output.push_str(random.pick::<&str>(&EDITS)),
            }
        }
        output.into_bytes()
    }

    fn generated_pattern(random: &mut Random) -> String {
        let mut pattern = String::new();
        for _ in 0..1 + random.below(3) {
            pattern.push_str(random.pick::<&str>(&FRAGMENTS));
        }
        pattern
    }

    fn pattern_pool() -> Vec<Pattern> {
        let mut random = Random::new(u64::MAX);
        let fixed = FIXED_PATTERNS.iter().map(|pattern| pattern.to_string());
        let generated = (0..60).map(|_| generated_pattern(&mut random));
        fixed.chain(generated).map(Pattern::new).collect()
    }

    fn literal_from_grid(random: &mut Random, terminal: &Terminal) -> String {
        let mut point = random_point(random, terminal);
        let mut literal = String::new();
        for _ in 0..1 + random.below(10) {
            let cell = terminal.cell(point);
            if !cell.is_spacer() {
                let character = cell.character();
                match random.below(6) {
                    0 => literal.extend(character.to_uppercase()),
                    1 => literal.extend(character.to_lowercase()),
                    _ => literal.push(character),
                }
                if random.one_in(3) {
                    literal.extend(cell.zerowidth());
                }
            }
            point = next_point(terminal, point);
        }
        escape(&literal)
    }

    fn compare_points(comparison: &mut Comparison, random: &mut Random) {
        for _ in 0..8 {
            let point = random_point(random, comparison.terminal);
            let expected = comparison.screen.next_point(point);
            let actual = next_point(comparison.terminal, point);
            comparison.check(|| format!("next_point({point:?})"), expected, actual);
            let expected = comparison.screen.previous_point(point);
            let actual = previous_point(comparison.terminal, point);
            comparison.check(|| format!("previous_point({point:?})"), expected, actual);
        }
    }

    fn compare_stepping(comparison: &mut Comparison, random: &mut Random, text: &str, reference: &mut Reference, native: &mut RegexSearch) {
        let (screen, terminal) = (comparison.screen, comparison.terminal);
        let all = matches_by_logical_line(comparison, reference);
        let bottom = Point::new(terminal.screen_lines() as i32 - 1, last_column(terminal));
        let mut expected = expected_search(comparison, reference, &all, bottom, true);
        let mut actual = native_search(terminal, native, bottom, true);
        if !comparison.check(|| format!("pattern {text:?}: first search upward from {bottom:?}"), &expected, &actual) {
            return;
        }
        for _ in 0..6 {
            let Some(current) = actual.clone() else { return };
            let upward = random.one_in(2);
            let (expected_origin, actual_origin) = if upward {
                (screen.previous_point(*current.start()), previous_point(terminal, *current.start()))
            } else {
                (screen.next_point(*current.end()), next_point(terminal, *current.end()))
            };
            expected = expected_search(comparison, reference, &all, expected_origin, upward);
            actual = native_search(terminal, native, actual_origin, upward);
            let operation = || format!("pattern {text:?}: step upward={upward} from {current:?}");
            if !comparison.check(operation, &expected, &actual) {
                return;
            }
        }
    }

    fn compare_pattern(comparison: &mut Comparison, random: &mut Random, pattern: &mut Pattern) {
        let Pattern { text, alacritty, direct_alacritty, native, lines } = pattern;
        if !comparison.check(|| format!("pattern {text:?} builds"), alacritty.is_some(), native.is_some()) {
            return;
        }
        let (Some(alacritty), Some(native)) = (alacritty, native) else { return };
        let terminal = comparison.terminal;
        let mut reference = match lines {
            Some(lines) => Reference::Lines(lines),
            None if matches_empty_without_looking_around(native) && !alacritty_misses_line_breaks(terminal) => {
                Reference::Alacritty(alacritty, direct_alacritty.as_mut())
            }
            None => return,
        };
        let search_can_loop_forever = has_broken_wide_cell(terminal) || wraps_from_top_to_bottom(terminal);

        if !search_can_loop_forever {
            compare_stepping(comparison, random, text, &mut reference, native);
            let all = matches_by_logical_line(comparison, &mut reference);
            for _ in 0..6 {
                let origin = random_point(random, terminal);
                let upward = random.one_in(2);
                let expected = expected_search(comparison, &mut reference, &all, origin, upward);
                let actual = native_search(terminal, native, origin, upward);
                comparison.check(|| format!("pattern {text:?}: search upward={upward} from {origin:?}"), expected, actual);
            }
        }

        let top = Point::new(terminal.topmost_line(), 0);
        let bottom = Point::new(terminal.bottommost_line(), last_column(terminal));
        let mut ranges = vec![(top, bottom)];
        for _ in 0..3 {
            let (mut start, mut end) = (random_point(random, terminal), random_point(random, terminal));
            if start > end && !random.one_in(5) {
                std::mem::swap(&mut start, &mut end);
            }
            ranges.push((start, end));
        }
        ranges.retain(|&(start, end)| !follows_leading_spacer(terminal, start) && !follows_leading_spacer(terminal, end));
        for (start, end) in ranges {
            let Some(expected) = expected_matches(comparison, &mut reference, start, end) else { continue };
            let actual: Vec<Match> = Matches::new(terminal, native, start, end).take(MATCH_LIMIT).collect();
            comparison.check(|| format!("pattern {text:?}: matches from {start:?} to {end:?}"), expected, actual);
        }

        if search_can_loop_forever {
            return;
        }
        let all = matches_by_logical_line(comparison, &mut reference);
        for _ in 0..4 {
            let origin = random_point(random, terminal);
            let direction = *random.pick(&[Direction::Left, Direction::Right]);
            let side = *random.pick(&[Side::Left, Side::Right]);
            let Some(expected) = expected_search_next(comparison, &mut reference, &all, origin, direction, side) else { continue };
            let actual = search_next(terminal, native, origin, direction, side);
            let operation = || format!("pattern {text:?}: search_next from {origin:?} {direction:?} {side:?}");
            comparison.check(operation, expected, actual);
        }
    }

    fn compared_screens(seed: u64, columns: usize, lines: usize, bytes: &[u8], compare: impl FnOnce(&mut Comparison)) -> Vec<String> {
        let emulator = alacritty_emulator(columns, lines, bytes);
        let screen = emulator.lock();
        let terminal = native_terminal(columns, lines, bytes);
        let input = format!("seed {seed}, {columns}x{lines}, bytes \"{}\"", bytes.escape_ascii());
        let mut comparison = Comparison { screen: &screen, terminal: &terminal, input, failures: Vec::new() };
        if comparison.check(|| "topmost line".to_string(), screen.topmost_line(), terminal.topmost_line()) {
            compare(&mut comparison);
        }
        comparison.failures
    }

    fn compared_case(seed: u64, pool: &mut [Pattern]) -> Vec<String> {
        let mut random = Random::new(seed);
        let columns = 2 + random.below(29);
        let lines = 1 + random.below(8);
        let bytes = generated_content(&mut random);
        compared_screens(seed, columns, lines, &bytes, |comparison| {
            compare_points(comparison, &mut random);
            for _ in 0..2 {
                let index = random.below(pool.len());
                compare_pattern(comparison, &mut random, &mut pool[index]);
            }
            let mut literal = Pattern::new(literal_from_grid(&mut random, comparison.terminal));
            compare_pattern(comparison, &mut random, &mut literal);
        })
    }

    fn long_line_content(random: &mut Random) -> Vec<u8> {
        let mut output = String::from("top\r\n");
        for _ in 0..1 + random.below(3) {
            output.push_str(&random.pick::<&str>(&WORDS).repeat(40 + random.below(120)));
            if random.one_in(2) {
                output.push_str(random.pick::<&str>(&PUNCTUATION));
            }
            if random.one_in(3) {
                output.push(' ');
            }
        }
        output.push_str("\r\nend");
        output.into_bytes()
    }

    fn compared_long_line_case(seed: u64, pool: &mut [Pattern]) -> Vec<String> {
        let mut random = Random::new(seed);
        let columns = 4 + random.below(20);
        let lines = 2 + random.below(5);
        let bytes = long_line_content(&mut random);
        compared_screens(seed, columns, lines, &bytes, |comparison| {
            for pattern in pool {
                compare_pattern(comparison, &mut random, pattern);
            }
        })
    }

    #[test]
    fn native_search_matches_references_on_generated_screens() {
        let cases: u64 = std::env::var("BRISA_SEARCH_CASES").ok().and_then(|value| value.parse().ok()).unwrap_or(2000);
        let mut pool = pattern_pool();
        let mut failures = Vec::new();
        for seed in 0..cases {
            failures.extend(compared_case(seed, &mut pool));
        }
        assert!(
            failures.is_empty(),
            "{} search difference(s):\n{}",
            failures.len(),
            failures.iter().take(5).cloned().collect::<Vec<_>>().join("\n")
        );
    }

    #[test]
    fn upward_search_terminates_where_alacritty_cycles_on_a_one_line_buffer() {
        let terminal = native_terminal(4, 1, "日本".as_bytes());
        let mut regex = RegexSearch::new("日|本").unwrap();
        let found = native_search(&terminal, &mut regex, Point::new(0, 1), true);
        assert_eq!(found, Some(Point::new(0, 2)..=Point::new(0, 3)));
    }

    #[test]
    fn upward_search_terminates_where_alacritty_cycles_on_a_dangling_leading_spacer() {
        let terminal = native_terminal(4, 3, "abc👍\r\x1b[Kxy".as_bytes());
        let mut regex = RegexSearch::new("..").unwrap();
        let found = native_search(&terminal, &mut regex, Point::new(0, 1), true);
        assert_eq!(found, Some(Point::new(0, 0)..=Point::new(0, 1)));
    }

    fn found(terminal: &Terminal, pattern: &str, start: Point, end: Point) -> Vec<Match> {
        Matches::new(terminal, &mut RegexSearch::new(pattern).unwrap(), start, end).collect()
    }

    fn cell(line: i32, column: usize) -> Match {
        Point::new(line, column)..=Point::new(line, column)
    }

    #[test]
    fn anchors_hold_only_at_logical_line_boundaries() {
        let terminal = native_terminal(10, 3, b"aaa\r\nab cd\r\nfoo");
        let (top, bottom) = (Point::new(0, 0), Point::new(2, 9));
        assert_eq!(found(&terminal, "^a", top, bottom), [cell(0, 0), cell(1, 0)]);
        assert_eq!(found(&terminal, "^.", top, bottom), [cell(0, 0), cell(1, 0), cell(2, 0)]);
        assert_eq!(found(&terminal, "(?-u:\\b)\\w", top, bottom), [cell(0, 0), cell(1, 0), cell(1, 3), cell(2, 0)]);
        assert_eq!(found(&terminal, "a$", Point::new(1, 0), Point::new(1, 0)), []);
        assert_eq!(found(&terminal, "a$", Point::new(0, 0), Point::new(0, 2)), []);
    }

    #[test]
    fn line_breaks_stop_matches_next_to_wide_characters_and_in_two_columns() {
        let terminal = native_terminal(4, 3, "fo\r\n日".as_bytes());
        assert_eq!(found(&terminal, "o\\s*日", Point::new(0, 0), Point::new(2, 3)), []);
        let terminal = native_terminal(2, 3, b"ab\r\ncd");
        let words = found(&terminal, "\\w+", Point::new(0, 0), Point::new(2, 1));
        assert_eq!(words, [Point::new(0, 0)..=Point::new(0, 1), Point::new(1, 0)..=Point::new(1, 1)]);
    }

    #[test]
    fn matches_stop_at_an_end_inside_a_wide_character() {
        let terminal = native_terminal(6, 2, "ab日本\r\ncd".as_bytes());
        assert_eq!(found(&terminal, "\\w+", Point::new(0, 0), Point::new(0, 2)), [Point::new(0, 0)..=Point::new(0, 3)]);
        assert_eq!(found(&terminal, "\\w+", Point::new(0, 2), Point::new(0, 2)), [Point::new(0, 2)..=Point::new(0, 3)]);
    }

    #[test]
    fn upward_search_finds_whole_matches_like_the_highlights() {
        let terminal = native_terminal(20, 3, b"foo bar baz");
        let mut regex = RegexSearch::new("[a-z]+").unwrap();
        let from_inside_bar = native_search(&terminal, &mut regex, Point::new(0, 5), true);
        assert_eq!(from_inside_bar, Some(Point::new(0, 0)..=Point::new(0, 2)));
        let from_the_end = native_search(&terminal, &mut regex, Point::new(2, 19), true);
        assert_eq!(from_the_end, Some(Point::new(0, 8)..=Point::new(0, 10)));
        let wrapped_around = native_search(&terminal, &mut regex, Point::new(0, 1), true);
        assert_eq!(wrapped_around, Some(Point::new(0, 8)..=Point::new(0, 10)));
    }

    #[test]
    fn search_ends_on_leading_spacers_away_from_the_last_column() {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut terminal = native_terminal(4, 3, "abc🙂d\x1b[1;1H\x1b[P".as_bytes());
            terminal.state.grid.cell_mut(0, 2).insert(super::super::grid::Cell::LEADING_SPACER);
            let mut results = Vec::new();
            for pattern in ["d", "zz", ".", "c.", "b", "🙂", "\\w+"] {
                let mut regex = RegexSearch::new(pattern).unwrap();
                for line in 0..3 {
                    for column in 0..4 {
                        for upward in [false, true] {
                            results.push(native_search(&terminal, &mut regex, Point::new(line, column), upward));
                        }
                    }
                }
            }
            let _ = sender.send(results.len());
        });
        assert_eq!(receiver.recv_timeout(Duration::from_secs(20)), Ok(7 * 3 * 4 * 2));
    }

    #[test]
    fn pattern_validity_and_size_limits_match_alacritty() {
        let patterns = [
            "[0-9A-Za-z]{9999999}",
            "\\w{1000}",
            "[0-9A-Za-z]{9999}",
            "(?i)\\w+",
            "\\bfoo\\b",
            "(?-u:\\b)foo",
            "[z-a]",
            "a**",
            "(?P<name>a)",
            "\\p{Greek}+",
            "\\p{Unknown}",
            "x{2,1}",
        ];
        for pattern in patterns {
            assert_eq!(RegexSearch::new(pattern).is_some(), AlacrittyRegexSearch::new(pattern).is_ok(), "pattern {pattern:?}");
        }
    }

    #[test]
    fn exhausted_cache_gives_up_like_alacritty() {
        let bytes = "i".repeat(9000).into_bytes();
        let emulator = alacritty_emulator(300, 30, &bytes);
        let screen = emulator.lock();
        let terminal = native_terminal(300, 30, &bytes);
        let mut alacritty = Regex::new("[0-9A-Za-z]{9999}").unwrap();
        let mut native = RegexSearch::new("[0-9A-Za-z]{9999}").unwrap();
        let start = Point::new(0, 0);
        let end = Point::new(29, 299);
        let expected: Vec<Match> = screen.matches(&mut alacritty, start, end).collect();
        let actual: Vec<Match> = Matches::new(&terminal, &mut native, start, end).collect();
        assert_eq!(expected, actual);
    }

    #[test]
    fn matches_continue_across_wrapped_lines_and_stop_at_line_breaks() {
        let terminal = native_terminal(5, 4, b"hello world\r\nfoo");
        let mut regex = RegexSearch::new("lo w").unwrap();
        let found = search_next(&terminal, &mut regex, Point::new(0, 0), Direction::Right, Side::Left);
        assert_eq!(found, Some(Point::new(0, 3)..=Point::new(1, 1)));
        let mut regex = RegexSearch::new("d.*foo").unwrap();
        assert_eq!(search_next(&terminal, &mut regex, Point::new(0, 0), Direction::Right, Side::Left), None);
    }

    #[test]
    fn wide_characters_cover_both_cells_of_a_match() {
        let terminal = native_terminal(6, 2, "a日本b".as_bytes());
        let mut regex = RegexSearch::new("日本").unwrap();
        let found: Vec<Match> = Matches::new(&terminal, &mut regex, Point::new(0, 0), Point::new(1, 5)).collect();
        assert_eq!(found, vec![Point::new(0, 1)..=Point::new(0, 4)]);
    }

    #[test]
    fn uppercase_patterns_are_case_sensitive() {
        let terminal = native_terminal(20, 2, b"Foo foo FOO");
        let count = |pattern: &str| {
            let mut regex = RegexSearch::new(pattern).unwrap();
            Matches::new(&terminal, &mut regex, Point::new(0, 0), Point::new(1, 19)).count()
        };
        assert_eq!(count("foo"), 3);
        assert_eq!(count("Foo"), 1);
    }

    fn one_long_wrapped_line(columns: usize, lines: usize, scrollback: usize, bytes: &[u8]) -> Terminal {
        let mut terminal = Terminal::new(&Settings { scrollback, ..Settings::default() }, grid_size(columns, lines));
        terminal.advance(bytes);
        terminal
    }

    #[test]
    fn search_through_one_very_long_wrapped_line_stays_fast() {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let terminal = one_long_wrapped_line(34, 25, 1000, b"d\x1b[65535b");
            let origin = Point::new(-200, 10);
            let mut found = Vec::new();
            for pattern in ["[a-z]+", "d", "d+e|d", "(ab|ba)*c?", "\\w+\\s", "^$"] {
                let mut regex = RegexSearch::new(pattern).unwrap();
                for upward in [true, false] {
                    found.push(native_search(&terminal, &mut regex, origin, upward));
                }
            }
            let _ = sender.send((terminal.topmost_line(), found));
        });
        let (topmost_line, found) = receiver.recv_timeout(Duration::from_secs(20)).expect("search through the long line took too long");
        let whole_line = Some(Point::new(topmost_line, 0)..=Point::new(24, 17));
        let origin_cell = Some(Point::new(-200, 10)..=Point::new(-200, 10));
        assert_eq!(
            found[..6],
            [whole_line.clone(), whole_line, origin_cell.clone(), origin_cell.clone(), origin_cell.clone(), origin_cell]
        );
    }

    #[test]
    fn native_search_matches_references_on_long_wrapped_lines() {
        let cases: u64 = std::env::var("BRISA_LONG_LINE_CASES").ok().and_then(|value| value.parse().ok()).unwrap_or(12);
        let mut pool: Vec<Pattern> = LONG_LINE_PATTERNS.iter().map(|pattern| Pattern::new(pattern.to_string())).collect();
        let mut failures = Vec::new();
        for seed in 0..cases {
            failures.extend(compared_long_line_case(seed, &mut pool));
        }
        assert!(
            failures.is_empty(),
            "{} search difference(s):\n{}",
            failures.len(),
            failures.iter().take(5).cloned().collect::<Vec<_>>().join("\n")
        );
    }

    fn timed<T>(work: impl FnOnce() -> T) -> (T, Duration) {
        let started = Instant::now();
        let result = work();
        (result, started.elapsed())
    }

    #[test]
    #[ignore]
    fn search_throughput_against_alacritty() {
        let mut random = Random::new(7);
        let mut text = String::new();
        for _ in 0..12_000 {
            for _ in 0..1 + random.below(12) {
                text.push_str(random.pick::<&str>(&WORDS));
                text.push(' ');
            }
            text.push_str("\r\n");
        }
        let emulator = alacritty_emulator(120, 40, text.as_bytes());
        let screen = emulator.lock();
        let terminal = native_terminal(120, 40, text.as_bytes());
        let start = Point::new(terminal.topmost_line(), 0);
        let end = Point::new(terminal.bottommost_line(), last_column(&terminal));
        for pattern in ["foo", "\\w+", "日本語|👍", "nothing at all"] {
            let mut alacritty = Regex::new(pattern).unwrap();
            let mut native = RegexSearch::new(pattern).unwrap();
            let (expected, alacritty_time) = timed(|| screen.matches(&mut alacritty, start, end).count());
            let (actual, native_time) = timed(|| Matches::new(&terminal, &mut native, start, end).count());
            assert_eq!(expected, actual, "pattern {pattern:?}");
            println!("{pattern:>16}: {actual:>7} matches, alacritty {alacritty_time:>10.2?}, native {native_time:>10.2?}");
        }
    }
}
