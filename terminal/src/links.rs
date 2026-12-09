use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Url(String),
    File { path: PathBuf, line: Option<u32>, column: Option<u32> },
    Folder(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub target: Target,
    pub start: usize,
    pub end: usize,
}

const SCHEMES: [&str; 6] = ["https://", "http://", "file://", "ftp://", "ssh://", "mailto:"];

fn is_token_char(character: char) -> bool {
    !character.is_whitespace() && !matches!(character, '"' | '`' | '<' | '>' | '|' | '\u{0}')
}

fn trim_edges(characters: &[char], mut start: usize, mut end: usize) -> (usize, usize) {
    loop {
        let before = (start, end);
        while start < end && matches!(characters[start], '(' | '[' | '{' | '\'' | ',') {
            start += 1;
        }
        while end > start && matches!(characters[end - 1], '.' | ',' | ';' | ':' | '!' | '?' | '\'') {
            end -= 1;
        }
        let text: String = characters[start..end].iter().collect();
        for (open, close) in [('(', ')'), ('[', ']'), ('{', '}')] {
            if end > start && characters[end - 1] == close && text.matches(open).count() < text.matches(close).count() {
                end -= 1;
            }
        }
        if (start, end) == before {
            return (start, end);
        }
    }
}

fn split_position(text: &str) -> (&str, Option<u32>, Option<u32>) {
    let mut numbers = Vec::new();
    let mut rest = text;
    while numbers.len() < 2 {
        let Some((head, tail)) = rest.rsplit_once(':') else { break };
        let Ok(number) = tail.parse::<u32>() else { break };
        if head.is_empty() {
            break;
        }
        numbers.push(number);
        rest = head;
    }
    if let Some((head, tail)) = rest.rsplit_once('(') {
        if let Some(inner) = tail.strip_suffix(')') {
            let mut parts = inner.split(',');
            if let (Some(Ok(line)), column) = (parts.next().map(str::parse::<u32>), parts.next()) {
                if numbers.is_empty() && !head.is_empty() {
                    return (head, Some(line), column.and_then(|column| column.trim().parse().ok()));
                }
            }
        }
    }
    numbers.reverse();
    (rest, numbers.first().copied(), numbers.get(1).copied())
}

fn expand(raw: &str, directory: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    if let Some(rest) = raw.strip_prefix("~/") {
        return home.map(|home| home.join(rest));
    }
    if raw == "~" {
        return home.map(Path::to_path_buf);
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        return Some(path.to_path_buf());
    }
    directory.map(|directory| directory.join(path))
}

fn looks_like_path(text: &str) -> bool {
    text.contains('/') || text.contains('\\') || text.starts_with('~') || text.contains('.')
}

pub fn find(line: &str, column: usize, directory: Option<&Path>, home: Option<&Path>) -> Option<Found> {
    let characters: Vec<char> = line.chars().collect();
    if column >= characters.len() || !is_token_char(characters[column]) {
        return None;
    }
    let mut start = column;
    while start > 0 && is_token_char(characters[start - 1]) {
        start -= 1;
    }
    let mut end = column + 1;
    while end < characters.len() && is_token_char(characters[end]) {
        end += 1;
    }
    let token: String = characters[start..end].iter().collect();
    if let Some(offset) = SCHEMES.iter().filter_map(|scheme| token.find(scheme)).min() {
        let url_start = start + token[..offset].chars().count();
        let (trimmed_start, trimmed_end) = trim_edges(&characters, url_start, end);
        if column >= trimmed_start && column < trimmed_end {
            let url: String = characters[trimmed_start..trimmed_end].iter().collect();
            if SCHEMES.iter().any(|scheme| url.len() > scheme.len() && url.starts_with(scheme)) {
                return Some(Found { target: Target::Url(url), start: trimmed_start, end: trimmed_end });
            }
        }
        return None;
    }
    let (start, end) = trim_edges(&characters, start, end);
    if column < start || column >= end {
        return None;
    }
    let token: String = characters[start..end].iter().collect();
    if !looks_like_path(&token) {
        return None;
    }
    let (raw, line_number, column_number) = split_position(&token);
    let path = expand(raw, directory, home)?;
    let metadata = std::fs::metadata(&path).ok()?;
    let target = if metadata.is_dir() {
        Target::Folder(path)
    } else {
        Target::File { path, line: line_number, column: column_number }
    };
    Some(Found { target, start, end })
}

pub struct GridText {
    pub text: String,
    pub cells: Vec<(i32, usize)>,
}

impl GridText {
    pub fn index_of(&self, line: i32, column: usize) -> Option<usize> {
        let mut best = None;
        for (index, cell) in self.cells.iter().enumerate() {
            if cell.0 == line && cell.1 <= column {
                best = Some(index);
            }
        }
        best.filter(|index| self.cells[*index].0 == line)
    }
}

pub fn grid_text<T>(term: &alacritty_terminal::term::Term<T>, line: i32) -> GridText {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line};
    use alacritty_terminal::term::cell::Flags;

    let grid = term.grid();
    let top = grid.topmost_line().0;
    let bottom = grid.bottommost_line().0;
    let last = grid.last_column();
    let wraps = |row: i32| grid[Line(row)][last].flags.contains(Flags::WRAPLINE);
    let mut first = line.clamp(top, bottom);
    while first > top && wraps(first - 1) {
        first -= 1;
    }
    let mut end = line.clamp(top, bottom);
    while end < bottom && wraps(end) {
        end += 1;
    }
    let mut text = String::new();
    let mut cells = Vec::new();
    for row in first..=end {
        for column in 0..=last.0 {
            let cell = &grid[Line(row)][Column(column)];
            if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            text.push(cell.c);
            cells.push((row, column));
            for extra in cell.zerowidth().into_iter().flatten() {
                text.push(*extra);
                cells.push((row, column));
            }
        }
    }
    GridText { text, cells }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> PathBuf {
        let directory = std::env::temp_dir().join(format!("brisa-links-{}", std::process::id()));
        std::fs::create_dir_all(directory.join("src")).unwrap();
        std::fs::write(directory.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(directory.join("notes.md"), "x").unwrap();
        directory.canonicalize().unwrap()
    }

    #[test]
    fn urls_drop_trailing_punctuation_and_unbalanced_brackets() {
        let line = "see (https://example.com/a_(b)?q=1), then";
        let found = find(line, 10, None, None).unwrap();
        assert_eq!(found.target, Target::Url("https://example.com/a_(b)?q=1".to_string()));
        assert_eq!(&line[found.start..found.end], "https://example.com/a_(b)?q=1");
        assert!(find(line, 0, None, None).is_none());
    }

    #[test]
    fn relative_paths_with_line_and_column_resolve_against_the_folder() {
        let directory = workspace();
        let line = "error: src/main.rs:12:5: expected item";
        let found = find(line, 9, Some(&directory), None).unwrap();
        assert_eq!(found.target, Target::File { path: directory.join("src/main.rs"), line: Some(12), column: Some(5) });
        let found = find("  --> ./notes.md:3", 8, Some(&directory), None).unwrap();
        assert_eq!(found.target, Target::File { path: directory.join("./notes.md"), line: Some(3), column: None });
        let found = find("src/main.rs(7,2)", 3, Some(&directory), None).unwrap();
        assert_eq!(found.target, Target::File { path: directory.join("src/main.rs"), line: Some(7), column: Some(2) });
    }

    #[test]
    fn folders_home_and_missing_files() {
        let directory = workspace();
        let found = find("cd src/ now", 4, Some(&directory), None).unwrap();
        assert_eq!(found.target, Target::Folder(directory.join("src/")));
        let found = find("~/notes.md", 2, None, Some(&directory)).unwrap();
        assert!(matches!(found.target, Target::File { .. }));
        assert!(find("missing/file.txt", 3, Some(&directory), None).is_none());
        assert!(find("hello world", 2, Some(&directory), None).is_none());
    }

    #[test]
    fn wrapped_rows_join_and_wide_characters_map_to_their_cells() {
        use alacritty_terminal::event::VoidListener;
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::term::{Config, Term};
        use alacritty_terminal::vte::ansi::Processor;

        struct Size;
        impl Dimensions for Size {
            fn total_lines(&self) -> usize {
                4
            }
            fn screen_lines(&self) -> usize {
                4
            }
            fn columns(&self) -> usize {
                10
            }
        }
        let mut term = Term::new(Config::default(), &Size, VoidListener);
        let mut processor: Processor = Processor::new();
        processor.advance(&mut term, "漢 see https://x.io/abc".as_bytes());
        let text = grid_text(&term, 1);
        assert!(text.text.starts_with("漢 see https://x.io/abc"), "{:?}", text.text);
        assert_eq!(text.cells[1], (0, 2));
        let index = text.index_of(1, 3).unwrap();
        let found = find(&text.text, index, None, None).unwrap();
        assert_eq!(found.target, Target::Url("https://x.io/abc".to_string()));
        assert_eq!(text.cells[found.start], (0, 7));
        assert_eq!(text.cells[found.end - 1], (2, 2));
    }

    #[test]
    fn quoted_paths_lose_their_quotes() {
        let directory = workspace();
        let found = find("open 'notes.md'.", 7, Some(&directory), None).unwrap();
        assert_eq!(found.target, Target::File { path: directory.join("notes.md"), line: None, column: None });
    }
}
