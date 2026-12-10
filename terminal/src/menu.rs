pub const VISIBLE_ROWS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Directory,
    File,
    Option,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub index: usize,
    pub kind: Kind,
    pub text: String,
    pub detail: String,
}

pub fn decode(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Some(value) = field.get(index + 1..index + 3).and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                decoded.push(value);
                index += 3;
                continue;
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[derive(Debug, PartialEq)]
pub enum Arrival {
    Ignore,
    Cancel,
    Open(Vec<Candidate>),
}

pub fn arrival(awaited: Option<&str>, already_open: bool, token: &str, items: &[String]) -> Arrival {
    if already_open || awaited != Some(token) {
        return Arrival::Ignore;
    }
    let fields: Vec<&str> = items.iter().map(String::as_str).collect();
    let candidates = parse(&fields);
    if candidates.is_empty() { Arrival::Cancel } else { Arrival::Open(candidates) }
}

pub fn parse(items: &[&str]) -> Vec<Candidate> {
    items
        .iter()
        .enumerate()
        .filter_map(|(index, field)| {
            let label = decode(field);
            let mut characters = label.chars();
            let kind = match characters.next()? {
                'd' => Kind::Directory,
                'f' => Kind::File,
                'o' => Kind::Option,
                'c' => Kind::Other,
                _ => return None,
            };
            let body: String = characters.filter(|character| !character.is_control()).collect();
            let (text, detail) = match body.split_once(" -- ") {
                Some((text, detail)) => (text.trim().to_string(), detail.trim().to_string()),
                None => (body, String::new()),
            };
            Some(Candidate { index, kind, text, detail })
        })
        .collect()
}

fn fold(character: char) -> char {
    match character.to_lowercase().next().unwrap_or(character) {
        'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        other => other,
    }
}

pub fn score(query: &str, text: &str) -> Option<i32> {
    let needle: Vec<char> = query.chars().map(fold).collect();
    if needle.is_empty() {
        return Some(0);
    }
    let haystack: Vec<char> = text.chars().map(fold).collect();
    let mut total = 0;
    let mut position = 0;
    let mut previous: Option<usize> = None;
    for wanted in needle {
        let found = (position..haystack.len()).find(|&index| haystack[index] == wanted)?;
        let boundary = found == 0 || matches!(haystack[found - 1], '/' | '_' | '-' | '.' | ' ');
        total += if previous == Some(found.wrapping_sub(1)) {
            3
        } else if boundary {
            2
        } else {
            1
        };
        previous = Some(found);
        position = found + 1;
    }
    if text.chars().map(fold).collect::<String>().starts_with(&query.chars().map(fold).collect::<String>()) {
        total += 5;
    }
    Some(total)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuKey {
    Down,
    Up,
    PageDown,
    PageUp,
    Tab,
    ShiftTab,
    Enter,
    Escape,
    Backspace,
    Text(String),
    Forward,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuOutcome {
    Handled,
    Accept { index: usize, drill: bool },
    Cancel,
    CancelAndForward,
}

impl MenuOutcome {
    pub fn answer(&self) -> Option<String> {
        match self {
            MenuOutcome::Handled => None,
            MenuOutcome::Accept { index, drill } => Some(format!("{}{index}", if *drill { "d" } else { "" })),
            MenuOutcome::Cancel | MenuOutcome::CancelAndForward => Some("x".to_string()),
        }
    }
}

pub struct Menu {
    candidates: Vec<Candidate>,
    pub query: String,
    selection: usize,
    scroll: usize,
}

impl Menu {
    pub fn new(candidates: Vec<Candidate>) -> Self {
        Self { candidates, query: String::new(), selection: 0, scroll: 0 }
    }

    pub fn filtered(&self) -> Vec<&Candidate> {
        if self.query.is_empty() {
            return self.candidates.iter().collect();
        }
        let mut scored: Vec<(&Candidate, i32)> = self
            .candidates
            .iter()
            .filter_map(|candidate| score(&self.query, &candidate.text).map(|value| (candidate, value)))
            .collect();
        scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.index.cmp(&b.0.index)));
        scored.into_iter().map(|(candidate, _)| candidate).collect()
    }

    pub fn visible(&self) -> (Vec<&Candidate>, usize) {
        let filtered = self.filtered();
        let end = (self.scroll + VISIBLE_ROWS).min(filtered.len());
        let rows = filtered[self.scroll.min(end)..end].to_vec();
        (rows, self.selection.saturating_sub(self.scroll))
    }

    pub fn count(&self) -> usize {
        self.filtered().len()
    }

    fn move_selection(&mut self, delta: isize) {
        let count = self.count();
        if count == 0 {
            return;
        }
        self.selection = (self.selection as isize + delta).rem_euclid(count as isize) as usize;
        if self.selection < self.scroll {
            self.scroll = self.selection;
        } else if self.selection >= self.scroll + VISIBLE_ROWS {
            self.scroll = self.selection + 1 - VISIBLE_ROWS;
        }
    }

    pub fn select_visible_row(&mut self, row: usize) -> Option<MenuOutcome> {
        let candidate = self.filtered().get(self.scroll + row).map(|candidate| candidate.index)?;
        Some(MenuOutcome::Accept { index: candidate, drill: false })
    }

    fn selected(&self) -> Option<&Candidate> {
        self.filtered().get(self.selection).copied()
    }

    pub fn handle(&mut self, key: MenuKey) -> MenuOutcome {
        match key {
            MenuKey::Down => self.move_selection(1),
            MenuKey::Up | MenuKey::ShiftTab => self.move_selection(-1),
            MenuKey::PageDown => self.move_selection(VISIBLE_ROWS as isize),
            MenuKey::PageUp => self.move_selection(-(VISIBLE_ROWS as isize)),
            MenuKey::Tab => {
                if let Some(candidate) = self.selected() {
                    return MenuOutcome::Accept { index: candidate.index, drill: candidate.kind == Kind::Directory };
                }
            }
            MenuKey::Enter => {
                if let Some(candidate) = self.selected() {
                    return MenuOutcome::Accept { index: candidate.index, drill: false };
                }
            }
            MenuKey::Escape => return MenuOutcome::Cancel,
            MenuKey::Backspace => {
                if self.query.pop().is_none() {
                    return MenuOutcome::CancelAndForward;
                }
                self.selection = 0;
                self.scroll = 0;
            }
            MenuKey::Text(text) => {
                self.query.push_str(&text);
                self.selection = 0;
                self.scroll = 0;
            }
            MenuKey::Forward => return MenuOutcome::CancelAndForward,
        }
        MenuOutcome::Handled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menus_without_the_awaited_token_are_ignored() {
        let items = vec!["capple".to_string(), "capricot".to_string()];
        assert_eq!(arrival(Some("real0001"), false, "forged00", &items), Arrival::Ignore);
        assert_eq!(arrival(None, false, "forged00", &items), Arrival::Ignore);
        assert_eq!(arrival(Some("real0001"), true, "real0001", &items), Arrival::Ignore);
        assert_eq!(arrival(Some("real0001"), false, "real0001", &["xbad".to_string()]), Arrival::Cancel);
        let Arrival::Open(candidates) = arrival(Some("real0001"), false, "real0001", &items) else { panic!() };
        assert_eq!(candidates.len(), 2);
    }

    fn menu() -> Menu {
        Menu::new(parse(&["dsrc/", "fCargo.toml", "o--verbose -- show more", "fREADME.md", "cbuild"]))
    }

    #[test]
    fn parses_kinds_details_and_escapes() {
        let candidates = parse(&["o--force -- overwrite%3B files", "xbad", "fa%25b"]);
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].kind, Kind::Option);
        assert_eq!(candidates[0].text, "--force");
        assert_eq!(candidates[0].detail, "overwrite; files");
        assert_eq!(candidates[1].index, 2);
        assert_eq!(candidates[1].text, "a%b");
    }

    #[test]
    fn fuzzy_filter_prefers_prefixes_and_folds_accents() {
        assert!(score("cg", "Cargo.toml").is_some());
        assert!(score("zz", "Cargo.toml").is_none());
        assert!(score("cafe", "Café").is_some());
        let mut menu = menu();
        menu.handle(MenuKey::Text("r".into()));
        assert_eq!(menu.filtered()[0].text, "README.md");
    }

    #[test]
    fn tab_drills_into_directories_and_enter_does_not() {
        let mut menu = menu();
        assert_eq!(menu.handle(MenuKey::Tab), MenuOutcome::Accept { index: 0, drill: true });
        assert_eq!(menu.handle(MenuKey::Enter), MenuOutcome::Accept { index: 0, drill: false });
        menu.handle(MenuKey::Down);
        assert_eq!(menu.handle(MenuKey::Tab), MenuOutcome::Accept { index: 1, drill: false });
    }

    #[test]
    fn selection_wraps_and_backspace_on_empty_query_forwards() {
        let mut menu = menu();
        menu.handle(MenuKey::Up);
        assert_eq!(menu.handle(MenuKey::Enter), MenuOutcome::Accept { index: 4, drill: false });
        assert_eq!(menu.handle(MenuKey::Backspace), MenuOutcome::CancelAndForward);
        assert_eq!(MenuOutcome::Cancel.answer().as_deref(), Some("x"));
        assert_eq!(MenuOutcome::Accept { index: 3, drill: true }.answer().as_deref(), Some("d3"));
    }

    #[test]
    fn long_lists_scroll_with_the_selection() {
        let items: Vec<String> = (0..25).map(|index| format!("citem{index}")).collect();
        let refs: Vec<&str> = items.iter().map(String::as_str).collect();
        let mut menu = Menu::new(parse(&refs));
        menu.handle(MenuKey::PageDown);
        menu.handle(MenuKey::Down);
        let (rows, selected) = menu.visible();
        assert_eq!(rows.len(), VISIBLE_ROWS);
        assert_eq!(rows[selected].text, "item11");
    }
}
