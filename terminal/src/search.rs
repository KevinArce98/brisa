use crate::emulator::{Match, Point, Regex, Screen};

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
    regex: Option<Regex>,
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
        self.regex = if self.query.is_empty() { None } else { Regex::new(&escape(&self.query)) };
    }

    pub fn count_label(&self) -> String {
        let shown = |value: usize| if value > COUNT_LIMIT { format!("{COUNT_LIMIT}+") } else { value.to_string() };
        format!("{}/{}", shown(self.index), shown(self.total))
    }

    fn recount(&mut self, term: &Screen) {
        let Some(regex) = self.regex.as_mut() else {
            (self.index, self.total) = (0, 0);
            return;
        };
        let top = Point::new(term.topmost_line(), 0);
        let end = Point::new(term.bottommost_line(), term.last_column());
        let mut count = |until: Point| term.matches(regex, top, until).take(COUNT_LIMIT + 1).count();
        self.total = count(end);
        self.index = self.current.as_ref().map_or(0, |current| count(*current.end()));
    }

    pub fn set_query(&mut self, term: &Screen, query: String) {
        self.query = query;
        self.rebuild();
        self.current = self.regex.as_mut().and_then(|regex| {
            let bottom = term.screen_lines() as i32 - 1 - term.display_offset() as i32;
            term.search(regex, Point::new(bottom, term.last_column()), true)
        });
        self.recount(term);
    }

    pub fn step(&mut self, term: &Screen, upward: bool) {
        let Some(regex) = self.regex.as_mut() else { return };
        let origin = match (&self.current, upward) {
            (Some(current), true) => term.previous_point(*current.start()),
            (Some(current), false) => term.next_point(*current.end()),
            (None, true) => Point::new(term.bottommost_line(), term.last_column()),
            (None, false) => Point::new(term.topmost_line(), 0),
        };
        if let Some(found) = term.search(regex, origin, upward) {
            self.current = Some(found);
        }
        self.recount(term);
    }

    pub fn visible(&mut self, term: &Screen) -> Vec<Match> {
        let Some(regex) = self.regex.as_mut() else { return Vec::new() };
        let offset = term.display_offset() as i32;
        let top = Point::new(-offset, 0);
        let bottom = Point::new(term.screen_lines() as i32 - 1 - offset, term.last_column());
        term.matches(regex, top, bottom).take(2000).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulator::Emulator;

    fn terminal(text: &str) -> Emulator {
        let term = Emulator::headless(20, 6);
        term.feed(text.as_bytes());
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
        let term = term.lock();
        let mut search = Search::new();
        search.set_query(&term, "foo".into());
        assert_eq!(search.total, 3);
        assert_eq!(search.index, 3);
        assert_eq!(search.current.as_ref().map(|found| found.start().line), Some(3));
    }

    #[test]
    fn stepping_moves_up_and_down_with_wraparound() {
        let term = terminal("foo one\r\nbar\r\nfoo two\r\nfoo three");
        let term = term.lock();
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
        let term = term.lock();
        let mut search = Search::new();
        search.set_query(&term, "Foo".into());
        assert_eq!(search.total, 1);
        search.set_query(&term, "foo.".into());
        assert_eq!(search.total, 1);
    }

    #[test]
    fn huge_match_counts_still_start_at_the_bottom() {
        let term = Emulator::headless(20, 1200);
        term.feed("a a a a a a a a a a\r\n".repeat(1199).as_bytes());
        term.feed(b"a last");
        let term = term.lock();
        let mut search = Search::new();
        search.set_query(&term, "last".into());
        assert_eq!(search.count_label(), "1/1");
        search.set_query(&term, "a".into());
        assert_eq!(search.current.as_ref().map(|found| found.start().line), Some(1199));
        assert_eq!(search.count_label(), "9999+/9999+");
    }

    #[test]
    fn empty_queries_find_nothing() {
        let term = terminal("anything");
        let term = term.lock();
        let mut search = Search::new();
        search.set_query(&term, String::new());
        assert_eq!((search.total, search.index), (0, 0));
        assert!(search.visible(&term).is_empty());
    }
}
