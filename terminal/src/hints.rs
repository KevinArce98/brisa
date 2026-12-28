use std::net::{Ipv4Addr, Ipv6Addr};

use crate::emulator::{Point, Regex, Screen};

const ALPHABET: &[u8] = b"asdfjklghqweruiopzxcvbnmty";
const LIMIT: usize = 500;
const URL: &str = r#"(?:(?:https?|ftp|file|ssh|git)://|mailto:)[^\s<>"'`]+"#;
const PATH: &str = r#"(?:~|\.{1,2}|[a-z]:)?[\w.@%+~-]*(?:[\\/][\w.@%+~-]+)+[\\/]?(?::\d+){0,2}"#;
const HASH: &str = r"[0-9a-f]{7,}";
const IPV4: &str = r"\d{1,3}(?:\.\d{1,3}){3}(?::\d{1,5})?";
const IPV6: &str = r"[0-9a-f]{0,4}(?::[0-9a-f]{0,4}){2,7}";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub start: Point,
    pub end: Point,
    pub text: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pending,
    Picked(String),
    Missed,
}

pub struct Hints {
    pub hints: Vec<Hint>,
    pub typed: String,
}

fn pattern() -> String {
    [URL, PATH, HASH, IPV4, IPV6].join("|")
}

pub fn labels(count: usize) -> Vec<String> {
    let mut length = 1;
    while ALPHABET.len().pow(length) < count {
        length += 1;
    }
    (0..count)
        .map(|mut index| {
            let mut label = vec![b'a'; length as usize];
            for slot in label.iter_mut().rev() {
                *slot = ALPHABET[index % ALPHABET.len()];
                index /= ALPHABET.len();
            }
            String::from_utf8(label).unwrap_or_default()
        })
        .collect()
}

fn trimmed(text: &str) -> (usize, usize) {
    let characters: Vec<char> = text.chars().collect();
    let mut start = 0;
    let mut end = characters.len();
    loop {
        let before = (start, end);
        while start < end && matches!(characters[start], '(' | '[' | '{' | '\'' | ',') {
            start += 1;
        }
        while end > start && matches!(characters[end - 1], '.' | ',' | ';' | ':' | '!' | '?' | '\'') {
            end -= 1;
        }
        let inner = &characters[start..end];
        for (open, close) in [('(', ')'), ('[', ']'), ('{', '}')] {
            let count = |wanted: char| inner.iter().filter(|character| **character == wanted).count();
            if end > start && characters[end - 1] == close && count(open) < count(close) {
                end -= 1;
            }
        }
        if (start, end) == before {
            return (start, characters.len() - end);
        }
    }
}

fn is_word(character: Option<char>) -> bool {
    character.is_some_and(|character| character.is_alphanumeric() || character == '_')
}

fn accepted(text: &str, before: Option<char>, after: Option<char>) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower.contains("://") || lower.starts_with("mailto:") {
        return text.len() > 8;
    }
    if text.contains('/') || text.contains('\\') {
        return !is_word(before);
    }
    if is_word(before) || is_word(after) {
        return false;
    }
    let hex = text.chars().all(|character| character.is_ascii_hexdigit());
    if hex {
        let digits = text.chars().any(|character| character.is_ascii_digit());
        let letters = text.chars().any(|character| character.is_ascii_alphabetic());
        return text.len() <= 40 && digits && letters;
    }
    let address =
        text.rsplit_once(':').filter(|(_, port)| port.parse::<u16>().is_ok() && text.contains('.')).map_or(text, |(host, _)| host);
    if address.parse::<Ipv4Addr>().is_ok() {
        return true;
    }
    text.parse::<Ipv6Addr>().is_ok() && text.chars().any(|character| character.is_ascii_digit())
}

fn character_before(term: &Screen, point: Point) -> Option<char> {
    if point.column > 0 {
        return Some(term.cell(Point::new(point.line, point.column - 1)).character());
    }
    let previous = point.line - 1;
    (previous >= term.topmost_line() && term.wraps(previous)).then(|| term.cell(Point::new(previous, term.last_column())).character())
}

fn character_after(term: &Screen, point: Point) -> Option<char> {
    if point.column < term.last_column() {
        return Some(term.cell(Point::new(point.line, point.column + 1)).character());
    }
    (point.line < term.bottommost_line() && term.wraps(point.line)).then(|| term.cell(Point::new(point.line + 1, 0)).character())
}

fn step(term: &Screen, mut point: Point, count: usize, forward: bool) -> Point {
    for _ in 0..count {
        point = if forward { term.next_point(point) } else { term.previous_point(point) };
    }
    point
}

pub fn find(term: &Screen) -> Vec<Hint> {
    let Some(mut regex) = Regex::new(&pattern()) else { return Vec::new() };
    let offset = term.display_offset() as i32;
    let top = Point::new(-offset, 0);
    let bottom = Point::new(term.screen_lines() as i32 - 1 - offset, term.last_column());
    let found: Vec<_> = term.matches(&mut regex, top, bottom).take(LIMIT).collect();
    let mut hints: Vec<Hint> = found
        .into_iter()
        .filter_map(|found| {
            let raw = term.text(*found.start(), *found.end());
            let (lead, trail) = trimmed(&raw);
            let count = raw.chars().count();
            if lead + trail >= count {
                return None;
            }
            let start = step(term, *found.start(), lead, true);
            let end = step(term, *found.end(), trail, false);
            let text: String = raw.chars().skip(lead).take(count - lead - trail).collect();
            accepted(&text, character_before(term, start), character_after(term, end)).then(|| Hint {
                start,
                end,
                text,
                label: String::new(),
            })
        })
        .collect();
    let cursor = term.cursor_point();
    hints.sort_by_key(|hint| ((hint.start.line - cursor.line).abs(), std::cmp::Reverse(hint.start.line), hint.start.column));
    let names = labels(hints.len());
    for (hint, label) in hints.iter_mut().zip(names) {
        hint.label = label;
    }
    hints
}

impl Hints {
    pub fn new(term: &Screen) -> Self {
        Self { hints: find(term), typed: String::new() }
    }

    pub fn visible(&self) -> impl Iterator<Item = &Hint> {
        self.hints.iter().filter(|hint| hint.label.starts_with(&self.typed))
    }

    pub fn type_char(&mut self, character: char) -> Outcome {
        let character = character.to_ascii_lowercase();
        if !ALPHABET.contains(&(character as u8)) || !character.is_ascii() {
            return Outcome::Pending;
        }
        self.typed.push(character);
        match self.visible().collect::<Vec<_>>().as_slice() {
            [] => {
                self.typed.pop();
                Outcome::Missed
            }
            [only] if only.label == self.typed => Outcome::Picked(only.text.clone()),
            _ => Outcome::Pending,
        }
    }

    pub fn backspace(&mut self) {
        self.typed.pop();
    }

    pub fn prune(&mut self, term: &Screen) {
        let top = term.topmost_line();
        let bottom = term.bottommost_line();
        let columns = term.columns();
        self.hints.retain(|hint| {
            hint.start.line >= top
                && hint.end.line <= bottom
                && hint.start.column.max(hint.end.column) < columns
                && term.text(hint.start, hint.end) == hint.text
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulator::{Emulator, GridSize};

    fn texts(screen: &str, columns: usize) -> Vec<String> {
        let term = Emulator::headless(columns, 8);
        term.feed(screen.as_bytes());
        let mut found: Vec<String> = find(&term.lock()).into_iter().map(|hint| hint.text).collect();
        found.sort();
        found
    }

    #[test]
    fn hints_outside_a_narrower_pane_are_dropped() {
        let term = Emulator::headless(100, 8);
        term.feed(format!("src/main.rs{}https://example.com/a", " ".repeat(59)).as_bytes());
        let mut hints = Hints::new(&term.lock());
        assert_eq!(hints.hints.len(), 2);
        term.resize(GridSize { columns: 50, lines: 8, cell_width: 10.0, cell_height: 20.0 });
        hints.prune(&term.lock());
        assert!(hints.hints.iter().all(|hint| hint.text == "src/main.rs"), "{:?}", hints.hints);
    }

    #[test]
    fn labels_have_one_length_so_none_is_a_prefix_of_another() {
        assert_eq!(labels(3), ["a", "s", "d"]);
        let many = labels(30);
        assert!(many.iter().all(|label| label.len() == 2));
        assert_eq!(&many[..2], ["aa", "as"]);
        let unique: std::collections::BTreeSet<_> = many.iter().collect();
        assert_eq!(unique.len(), 30);
    }

    #[test]
    fn finds_urls_paths_hashes_and_addresses() {
        let screen = "see (https://example.com/a_(b)?q=1), then\r\n\
                      error at src/main.rs:12:5 and ~/notes.md\r\n\
                      commit 3f2a9c1d merged; 1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b\r\n\
                      host 192.168.1.20:8080 or [fe80::1] not 999.1.1.1";
        assert_eq!(
            texts(screen, 80),
            [
                "192.168.1.20:8080",
                "1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b",
                "3f2a9c1d",
                "fe80::1",
                "https://example.com/a_(b)?q=1",
                "src/main.rs:12:5",
                "~/notes.md",
            ]
        );
    }

    #[test]
    fn plain_words_numbers_and_long_hex_are_ignored() {
        let screen = "deadbeef decade 1234567 12:30:45 crate::emulator x1234abcd sha256 \
                      0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert_eq!(texts(screen, 200), Vec::<String>::new());
    }

    #[test]
    fn wrapped_matches_span_rows_and_the_nearest_get_the_first_labels() {
        let term = Emulator::headless(20, 6);
        term.feed(b"https://example.com/far\r\n\r\nhttps://example.com/a/long/path\r\n$ ");
        let hints = find(&term.lock());
        assert_eq!(hints.len(), 2);
        assert_eq!(hints[0].text, "https://example.com/a/long/path");
        assert_eq!((hints[0].start, hints[0].end), (Point::new(3, 0), Point::new(4, 10)));
        assert_eq!((hints[0].label.as_str(), hints[1].label.as_str()), ("a", "s"));
    }

    #[test]
    fn typing_narrows_and_picks_and_changed_text_drops_hints() {
        let term = Emulator::headless(80, 6);
        let screen: String = (0..30).map(|index| format!("/tmp/f{index} ")).collect();
        term.feed(screen.as_bytes());
        let mut hints = Hints::new(&term.lock());
        assert_eq!(hints.hints.len(), 30);
        let target = hints.hints[27].clone();
        let mut letters = target.label.chars();
        assert_eq!(hints.type_char('!'), Outcome::Pending);
        assert_eq!(hints.type_char(letters.next().unwrap().to_ascii_uppercase()), Outcome::Pending);
        assert!(hints.visible().count() < 30);
        assert_eq!(hints.type_char(letters.next().unwrap()), Outcome::Picked(target.text.clone()));
        hints.backspace();
        hints.backspace();
        assert_eq!(hints.type_char('m'), Outcome::Missed);
        assert_eq!(hints.typed, "");

        term.feed(b"\x1b[H\x1b[2K");
        hints.prune(&term.lock());
        assert!(hints.hints.len() < 30 && !hints.hints.is_empty());
        assert!(hints.hints.iter().all(|hint| hint.start.line > 0));
    }
}
