use std::iter;
use std::ops::{Bound, Range, RangeBounds};

use super::Terminal;
use crate::emulator::{CursorShape, Point, Side};

const SEMANTIC_ESCAPE_CHARACTERS: &str = ",│`|:\"' ()[]{}<>\t";
const BRACKET_PAIRS: [(char, char); 4] = [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>')];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionType {
    Simple,
    Semantic,
    Lines,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Anchor {
    point: Point,
    side: Side,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectionRange {
    pub start: Point,
    pub end: Point,
    pub is_block: bool,
}

impl SelectionRange {
    pub fn contains(&self, point: Point) -> bool {
        self.start.line <= point.line
            && self.end.line >= point.line
            && (self.start.column <= point.column || (self.start.line != point.line && !self.is_block))
            && (self.end.column >= point.column || (self.end.line != point.line && !self.is_block))
    }

    pub fn contains_cell(&self, point: Point, is_wide: bool, cursor: Point, cursor_shape: CursorShape) -> bool {
        if cursor_shape == CursorShape::Block && cursor == point && self.is_boundary(point) {
            return false;
        }
        self.contains(point) || (is_wide && self.contains(Point::new(point.line, point.column + 1)))
    }

    fn is_boundary(&self, point: Point) -> bool {
        self.start == point
            || self.end == point
            || (self.is_block
                && ((self.start.line == point.line && self.end.column == point.column)
                    || (self.end.line == point.line && self.start.column == point.column)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub kind: SelectionType,
    start: Anchor,
    end: Anchor,
}

impl Selection {
    pub fn new(kind: SelectionType, point: Point, side: Side) -> Self {
        let anchor = Anchor { point, side };
        Self { kind, start: anchor, end: anchor }
    }

    pub fn update(&mut self, point: Point, side: Side) {
        self.end = Anchor { point, side };
    }

    fn ordered(&self) -> (Anchor, Anchor) {
        if self.start.point > self.end.point { (self.end, self.start) } else { (self.start, self.end) }
    }

    pub fn is_empty(&self) -> bool {
        let (start, end) = self.ordered();
        self.kind == SelectionType::Simple
            && (start == end
                || (start.side == Side::Right
                    && end.side == Side::Left
                    && start.point.line == end.point.line
                    && start.point.column + 1 == end.point.column))
    }

    #[cfg(test)]
    pub fn rotate(self, terminal: &Terminal, range: &Range<i32>, delta: i32) -> Option<Self> {
        self.rotate_within(terminal.bottommost_line(), terminal.columns() - 1, range, delta)
    }

    pub fn rotate_within(mut self, bottommost_line: i32, last_column: usize, range: &Range<i32>, delta: i32) -> Option<Self> {
        let inside_region = |line: i32| (line >= range.start || range.start == 0) && line < range.end;
        let (start, end) =
            if self.start.point > self.end.point { (&mut self.end, &mut self.start) } else { (&mut self.start, &mut self.end) };
        if inside_region(start.point.line) {
            start.point.line = (start.point.line - delta).min(bottommost_line);
            if start.point.line >= range.end && end.point.line < range.end {
                return None;
            }
            if start.point.line < range.start && range.start != 0 {
                *start = Anchor { point: Point::new(range.start, 0), side: Side::Left };
            }
        }
        if inside_region(end.point.line) {
            end.point.line = (end.point.line - delta).min(bottommost_line);
            if end.point.line < start.point.line {
                return None;
            }
            if end.point.line >= range.end {
                *end = Anchor { point: Point::new(range.end - 1, last_column), side: Side::Right };
            }
        }
        Some(self)
    }

    pub fn intersects_range(&self, range: impl RangeBounds<i32>) -> bool {
        let first = self.start.point.line.min(self.end.point.line);
        let last = self.start.point.line.max(self.end.point.line);
        let top = match range.start_bound() {
            Bound::Included(&line) => line,
            Bound::Excluded(&line) => line + 1,
            Bound::Unbounded => i32::MIN,
        };
        let bottom = match range.end_bound() {
            Bound::Included(&line) => line,
            Bound::Excluded(&line) => line - 1,
            Bound::Unbounded => i32::MAX,
        };
        bottom >= first && top <= last
    }

    pub fn to_range(&self, terminal: &Terminal) -> Option<SelectionRange> {
        let (mut start, mut end) = self.ordered();
        if end.point.line < terminal.topmost_line() {
            return None;
        }
        start.point = clamped(terminal, start.point);
        end.point = clamped(terminal, end.point);
        match self.kind {
            SelectionType::Simple => self.simple_range(start, end, terminal.columns()),
            SelectionType::Semantic => Some(semantic_range(terminal, start.point, end.point)),
            SelectionType::Lines => {
                Some(SelectionRange { start: line_start(terminal, start.point), end: line_end(terminal, end.point), is_block: false })
            }
        }
    }

    fn simple_range(&self, start: Anchor, end: Anchor, columns: usize) -> Option<SelectionRange> {
        if self.is_empty() {
            return None;
        }
        let mut first = start.point;
        let mut last = end.point;
        if end.side == Side::Left && first != last {
            last = if last.column == 0 { Point::new(last.line - 1, columns - 1) } else { Point::new(last.line, last.column - 1) };
        }
        if start.side == Side::Right && first != last {
            first = if first.column + 1 == columns { Point::new(first.line + 1, 0) } else { Point::new(first.line, first.column + 1) };
        }
        Some(SelectionRange { start: first, end: last, is_block: false })
    }
}

pub fn word_at(terminal: &Terminal, point: Point) -> Option<(Point, Point)> {
    let range = Selection::new(SelectionType::Semantic, point, Side::Left).to_range(terminal)?;
    Some((range.start, range.end))
}

pub fn selection_to_string(terminal: &Terminal, selection: &Selection) -> Option<String> {
    let range = selection.to_range(terminal)?;
    let text = bounds_to_string(terminal, range.start, range.end);
    Some(if selection.kind == SelectionType::Lines { text + "\n" } else { text })
}

pub fn bounds_to_string(terminal: &Terminal, start: Point, end: Point) -> String {
    let last_column = terminal.columns() - 1;
    let mut text = String::new();
    for line in start.line..=end.line {
        let first = if line == start.line { start.column } else { 0 };
        let last = if line == end.line { end.column } else { last_column };
        push_line(terminal, line, first, last, line == end.line, &mut text);
    }
    if text.ends_with('\n') {
        text.pop();
    }
    text
}

fn push_line(terminal: &Terminal, line: i32, mut first: usize, last: usize, include_wrapped_wide: bool, text: &mut String) {
    let columns = terminal.columns();
    let length = line_length(terminal, line).min(last + 1);
    if terminal.cell(Point::new(line, first)).is_trailing_spacer() {
        first = first.saturating_sub(1);
    }
    let mut skipping_tab = false;
    for column in first..length {
        let cell = terminal.cell(Point::new(line, column));
        let character = cell.character();
        if skipping_tab {
            if terminal.is_tab_stop(column) || character != ' ' {
                skipping_tab = false;
            } else {
                continue;
            }
        }
        if character == '\t' {
            skipping_tab = true;
        }
        if !cell.is_spacer() {
            text.push(character);
            text.extend(cell.zerowidth());
        }
    }
    if last >= columns - 1 && (length == 0 || !terminal.cell(Point::new(line, length - 1)).wraps()) {
        text.push('\n');
    }
    if length == columns
        && length >= 2
        && include_wrapped_wide
        && line < terminal.bottommost_line()
        && terminal.cell(Point::new(line, length - 1)).is_leading_spacer()
    {
        let wrapped = terminal.cell(Point::new(line + 1, 0));
        text.push(wrapped.character());
        text.extend(wrapped.zerowidth());
    }
}

#[cfg(test)]
pub fn ends_on_leading_spacer(terminal: &Terminal, end: Point) -> bool {
    let columns = terminal.columns();
    columns >= 2
        && end.column == columns - 1
        && line_length(terminal, end.line) == columns
        && terminal.cell(Point::new(end.line, columns - 1)).is_leading_spacer()
}

fn line_length(terminal: &Terminal, line: i32) -> usize {
    let columns = terminal.columns();
    if terminal.wraps(line) {
        return columns;
    }
    (0..columns)
        .rev()
        .find(|&column| {
            let cell = terminal.cell(Point::new(line, column));
            cell.character() != ' ' || !cell.zerowidth().is_empty()
        })
        .map_or(0, |column| column + 1)
}

fn clamped(terminal: &Terminal, point: Point) -> Point {
    let last_column = terminal.columns() - 1;
    if point.line < terminal.topmost_line() {
        Point::new(terminal.topmost_line(), 0)
    } else if point.line > terminal.bottommost_line() {
        Point::new(terminal.bottommost_line(), last_column)
    } else {
        Point::new(point.line, point.column.min(last_column))
    }
}

fn next_point(terminal: &Terminal, point: Point) -> Option<Point> {
    let last_column = terminal.columns() - 1;
    if point >= Point::new(terminal.bottommost_line(), last_column) {
        return None;
    }
    Some(if point.column >= last_column { Point::new(point.line + 1, 0) } else { Point::new(point.line, point.column + 1) })
}

fn previous_point(terminal: &Terminal, point: Point) -> Option<Point> {
    if point <= Point::new(terminal.topmost_line(), 0) {
        return None;
    }
    Some(if point.column == 0 { Point::new(point.line - 1, terminal.columns() - 1) } else { Point::new(point.line, point.column - 1) })
}

type Neighbor = fn(&Terminal, Point) -> Option<Point>;

fn walk(terminal: &Terminal, point: Point, neighbor: Neighbor) -> impl Iterator<Item = Point> + '_ {
    iter::successors(neighbor(terminal, point), move |&current| neighbor(terminal, current))
}

fn semantic_range(terminal: &Terminal, start: Point, end: Point) -> SelectionRange {
    if start == end
        && let Some(matching) = matching_bracket(terminal, start)
    {
        return if matching < start {
            SelectionRange { start: matching, end, is_block: false }
        } else {
            SelectionRange { start, end: matching, is_block: false }
        };
    }
    SelectionRange { start: semantic_search_left(terminal, start), end: semantic_search_right(terminal, end), is_block: false }
}

fn matching_bracket(terminal: &Terminal, point: Point) -> Option<Point> {
    let opening = terminal.cell(point).character();
    let (forward, closing) = BRACKET_PAIRS.iter().find_map(|&(open, close)| {
        if open == opening {
            Some((true, close))
        } else if close == opening {
            Some((false, open))
        } else {
            None
        }
    })?;
    let neighbor: Neighbor = if forward { next_point } else { previous_point };
    let mut depth = 0;
    for candidate in walk(terminal, point, neighbor) {
        let character = terminal.cell(candidate).character();
        if character == closing && depth == 0 {
            return Some(candidate);
        }
        if character == opening {
            depth += 1;
        } else if character == closing {
            depth -= 1;
        }
    }
    None
}

fn is_semantic_escape(terminal: &Terminal, point: Point) -> bool {
    let cell = terminal.cell(point);
    !cell.is_spacer() && SEMANTIC_ESCAPE_CHARACTERS.contains(cell.character())
}

fn ends_line(terminal: &Terminal, point: Point) -> bool {
    point.column == terminal.columns() - 1 && !terminal.wraps(point.line)
}

fn semantic_search_left(terminal: &Terminal, point: Point) -> Point {
    let start = Point::new(point.line.max(terminal.topmost_line()), point.column);
    let mut reached = start;
    for candidate in walk(terminal, start, previous_point) {
        if ends_line(terminal, candidate) {
            return reached;
        }
        if is_semantic_escape(terminal, candidate) {
            return walk(terminal, candidate, next_point).find(|&after| !terminal.cell(after).is_spacer()).unwrap_or(candidate);
        }
        reached = candidate;
    }
    reached
}

fn semantic_search_right(terminal: &Terminal, point: Point) -> Point {
    let start = Point::new(point.line.max(terminal.topmost_line()), point.column);
    if ends_line(terminal, start) {
        return start;
    }
    let mut reached = start;
    for candidate in walk(terminal, start, next_point) {
        if is_semantic_escape(terminal, candidate) {
            return previous_point(terminal, candidate).unwrap_or(candidate);
        }
        reached = candidate;
        if ends_line(terminal, candidate) {
            break;
        }
    }
    reached
}

fn line_start(terminal: &Terminal, point: Point) -> Point {
    let mut line = point.line;
    while line > terminal.topmost_line() && terminal.wraps(line - 1) {
        line -= 1;
    }
    Point::new(line, 0)
}

fn line_end(terminal: &Terminal, point: Point) -> Point {
    let mut line = point.line;
    while line + 1 < terminal.screen_lines() as i32 && terminal.wraps(line) {
        line += 1;
    }
    Point::new(line, terminal.columns() - 1)
}

#[cfg(test)]
mod tests {
    use std::fmt::{Debug, Write};
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use alacritty_terminal::grid::{Dimensions, Indexed};
    use alacritty_terminal::index::{Column, Line};
    use alacritty_terminal::selection::{Selection as AlacrittySelection, SelectionRange as AlacrittyRange};
    use alacritty_terminal::term::cell::Flags;

    use super::*;
    use crate::emulator::{Emulator, GridSize, Parser, Screen, SelectionKind, Settings};

    const OPERATIONS_PER_CASE: usize = 25;

    fn grid_size(columns: usize, lines: usize) -> GridSize {
        GridSize { columns, lines, cell_width: 10.0, cell_height: 20.0 }
    }

    fn terminal(columns: usize, lines: usize, bytes: &[u8]) -> Terminal {
        let mut terminal = Terminal::new(&Settings::default(), grid_size(columns, lines));
        terminal.advance(bytes);
        terminal
    }

    fn range(start: Point, end: Point) -> SelectionRange {
        SelectionRange { start, end, is_block: false }
    }

    fn selection(kind: SelectionType, anchors: &[(i32, usize, Side)]) -> Selection {
        let (&(line, column, side), updates) = anchors.split_first().unwrap();
        let mut selection = Selection::new(kind, Point::new(line, column), side);
        for &(line, column, side) in updates {
            selection.update(Point::new(line, column), side);
        }
        selection
    }

    #[test]
    fn single_cell_is_selected_from_either_side() {
        let terminal = terminal(2, 1, b"");
        let point = Point::new(0, 0);
        for (first, second) in [(Side::Left, Side::Right), (Side::Right, Side::Left)] {
            let selection = selection(SelectionType::Simple, &[(0, 0, first), (0, 0, second)]);
            assert_eq!(selection.to_range(&terminal), Some(range(point, point)));
        }
    }

    #[test]
    fn selection_between_adjacent_cells_is_empty() {
        let terminal = terminal(2, 1, b"");
        let forward = selection(SelectionType::Simple, &[(0, 0, Side::Right), (0, 1, Side::Left)]);
        let backward = selection(SelectionType::Simple, &[(0, 1, Side::Left), (0, 0, Side::Right)]);
        assert!(forward.is_empty() && backward.is_empty());
        assert_eq!(forward.to_range(&terminal), None);
        assert_eq!(backward.to_range(&terminal), None);
    }

    #[test]
    fn simple_selection_excludes_cells_outside_the_anchored_sides() {
        let terminal = terminal(5, 2, b"");
        let downward = selection(SelectionType::Simple, &[(0, 1, Side::Right), (1, 1, Side::Right)]);
        assert_eq!(downward.to_range(&terminal), Some(range(Point::new(0, 2), Point::new(1, 1))));
        let shrunk = selection(SelectionType::Simple, &[(1, 1, Side::Right), (0, 1, Side::Right), (0, 0, Side::Right)]);
        assert_eq!(shrunk.to_range(&terminal), Some(range(Point::new(0, 1), Point::new(1, 1))));
    }

    #[test]
    fn simple_selection_emptiness_follows_sides() {
        let mut selection = Selection::new(SelectionType::Simple, Point::new(1, 0), Side::Right);
        assert!(selection.is_empty());
        selection.update(Point::new(1, 1), Side::Left);
        assert!(selection.is_empty());
        selection.update(Point::new(0, 0), Side::Right);
        assert!(!selection.is_empty());
    }

    #[test]
    fn rotation_moves_selections_with_the_scrolled_content() {
        let terminal = terminal(5, 10, b"");
        let lines = selection(SelectionType::Lines, &[(9, 1, Side::Left), (4, 1, Side::Right)]).rotate(&terminal, &(0..10), 4);
        assert_eq!(lines.unwrap().to_range(&terminal), Some(range(Point::new(0, 0), Point::new(5, 4))));
        let words = selection(SelectionType::Semantic, &[(9, 3, Side::Left), (4, 1, Side::Right)]).rotate(&terminal, &(0..10), 4);
        assert_eq!(words.unwrap().to_range(&terminal), Some(range(Point::new(0, 1), Point::new(5, 3))));
        let cells = selection(SelectionType::Simple, &[(9, 3, Side::Right), (4, 1, Side::Right)]).rotate(&terminal, &(0..10), 4);
        assert_eq!(cells.unwrap().to_range(&terminal), Some(range(Point::new(0, 2), Point::new(5, 3))));
    }

    #[test]
    fn rotation_clamps_selections_to_the_scroll_region() {
        let terminal = terminal(5, 10, b"");
        let up = selection(SelectionType::Simple, &[(7, 3, Side::Right), (4, 1, Side::Right)]).rotate(&terminal, &(1..9), 4);
        assert_eq!(up.unwrap().to_range(&terminal), Some(range(Point::new(1, 0), Point::new(3, 3))));
        let down = selection(SelectionType::Simple, &[(4, 3, Side::Right), (1, 1, Side::Left)]).rotate(&terminal, &(1..9), -5);
        assert_eq!(down.unwrap().to_range(&terminal), Some(range(Point::new(6, 1), Point::new(8, 4))));
        let gone = selection(SelectionType::Simple, &[(2, 0, Side::Left), (3, 0, Side::Right)]).rotate(&terminal, &(1..9), -7);
        assert_eq!(gone, None);
    }

    #[test]
    fn intersection_accepts_every_range_shape() {
        let selection = selection(SelectionType::Lines, &[(3, 1, Side::Left), (6, 1, Side::Right)]);
        assert!(selection.intersects_range(..));
        assert!(selection.intersects_range(2..));
        assert!(selection.intersects_range(2..=4));
        assert!(selection.intersects_range(2..=7));
        assert!(selection.intersects_range(4..=5));
        assert!(selection.intersects_range(5..8));
        assert!(!selection.intersects_range(..=2));
        assert!(!selection.intersects_range(7..=8));
    }

    #[test]
    fn words_stop_at_semantic_escapes_and_brackets_match() {
        let terminal = terminal(20, 2, b"say (hello, world)");
        assert_eq!(word_at(&terminal, Point::new(0, 7)), Some((Point::new(0, 5), Point::new(0, 9))));
        assert_eq!(word_at(&terminal, Point::new(0, 4)), Some((Point::new(0, 4), Point::new(0, 17))));
        assert_eq!(word_at(&terminal, Point::new(0, 17)), Some((Point::new(0, 4), Point::new(0, 17))));
    }

    #[test]
    fn text_joins_wrapped_lines_and_drops_trailing_blanks() {
        let terminal = terminal(5, 3, b"abcdefg  \r\nhi");
        assert_eq!(bounds_to_string(&terminal, Point::new(0, 0), Point::new(2, 4)), "abcdefg\nhi");
        let lines = selection(SelectionType::Lines, &[(0, 2, Side::Left)]);
        assert_eq!(selection_to_string(&terminal, &lines), Some("abcdefg\n".to_string()));
    }

    #[test]
    fn text_keeps_wide_characters_combining_marks_and_tabs() {
        let terminal = terminal(10, 2, "日本e\u{301}\tx".as_bytes());
        assert_eq!(bounds_to_string(&terminal, Point::new(0, 1), Point::new(0, 9)), "日本e\u{301}\tx");
    }

    #[test]
    fn a_selection_ending_on_a_leading_spacer_takes_the_wrapped_wide_character() {
        let terminal = terminal(5, 2, "abcd日".as_bytes());
        assert_eq!(bounds_to_string(&terminal, Point::new(0, 0), Point::new(0, 4)), "abcd日");
        assert_eq!(bounds_to_string(&terminal, Point::new(0, 0), Point::new(1, 1)), "abcd日");
    }

    #[test]
    fn trailing_spacer_in_the_first_column_is_skipped() {
        let mut terminal = terminal(6, 1, "日ab\x1b[1G\x1b[P".as_bytes());
        terminal.state.grid.cell_mut(0, 0).insert(super::super::grid::Cell::SPACER);
        assert_eq!(bounds_to_string(&terminal, Point::new(0, 0), Point::new(0, 5)), "ab");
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

    #[derive(Clone)]
    enum Step {
        Bytes(Vec<u8>),
        Resize(usize, usize),
    }

    #[derive(Clone)]
    struct Case {
        columns: usize,
        lines: usize,
        steps: Vec<Step>,
    }

    impl Case {
        fn escaped(&self) -> String {
            let mut text = format!("#size {}x{}\n", self.columns, self.lines);
            for step in &self.steps {
                match step {
                    Step::Bytes(bytes) => text.push_str(&bytes.escape_ascii().to_string()),
                    Step::Resize(columns, lines) => text.push_str(&format!("\n#resize {columns}x{lines}\n")),
                }
            }
            text
        }
    }

    struct Generator {
        lines: usize,
        alt_screen: bool,
        partial_region: bool,
    }

    fn generated_bytes(random: &mut Random, generator: &mut Generator) -> Vec<u8> {
        const FRAGMENTS: [&str; 37] = [
            "hello",
            "foo.bar",
            "a,b",
            "x|y",
            "path/to:file",
            "(paren)",
            "[box]",
            "{brace}",
            "<angle>",
            "((x)",
            "x))]",
            "'quote'",
            "\"double\"",
            "`tick`",
            "a│b",
            "日本語",
            "界",
            "ab日",
            "👍🏽",
            "🇨🇷",
            "e\u{301}",
            "\u{301}",
            "a\u{200d}b",
            "❤\u{fe0f}",
            "tab\t",
            "\t",
            "\t\t",
            "   ",
            " ",
            "word ",
            "~",
            "12345678",
            "-",
            "x",
            "end.",
            "ｗｉｄｅ",
            "a  ",
        ];
        const SEQUENCES: [&str; 21] = [
            "\x1b[K",
            "\x1b[1K",
            "\x1b[2K",
            "\x1b[J",
            "\x1b[2J",
            "\x1b[3J",
            "\x1bH",
            "\x1b[g",
            "\x1b[3g",
            "\x1b[?7l",
            "\x1b[?7h",
            "\x1b[?25l",
            "\x1b[?25h",
            "\x1b[4l",
            "\x1bD",
            "\x1bM",
            "\x1bE",
            "\x1b[r",
            "\x1b[?1049h",
            "\x1b[?1049l",
            "\x1b#8",
        ];
        const PARAMETERIZED: &[u8] = b"LMSTCDABGdIZbEF";
        let text = match random.below(100) {
            0..=49 => random.pick(&FRAGMENTS).to_string(),
            50..=69 => random.pick(&["\r\n", "\n", "\r", "\x08"]).to_string(),
            70..=79 => {
                let sequence = *random.pick(&SEQUENCES);
                match sequence {
                    "\x1b[?1049h" => generator.alt_screen = true,
                    "\x1b[?1049l" => generator.alt_screen = false,
                    "\x1b[r" => generator.partial_region = false,
                    _ => {}
                }
                sequence.to_string()
            }
            80..=89 => {
                let (count, action) = (random.below(6), *random.pick(PARAMETERIZED));
                if generator.partial_region && b"ABEF".contains(&action) {
                    return Vec::new();
                }
                format!("\x1b[{count}{}", action as char)
            }
            90..=94 => format!("\x1b[{};{}H", random.below(10), random.below(24)),
            95..=97 => {
                let (top, bottom) = (random.below(6), random.below(10));
                let (first, last) = (top.max(1), if bottom == 0 { generator.lines } else { bottom });
                let clamped = last.min(generator.lines);
                if first < last && first >= clamped {
                    return Vec::new();
                }
                if first < clamped {
                    generator.partial_region = first > 1 || clamped < generator.lines;
                }
                format!("\x1b[{top};{bottom}r")
            }
            _ => format!("\x1b[{} q", random.below(7)),
        };
        text.into_bytes()
    }

    fn generated_case(random: &mut Random) -> Case {
        let columns = 2 + random.below(19);
        let lines = 1 + random.below(8);
        let mut generator = Generator { lines, alt_screen: false, partial_region: false };
        let mut current_columns = columns;
        let steps = (0..20 + random.below(130))
            .map(|_| {
                if random.below(80) == 0 {
                    let next = 2 + random.below(19);
                    if !generator.alt_screen {
                        current_columns = next;
                    }
                    generator.lines = 1 + random.below(8);
                    generator.partial_region = false;
                    Step::Resize(current_columns, generator.lines)
                } else {
                    Step::Bytes(generated_bytes(random, &mut generator))
                }
            })
            .collect();
        Case { columns, lines, steps }
    }

    struct Engines {
        alacritty: Emulator,
        core: Terminal,
    }

    impl Engines {
        fn new(case: &Case) -> Self {
            let alacritty = Emulator::alacritty_headless(case.columns, case.lines);
            let mut parser = Parser::default();
            let mut core = Terminal::new(&Settings::default(), grid_size(case.columns, case.lines));
            for step in &case.steps {
                match step {
                    Step::Bytes(bytes) => {
                        parser.advance(&alacritty, bytes);
                        core.advance(bytes);
                    }
                    Step::Resize(columns, lines) => {
                        parser.flush(&alacritty);
                        alacritty.resize(grid_size(*columns, *lines));
                        core.resize(grid_size(*columns, *lines));
                    }
                }
            }
            parser.flush(&alacritty);
            Self { alacritty, core }
        }
    }

    #[derive(Clone, Debug)]
    enum Operation {
        Select { kind: SelectionType, anchors: Vec<(Point, Side)>, rotation: Option<(Range<i32>, i32)> },
        SelectAll,
        SelectLines(i32, i32),
        WordAt(Point),
        Text(Point, Point),
    }

    fn any_point(random: &mut Random, core: &Terminal) -> Point {
        let top = core.topmost_line() - 2;
        let height = (core.bottommost_line() + 2 - top + 1) as usize;
        Point::new(top + random.below(height) as i32, random.below(core.columns() + 2))
    }

    fn grid_point(random: &mut Random, core: &Terminal) -> Point {
        let height = (core.bottommost_line() - core.topmost_line() + 1) as usize;
        Point::new(core.topmost_line() + random.below(height) as i32, random.below(core.columns()))
    }

    fn any_side(random: &mut Random) -> Side {
        *random.pick(&[Side::Left, Side::Right])
    }

    fn generated_operation(random: &mut Random, core: &Terminal) -> Operation {
        match random.below(20) {
            0 => Operation::SelectAll,
            1 => Operation::SelectLines(any_point(random, core).line, any_point(random, core).line),
            2..=4 => Operation::WordAt(any_point(random, core)),
            5..=8 => {
                let first = grid_point(random, core);
                let second = grid_point(random, core);
                if random.below(10) == 0 { Operation::Text(first, second) } else { Operation::Text(first.min(second), first.max(second)) }
            }
            _ => {
                let kind = *random.pick(&[SelectionType::Simple, SelectionType::Semantic, SelectionType::Lines]);
                let anchors = (0..1 + random.below(4)).map(|_| (any_point(random, core), any_side(random))).collect();
                let rotation = (random.below(4) == 0).then(|| {
                    let lines = core.screen_lines();
                    let top = random.below(lines);
                    let bottom = top + 1 + random.below(lines - top);
                    let delta = random.below(2 * lines + 5) as i32 - lines as i32 - 2;
                    (top as i32..bottom as i32, delta)
                });
                Operation::Select { kind, anchors, rotation }
            }
        }
    }

    fn compared<T: PartialEq + Debug>(what: &str, expected: T, actual: T) -> Option<String> {
        (expected != actual).then(|| format!("{what}: alacritty {expected:?}, core {actual:?}"))
    }

    fn facade_kind(kind: SelectionType) -> SelectionKind {
        match kind {
            SelectionType::Simple => SelectionKind::Simple,
            SelectionType::Semantic => SelectionKind::Word,
            SelectionType::Lines => SelectionKind::Lines,
        }
    }

    fn converted(range: AlacrittyRange) -> SelectionRange {
        SelectionRange { start: Point::from_term(range.start), end: Point::from_term(range.end), is_block: range.is_block }
    }

    fn is_inside(core: &Terminal, point: Point) -> bool {
        (core.topmost_line()..=core.bottommost_line()).contains(&point.line) && point.column < core.columns()
    }

    fn drawn_cursor(core: &Terminal) -> Point {
        let cursor = core.cursor_point();
        if core.cell(cursor).is_trailing_spacer() { Point::new(cursor.line, cursor.column - 1) } else { cursor }
    }

    fn intersection_difference(expected: &AlacrittySelection, actual: &Selection, core: &Terminal) -> Option<String> {
        if expected.intersects_range(..) != actual.intersects_range(..) {
            return Some("intersects ..".to_string());
        }
        for line in core.topmost_line() - 2..=core.bottommost_line() + 2 {
            let checks = [
                ("line..line + 2", expected.intersects_range(Line(line)..Line(line + 2)), actual.intersects_range(line..line + 2)),
                ("line..=line", expected.intersects_range(Line(line)..=Line(line)), actual.intersects_range(line..=line)),
                ("..line", expected.intersects_range(..Line(line)), actual.intersects_range(..line)),
                ("..=line", expected.intersects_range(..=Line(line)), actual.intersects_range(..=line)),
                ("line..", expected.intersects_range(Line(line)..), actual.intersects_range(line..)),
            ];
            if let Some((shape, expected, actual)) = checks.into_iter().find(|(_, expected, actual)| expected != actual) {
                return Some(format!("intersects {shape} with line {line}: alacritty {expected}, core {actual}"));
            }
        }
        None
    }

    fn cell_difference(screen: &Screen, core: &Terminal, expected: &AlacrittyRange, actual: &SelectionRange) -> Option<String> {
        let term = screen.alacritty();
        let alacritty_cursor = term.renderable_content().cursor;
        let cursor = drawn_cursor(core);
        let shape = core.cursor_shape();
        let drawn = (Point::from_term(alacritty_cursor.point), CursorShape::from_term(alacritty_cursor.shape));
        if let Some(difference) = compared("drawn cursor", drawn, (cursor, shape)) {
            return Some(difference);
        }
        let top = (actual.start.line.min(actual.end.line) - 1).max(core.topmost_line());
        let bottom = (actual.start.line.max(actual.end.line) + 1).min(core.bottommost_line());
        for line in top..=bottom {
            for column in 0..core.columns() {
                let point = Point::new(line, column);
                let indexed = Indexed { point: point.to_term(), cell: &term.grid()[point.to_term()] };
                let expected = expected.contains_cell(&indexed, alacritty_cursor.point, alacritty_cursor.shape);
                let actual = actual.contains_cell(point, core.cell(point).is_wide(), cursor, shape);
                if let Some(difference) = compared(&format!("cell {point:?} selected"), expected, actual) {
                    return Some(difference);
                }
            }
        }
        None
    }

    fn selection_difference(screen: &Screen, core: &Terminal, selection: Option<&Selection>) -> Option<String> {
        let term = screen.alacritty();
        let expected = term.selection.as_ref();
        if let Some(difference) = compared("selection exists", expected.is_some(), selection.is_some()) {
            return Some(difference);
        }
        let (Some(expected), Some(actual)) = (expected, selection) else { return None };
        let expected_range = expected.to_range(term);
        let actual_range = actual.to_range(core);
        compared("has selection", screen.has_selection(), !actual.is_empty())
            .or_else(|| compared("range", expected_range.map(converted), actual_range))
            .or_else(|| intersection_difference(expected, actual, core))
            .or_else(|| {
                if actual_range.is_some_and(|range| ends_on_leading_spacer(core, range.end)) {
                    return None;
                }
                let text = catch_unwind(AssertUnwindSafe(|| screen.selection_text())).ok()?;
                compared("selection text", text, selection_to_string(core, actual))
            })
            .or_else(|| cell_difference(screen, core, &expected_range?, &actual_range?))
    }

    fn difference(engines: &Engines, operation: &Operation) -> Option<String> {
        let mut screen = engines.alacritty.lock();
        let core = &engines.core;
        let geometry = |columns, top, bottom| (columns, top, bottom);
        if let Some(difference) = compared(
            "geometry",
            geometry(screen.columns(), screen.topmost_line(), screen.bottommost_line()),
            geometry(core.columns(), core.topmost_line(), core.bottommost_line()),
        ) {
            return Some(difference);
        }
        match operation {
            Operation::Select { kind, anchors, rotation } => {
                let (&(point, side), updates) = anchors.split_first()?;
                screen.select(facade_kind(*kind), point, side);
                let mut selection = Selection::new(*kind, point, side);
                for &(point, side) in updates {
                    screen.extend_selection(point, side);
                    selection.update(point, side);
                }
                let selection = match rotation {
                    Some((region, delta)) => {
                        let rotated =
                            screen.alacritty_mut().selection.take().and_then(|selection| {
                                selection.rotate(screen.alacritty(), &(Line(region.start)..Line(region.end)), *delta)
                            });
                        screen.alacritty_mut().selection = rotated;
                        selection.rotate(core, region, *delta)
                    }
                    None => Some(selection),
                };
                selection_difference(&screen, core, selection.as_ref())
            }
            Operation::SelectAll => {
                screen.select_all();
                let mut selection = Selection::new(SelectionType::Simple, Point::new(core.topmost_line(), 0), Side::Left);
                selection.update(Point::new(core.bottommost_line(), core.columns() - 1), Side::Right);
                selection_difference(&screen, core, Some(&selection))
            }
            Operation::SelectLines(first, last) => {
                screen.select_lines(*first, *last);
                let mut selection = Selection::new(SelectionType::Lines, Point::new(*first, 0), Side::Left);
                selection.update(Point::new(*last, core.columns() - 1), Side::Right);
                selection_difference(&screen, core, Some(&selection))
            }
            Operation::WordAt(point) => compared("word", screen.word_at(*point), word_at(core, *point)),
            Operation::Text(start, end) => {
                if !is_inside(core, *start) || !is_inside(core, *end) {
                    return None;
                }
                if ends_on_leading_spacer(core, *end) {
                    return None;
                }
                let expected = catch_unwind(AssertUnwindSafe(|| screen.text(*start, *end))).ok()?;
                compared("text", expected, bounds_to_string(core, *start, *end))
            }
        }
    }

    fn minimized(mut case: Case, operation: &Operation) -> Case {
        let mut chunk = case.steps.len().div_ceil(2);
        while chunk >= 1 {
            let mut offset = 0;
            while offset < case.steps.len() {
                let mut candidate = case.clone();
                candidate.steps.drain(offset..(offset + chunk).min(case.steps.len()));
                if difference(&Engines::new(&candidate), operation).is_some() {
                    case = candidate;
                } else {
                    offset += chunk;
                }
            }
            chunk /= 2;
        }
        case
    }

    fn flag_marks(wide: bool, trailing: bool, leading: bool, wraps: bool) -> String {
        [(wide, 'W'), (trailing, 's'), (leading, 'L'), (wraps, '+')]
            .into_iter()
            .filter_map(|(present, mark)| present.then_some(mark))
            .collect()
    }

    fn alacritty_dump(screen: &Screen) -> String {
        let grid = screen.alacritty().grid();
        let mut dump = String::new();
        for line in grid.topmost_line().0..=grid.bottommost_line().0 {
            let _ = write!(dump, "{line:>4} |");
            for column in 0..grid.columns() {
                let cell = &grid[Line(line)][Column(column)];
                let flags = cell.flags;
                dump.push(cell.c);
                dump.extend(cell.zerowidth().into_iter().flatten());
                dump.push_str(&flag_marks(
                    flags.contains(Flags::WIDE_CHAR),
                    flags.contains(Flags::WIDE_CHAR_SPACER),
                    flags.contains(Flags::LEADING_WIDE_CHAR_SPACER),
                    flags.contains(Flags::WRAPLINE),
                ));
                dump.push('|');
            }
            dump.push('\n');
        }
        dump
    }

    fn core_dump(core: &Terminal) -> String {
        let mut dump = String::new();
        for line in core.topmost_line()..=core.bottommost_line() {
            let _ = write!(dump, "{line:>4} |");
            for column in 0..core.columns() {
                let cell = core.cell(Point::new(line, column));
                dump.push(cell.character());
                dump.extend(cell.zerowidth());
                dump.push_str(&flag_marks(cell.is_wide(), cell.is_trailing_spacer(), cell.is_leading_spacer(), cell.wraps()));
                dump.push('|');
            }
            dump.push('\n');
        }
        dump
    }

    fn failure_report(seed: u64, case: Case, operation: &Operation) -> String {
        let small = minimized(case, operation);
        let engines = Engines::new(&small);
        let detail = difference(&engines, operation).unwrap_or_default();
        let alacritty = alacritty_dump(&engines.alacritty.lock());
        let core = core_dump(&engines.core);
        let grids = if alacritty == core {
            format!("grids agree:\n{core}")
        } else {
            format!("grids differ:\nalacritty:\n{alacritty}core:\n{core}")
        };
        format!("seed {seed}: {operation:?}\n  {detail}\n  input: {}\n{grids}", small.escaped())
    }

    #[test]
    fn selection_matches_alacritty_on_generated_input() {
        let cases: u64 = std::env::var("BRISA_SELECTION_CASES").ok().and_then(|value| value.parse().ok()).unwrap_or(400);
        let mut failures = Vec::new();
        for seed in 0..cases {
            let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
            let case = generated_case(&mut random);
            let engines = Engines::new(&case);
            for _ in 0..OPERATIONS_PER_CASE {
                let operation = generated_operation(&mut random, &engines.core);
                if difference(&engines, &operation).is_some() {
                    failures.push(failure_report(seed, case.clone(), &operation));
                    break;
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} generated case(s) differ:\n{}",
            failures.len(),
            failures.iter().take(3).cloned().collect::<Vec<_>>().join("\n")
        );
    }
}
