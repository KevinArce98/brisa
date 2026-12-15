use std::error::Error;
use std::ops::RangeInclusive;

use regex_automata::hybrid::dfa::{Builder, Cache, Config, DFA};
use regex_automata::nfa::thompson::Config as ThompsonConfig;
use regex_automata::util::syntax::Config as SyntaxConfig;
use regex_automata::{Anchored, Input, MatchKind};

use super::Terminal;
use crate::emulator::{Point, Side};

pub type Match = RangeInclusive<Point>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
}

pub struct RegexSearch {
    left_search_start: LazyDfa,
    left_search_end: LazyDfa,
    right_search_end: LazyDfa,
    right_search_start: LazyDfa,
}

impl RegexSearch {
    pub fn new(pattern: &str) -> Option<Self> {
        let has_uppercase = pattern.chars().any(char::is_uppercase);
        let syntax = SyntaxConfig::new().case_insensitive(!has_uppercase);
        let config = Config::new().minimum_cache_clear_count(Some(3)).minimum_bytes_per_state(Some(10));
        let thompson = ThompsonConfig::new().nfa_size_limit(Some(config.get_cache_capacity()));
        let left_search_end = LazyDfa::new(pattern, &config, syntax, &thompson, Direction::Right, true)?;
        let has_empty = left_search_end.dfa.get_nfa().has_empty();
        let left_search_start = LazyDfa::new(pattern, &config, syntax, &thompson, Direction::Left, has_empty)?;
        let right_search_end = LazyDfa::new(pattern, &config, syntax, &thompson, Direction::Right, has_empty)?;
        let right_search_start = LazyDfa::new(pattern, &config, syntax, &thompson, Direction::Left, true)?;
        Some(Self { left_search_start, left_search_end, right_search_end, right_search_start })
    }
}

struct LazyDfa {
    dfa: DFA,
    cache: Cache,
    direction: Direction,
    match_all: bool,
}

impl LazyDfa {
    fn new(
        pattern: &str,
        config: &Config,
        syntax: SyntaxConfig,
        thompson: &ThompsonConfig,
        direction: Direction,
        match_all: bool,
    ) -> Option<Self> {
        let thompson = thompson.clone().reverse(direction == Direction::Left);
        let match_kind = if match_all { MatchKind::All } else { MatchKind::LeftmostFirst };
        let config = config.clone().match_kind(match_kind);
        let dfa = Builder::new().configure(config).syntax(syntax).thompson(thompson).build(pattern).ok()?;
        let cache = dfa.create_cache();
        Some(Self { dfa, cache, direction, match_all })
    }
}

pub fn search_next(
    terminal: &Terminal,
    regex: &mut RegexSearch,
    origin: Point,
    direction: Direction,
    side: Side,
    max_lines: Option<usize>,
) -> Option<Match> {
    let origin = expand_wide(terminal, origin, direction);
    let max_lines = max_lines.filter(|max_lines| max_lines + 1 < total_lines(terminal));
    match direction {
        Direction::Right => next_match_right(terminal, regex, origin, side, max_lines),
        Direction::Left => next_match_left(terminal, regex, origin, side, max_lines),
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

fn next_match_right(
    terminal: &Terminal,
    regex: &mut RegexSearch,
    origin: Point,
    side: Side,
    max_lines: Option<usize>,
) -> Option<Match> {
    let start = line_start(terminal, origin);
    let end = match max_lines {
        Some(max_lines) => Point::new(wrapped_line(terminal, start.line + max_lines as i32), last_column(terminal)),
        None => previous_point(terminal, start),
    };
    let beyond_origin = |found: &Match| {
        let point = match_side(found, side);
        point.line < start.line
            || point.line > origin.line
            || (point.line == origin.line && point.column >= origin.column)
    };
    first_match_beyond_origin(Matches::new(terminal, regex, start, end, Direction::Right), beyond_origin)
}

fn next_match_left(
    terminal: &Terminal,
    regex: &mut RegexSearch,
    origin: Point,
    side: Side,
    max_lines: Option<usize>,
) -> Option<Match> {
    let start = line_end(terminal, origin);
    let end = match max_lines {
        Some(max_lines) => Point::new(wrapped_line(terminal, start.line - max_lines as i32), 0),
        None => next_point(terminal, start),
    };
    let beyond_origin = |found: &Match| {
        let point = match_side(found, side);
        point.line > start.line
            || point.line < origin.line
            || (point.line == origin.line && point.column <= origin.column)
    };
    first_match_beyond_origin(Matches::new(terminal, regex, start, end, Direction::Left), beyond_origin)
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

fn search_left(terminal: &Terminal, regex: &mut RegexSearch, start: Point, end: Point) -> Option<Match> {
    let match_start = find_far_side(terminal, start, end, &mut regex.left_search_start)?;
    let match_end = find_far_side(terminal, match_start, start, &mut regex.left_search_end)?;
    Some(match_start..=match_end)
}

fn search_right(terminal: &Terminal, regex: &mut RegexSearch, start: Point, end: Point) -> Option<Match> {
    let match_end = find_far_side(terminal, start, end, &mut regex.right_search_end)?;
    let match_start = find_far_side(terminal, match_end, start, &mut regex.right_search_start)?;
    Some(match_start..=match_end)
}

fn find_far_side(terminal: &Terminal, start: Point, end: Point, automaton: &mut LazyDfa) -> Option<Point> {
    walk(terminal, start, end, automaton).ok().flatten()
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

fn walk(
    terminal: &Terminal,
    start: Point,
    end: Point,
    automaton: &mut LazyDfa,
) -> Result<Option<Point>, Box<dyn Error>> {
    let topmost_line = terminal.topmost_line();
    let screen_lines = terminal.screen_lines() as i32;
    let last_column = last_column(terminal);
    let direction = automaton.direction;
    let anchored = if automaton.match_all { Anchored::Yes } else { Anchored::No };
    let input = Input::new(&[]).anchored(anchored);
    let LazyDfa { dfa, cache, .. } = automaton;
    let mut state = dfa.start_state_forward(cache, &input)?;

    let mut position = start;
    let mut character_point = start;
    skip_wide(terminal, &mut position, &mut character_point, direction);
    let mut character = terminal.cell(character_point).character();
    let mut last_wrapped = terminal.wraps(position.line);
    let mut point = position;
    let mut last_point = point;
    let mut consumed_bytes = 0;
    let mut regex_match = None;
    let mut done = false;
    let mut remaining_cells = total_lines(terminal) * terminal.columns();

    'outer: loop {
        let mut buffer = [0; 4];
        let length = character.encode_utf8(&mut buffer).len();
        let bytes = &mut buffer[..length];
        if direction == Direction::Left {
            bytes.reverse();
        }
        for (index, &byte) in bytes.iter().enumerate() {
            state = dfa.next_state(cache, state, byte)?;
            consumed_bytes += 1;
            if index == 0 && state.is_match() {
                regex_match = Some(last_point);
            } else if state.is_dead() {
                if consumed_bytes != 2 {
                    break 'outer;
                }
                state = dfa.start_state_forward(cache, &input)?;
                consumed_bytes = 0;
                regex_match = None;
                if index == 0 {
                    continue 'outer;
                }
            }
        }

        if point == end || done || remaining_cells == 0 {
            state = dfa.next_eoi_state(cache, state)?;
            if state.is_match() {
                regex_match = Some(point);
            } else if state.is_dead() && consumed_bytes == 1 {
                regex_match = None;
            }
            break;
        }

        remaining_cells -= 1;
        if !step(terminal, &mut position, direction) {
            position = Point::new(topmost_line - point.line + screen_lines - 1, last_column - point.column);
        }
        done = position == end;
        character_point = position;
        skip_wide(terminal, &mut position, &mut character_point, direction);
        character = terminal.cell(character_point).character();
        let wrapped = terminal.wraps(position.line);
        last_point = std::mem::replace(&mut point, position);

        let crossed_right = last_point.column == last_column && point.column == 0 && !last_wrapped;
        let crossed_left = last_point.column == 0 && point.column == last_column && !wrapped;
        if crossed_right || crossed_left {
            state = dfa.next_eoi_state(cache, state)?;
            if state.is_match() {
                regex_match = Some(last_point);
            }
            match regex_match {
                Some(_) if (!state.is_dead() || consumed_bytes > 1) && consumed_bytes != 0 => break,
                _ => {
                    state = dfa.start_state_forward(cache, &input)?;
                    consumed_bytes = 0;
                    regex_match = None;
                }
            }
        }

        last_wrapped = wrapped;
    }

    Ok(regex_match)
}

pub struct Matches<'a> {
    terminal: &'a Terminal,
    regex: &'a mut RegexSearch,
    point: Point,
    end: Point,
    direction: Direction,
    done: bool,
}

impl<'a> Matches<'a> {
    pub fn new(
        terminal: &'a Terminal,
        regex: &'a mut RegexSearch,
        start: Point,
        end: Point,
        direction: Direction,
    ) -> Self {
        Self { terminal, regex, point: start, end, direction, done: false }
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
        let found = match self.direction {
            Direction::Right => search_right(self.terminal, self.regex, self.point, self.end),
            Direction::Left => search_left(self.terminal, self.regex, self.point, self.end),
        }?;
        self.point = *found.end();
        if self.point == self.end {
            self.done = true;
        } else {
            let expanded = expand_wide(self.terminal, self.point, self.direction);
            self.point = match self.direction {
                Direction::Right => next_point(self.terminal, expanded),
                Direction::Left => previous_point(self.terminal, expanded),
            };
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
        "foo", "\\w", "\\w+", "[0-9]", "\\s", ".", "o", "a|b", "(ab)+", "x?", "^", "$", "日", "\\p{Han}", "[a-f]{2}",
        " ", "\\t", "[^a]", ".*", "\\d*",
    ];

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
    }

    impl Pattern {
        fn new(text: String) -> Self {
            Self {
                alacritty: Regex::new(&text),
                direct_alacritty: AlacrittyRegexSearch::new(&text).ok(),
                native: RegexSearch::new(&text),
                text,
            }
        }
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
            self.failures.push(format!(
                "{}\n    alacritty: {expected:?}\n    native:    {actual:?}\n    input: {}",
                operation(),
                self.input
            ));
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
        search_next(terminal, regex, origin, direction, side, None)
    }

    fn alacritty_direction(direction: Direction) -> AlacrittyDirection {
        match direction {
            Direction::Left => AlacrittyDirection::Left,
            Direction::Right => AlacrittyDirection::Right,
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

    fn has_leading_spacer(terminal: &Terminal) -> bool {
        (terminal.topmost_line()..=terminal.bottommost_line())
            .any(|line| terminal.cell(Point::new(line, last_column(terminal))).is_leading_spacer())
    }

    fn is_broken_wide_cell(terminal: &Terminal, point: Point) -> bool {
        let last_column = last_column(terminal);
        let cell = terminal.cell(point);
        let previous = (point.column > 0).then(|| terminal.cell(Point::new(point.line, point.column - 1)));
        let next = (point.column < last_column).then(|| terminal.cell(Point::new(point.line, point.column + 1)));
        let next_line_starts_wide = point.line < terminal.bottommost_line()
            && terminal.wraps(point.line)
            && terminal.cell(Point::new(point.line + 1, 0)).is_wide();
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

    fn has_wide_character_at_line_start(terminal: &Terminal) -> bool {
        (terminal.topmost_line()..=terminal.bottommost_line()).any(|line| terminal.cell(Point::new(line, 0)).is_wide())
    }

    fn generated_content(random: &mut Random) -> Vec<u8> {
        let mut output = String::new();
        for _ in 0..random.below(300) {
            match random.below(100) {
                0..=39 => output.push_str(random.pick(&WORDS)),
                40..=51 => output.push_str(&random.below(100_000).to_string()),
                52..=61 => output.push_str(random.pick(&PUNCTUATION)),
                62..=71 => output.push_str(&" ".repeat(1 + random.below(3))),
                72..=81 => output.push_str("\r\n"),
                82..=84 => output.push('\n'),
                85..=86 => output.push('\r'),
                87..=89 => output.push('\t'),
                90..=95 => {
                    let word = *random.pick(&WORDS);
                    output.push_str(&word.repeat(3 + random.below(8)));
                }
                _ => output.push_str(random.pick(&EDITS)),
            }
        }
        output.into_bytes()
    }

    fn generated_pattern(random: &mut Random) -> String {
        let mut pattern = String::new();
        for _ in 0..1 + random.below(3) {
            pattern.push_str(random.pick(&FRAGMENTS));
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

    fn compare_stepping(
        comparison: &mut Comparison,
        random: &mut Random,
        text: &str,
        alacritty: &mut Regex,
        native: &mut RegexSearch,
    ) {
        let (screen, terminal) = (comparison.screen, comparison.terminal);
        let bottom = Point::new(terminal.screen_lines() as i32 - 1, last_column(terminal));
        let mut expected = screen.search(alacritty, bottom, true);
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
            expected = screen.search(alacritty, expected_origin, upward);
            actual = native_search(terminal, native, actual_origin, upward);
            let operation = || format!("pattern {text:?}: step upward={upward} from {current:?}");
            if !comparison.check(operation, &expected, &actual) {
                return;
            }
        }
    }

    fn compare_pattern(comparison: &mut Comparison, random: &mut Random, pattern: &mut Pattern) {
        let Pattern { text, alacritty, direct_alacritty, native } = pattern;
        if !comparison.check(|| format!("pattern {text:?} builds"), alacritty.is_some(), native.is_some()) {
            return;
        }
        let (Some(alacritty), Some(native)) = (alacritty, native) else { return };
        let (screen, terminal) = (comparison.screen, comparison.terminal);
        let search_can_loop_forever = has_broken_wide_cell(terminal) || wraps_from_top_to_bottom(terminal);

        if !search_can_loop_forever {
            compare_stepping(comparison, random, text, alacritty, native);
            for _ in 0..6 {
                let origin = random_point(random, terminal);
                let upward = random.one_in(2);
                let expected = screen.search(alacritty, origin, upward);
                let actual = native_search(terminal, native, origin, upward);
                comparison.check(
                    || format!("pattern {text:?}: search upward={upward} from {origin:?}"),
                    expected,
                    actual,
                );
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
        ranges
            .retain(|&(start, end)| !follows_leading_spacer(terminal, start) && !follows_leading_spacer(terminal, end));
        for (start, end) in ranges {
            let expected: Vec<Match> = screen.matches(alacritty, start, end).take(MATCH_LIMIT).collect();
            let actual: Vec<Match> =
                Matches::new(terminal, native, start, end, Direction::Right).take(MATCH_LIMIT).collect();
            comparison.check(|| format!("pattern {text:?}: matches from {start:?} to {end:?}"), expected, actual);
        }

        let Some(direct_alacritty) = direct_alacritty else { return };
        if search_can_loop_forever {
            return;
        }
        for _ in 0..4 {
            let origin = random_point(random, terminal);
            let direction = *random.pick(&[Direction::Left, Direction::Right]);
            let side = *random.pick(&[Side::Left, Side::Right]);
            let mut max_lines = if random.one_in(2) { None } else { Some(random.below(total_lines(terminal) + 3)) };
            let end_can_be_skipped = match direction {
                Direction::Left => has_wide_character_at_line_start(terminal),
                Direction::Right => has_leading_spacer(terminal),
            };
            if end_can_be_skipped {
                max_lines = None;
            }
            let expected = screen
                .alacritty()
                .search_next(
                    direct_alacritty,
                    origin.to_term(),
                    alacritty_direction(direction),
                    side.to_term(),
                    max_lines,
                )
                .map(|found| Point::from_term(*found.start())..=Point::from_term(*found.end()));
            let actual = search_next(terminal, native, origin, direction, side, max_lines);
            let operation = || {
                format!("pattern {text:?}: search_next from {origin:?} {direction:?} {side:?} max_lines {max_lines:?}")
            };
            comparison.check(operation, expected, actual);
        }
    }

    fn compared_case(seed: u64, pool: &mut [Pattern]) -> Vec<String> {
        let mut random = Random::new(seed);
        let columns = 2 + random.below(29);
        let lines = 1 + random.below(8);
        let bytes = generated_content(&mut random);
        let emulator = alacritty_emulator(columns, lines, &bytes);
        let screen = emulator.lock();
        let terminal = native_terminal(columns, lines, &bytes);
        let input = format!("seed {seed}, {columns}x{lines}, bytes \"{}\"", bytes.escape_ascii());
        let mut comparison = Comparison { screen: &screen, terminal: &terminal, input, failures: Vec::new() };
        if !comparison.check(|| "topmost line".to_string(), screen.topmost_line(), terminal.topmost_line()) {
            return comparison.failures;
        }
        compare_points(&mut comparison, &mut random);
        for _ in 0..2 {
            let index = random.below(pool.len());
            compare_pattern(&mut comparison, &mut random, &mut pool[index]);
        }
        let mut literal = Pattern::new(literal_from_grid(&mut random, &terminal));
        compare_pattern(&mut comparison, &mut random, &mut literal);
        comparison.failures
    }

    #[test]
    fn native_search_matches_alacritty_on_generated_screens() {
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
        assert_eq!(found, Some(Point::new(1, 2)..=Point::new(1, 3)));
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
        let actual: Vec<Match> = Matches::new(&terminal, &mut native, start, end, Direction::Right).collect();
        assert_eq!(expected, actual);
    }

    #[test]
    fn matches_continue_across_wrapped_lines_and_stop_at_line_breaks() {
        let terminal = native_terminal(5, 4, b"hello world\r\nfoo");
        let mut regex = RegexSearch::new("lo w").unwrap();
        let found = search_next(&terminal, &mut regex, Point::new(0, 0), Direction::Right, Side::Left, None);
        assert_eq!(found, Some(Point::new(0, 3)..=Point::new(1, 1)));
        let mut regex = RegexSearch::new("d.*foo").unwrap();
        assert_eq!(search_next(&terminal, &mut regex, Point::new(0, 0), Direction::Right, Side::Left, None), None);
    }

    #[test]
    fn wide_characters_cover_both_cells_of_a_match() {
        let terminal = native_terminal(6, 2, "a日本b".as_bytes());
        let mut regex = RegexSearch::new("日本").unwrap();
        let found: Vec<Match> =
            Matches::new(&terminal, &mut regex, Point::new(0, 0), Point::new(1, 5), Direction::Right).collect();
        assert_eq!(found, vec![Point::new(0, 1)..=Point::new(0, 4)]);
    }

    #[test]
    fn uppercase_patterns_are_case_sensitive() {
        let terminal = native_terminal(20, 2, b"Foo foo FOO");
        let count = |pattern: &str| {
            let mut regex = RegexSearch::new(pattern).unwrap();
            Matches::new(&terminal, &mut regex, Point::new(0, 0), Point::new(1, 19), Direction::Right).count()
        };
        assert_eq!(count("foo"), 3);
        assert_eq!(count("Foo"), 1);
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
                text.push_str(random.pick(&WORDS));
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
            let (actual, native_time) =
                timed(|| Matches::new(&terminal, &mut native, start, end, Direction::Right).count());
            assert_eq!(expected, actual, "pattern {pattern:?}");
            println!(
                "{pattern:>16}: {actual:>7} matches, alacritty {alacritty_time:>10.2?}, native {native_time:>10.2?}"
            );
        }
    }
}
