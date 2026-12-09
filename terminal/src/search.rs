use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Boundary, Column, Direction, Line, Point, Side};
use alacritty_terminal::term::Term;
use alacritty_terminal::term::search::{Match, RegexIter, RegexSearch};

const COUNT_LIMIT: usize = 9999;

pub fn escape(query: &str) -> String {
    let mut pattern = String::with_capacity(query.len() * 2);
    for character in query.chars() {
        if "\\.+*?()|[]{}^$#&-~".contains(character) {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern
}

pub struct Search {
    pub query: String,
    pub editing: bool,
    regex: Option<RegexSearch>,
    pub current: Option<Match>,
    pub index: usize,
    pub total: usize,
}

impl Search {
    pub fn new() -> Self {
        Self { query: String::new(), editing: true, regex: None, current: None, index: 0, total: 0 }
    }

    pub fn has_regex(&self) -> bool {
        self.regex.is_some()
    }

    fn rebuild(&mut self) {
        self.regex = if self.query.is_empty() { None } else { RegexSearch::new(&escape(&self.query)).ok() };
    }

    pub fn count_label(&self) -> String {
        let shown = |value: usize| if value > COUNT_LIMIT { format!("{COUNT_LIMIT}+") } else { value.to_string() };
        format!("{}/{}", shown(self.index), shown(self.total))
    }

    fn recount<T>(&mut self, term: &Term<T>) {
        let Some(regex) = self.regex.as_mut() else {
            (self.index, self.total) = (0, 0);
            return;
        };
        let grid = term.grid();
        let top = Point::new(grid.topmost_line(), Column(0));
        let end = Point::new(grid.bottommost_line(), grid.last_column());
        let mut count = |until: Point| RegexIter::new(top, until, Direction::Right, term, regex).take(COUNT_LIMIT + 1).count();
        self.total = count(end);
        self.index = self.current.as_ref().map_or(0, |current| count(*current.end()));
    }

    pub fn set_query<T>(&mut self, term: &Term<T>, query: String) {
        self.query = query;
        self.rebuild();
        self.current = self.regex.as_mut().and_then(|regex| {
            let bottom = Line(term.screen_lines() as i32 - 1 - term.grid().display_offset() as i32);
            term.search_next(regex, Point::new(bottom, term.grid().last_column()), Direction::Left, Side::Right, None)
        });
        self.recount(term);
    }

    pub fn step<T>(&mut self, term: &Term<T>, upward: bool) {
        let Some(regex) = self.regex.as_mut() else { return };
        let grid = term.grid();
        let origin = match (&self.current, upward) {
            (Some(current), true) => current.start().sub(term, Boundary::None, 1),
            (Some(current), false) => current.end().add(term, Boundary::None, 1),
            (None, true) => Point::new(grid.bottommost_line(), grid.last_column()),
            (None, false) => Point::new(grid.topmost_line(), Column(0)),
        };
        let direction = if upward { Direction::Left } else { Direction::Right };
        let side = if upward { Side::Right } else { Side::Left };
        if let Some(found) = term.search_next(regex, origin, direction, side, None) {
            self.current = Some(found);
        }
        self.recount(term);
    }

    pub fn visible<T>(&mut self, term: &Term<T>) -> Vec<Match> {
        let Some(regex) = self.regex.as_mut() else { return Vec::new() };
        let offset = term.grid().display_offset() as i32;
        let top = Point::new(Line(-offset), Column(0));
        let bottom = Point::new(Line(term.screen_lines() as i32 - 1 - offset), term.grid().last_column());
        RegexIter::new(top, bottom, Direction::Right, term, regex).take(2000).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::Processor;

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

    fn terminal(text: &str) -> Term<VoidListener> {
        let mut term = Term::new(Config::default(), &Size(20, 6), VoidListener);
        let mut processor: Processor = Processor::new();
        processor.advance(&mut term, text.as_bytes());
        term
    }

    #[test]
    fn escapes_regex_syntax() {
        assert_eq!(escape("a.b*(c)"), "a\\.b\\*\\(c\\)");
        assert_eq!(escape("plain"), "plain");
    }

    #[test]
    fn counts_matches_and_starts_at_the_bottom() {
        let term = terminal("foo one\r\nbar\r\nFoo two\r\nfoo.three");
        let mut search = Search::new();
        search.set_query(&term, "foo".into());
        assert_eq!(search.total, 3);
        assert_eq!(search.index, 3);
        assert_eq!(search.current.as_ref().map(|found| found.start().line), Some(Line(3)));
    }

    #[test]
    fn stepping_moves_up_and_down_with_wraparound() {
        let term = terminal("foo one\r\nbar\r\nfoo two\r\nfoo three");
        let mut search = Search::new();
        search.set_query(&term, "foo".into());
        search.step(&term, true);
        assert_eq!(search.index, 2);
        search.step(&term, true);
        assert_eq!(search.index, 1);
        search.step(&term, false);
        assert_eq!(search.index, 2);
    }

    #[test]
    fn uppercase_queries_are_case_sensitive_and_dots_are_literal() {
        let term = terminal("foo one\r\nFoo two\r\nfooXthree\r\nfoo.three");
        let mut search = Search::new();
        search.set_query(&term, "Foo".into());
        assert_eq!(search.total, 1);
        search.set_query(&term, "foo.".into());
        assert_eq!(search.total, 1);
    }

    #[test]
    fn huge_match_counts_still_start_at_the_bottom() {
        let mut term = Term::new(Config::default(), &Size(20, 1200), VoidListener);
        let mut processor: Processor = Processor::new();
        processor.advance(&mut term, "a a a a a a a a a a\r\n".repeat(1199).as_bytes());
        processor.advance(&mut term, b"a last");
        let mut search = Search::new();
        search.set_query(&term, "last".into());
        assert_eq!(search.count_label(), "1/1");
        search.set_query(&term, "a".into());
        assert_eq!(search.current.as_ref().map(|found| found.start().line), Some(Line(1199)));
        assert_eq!(search.count_label(), "9999+/9999+");
    }

    #[test]
    fn empty_queries_find_nothing() {
        let term = terminal("anything");
        let mut search = Search::new();
        search.set_query(&term, String::new());
        assert_eq!((search.total, search.index), (0, 0));
        assert!(search.visible(&term).is_empty());
    }
}
