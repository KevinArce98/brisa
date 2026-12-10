#[derive(Clone, Debug, PartialEq)]
pub enum Entry<C> {
    Item { label: String, detail: String, enabled: bool, command: C },
    Swatches { colors: Vec<(crate::config::Rgb, C)>, selected: Option<usize> },
    Submenu { label: String, entries: Vec<Entry<C>> },
    Separator,
}

impl<C> Entry<C> {
    pub fn item(label: impl Into<String>, detail: impl Into<String>, command: C) -> Self {
        Entry::Item { label: label.into(), detail: detail.into(), enabled: true, command }
    }

    pub fn submenu(label: impl Into<String>, entries: Vec<Entry<C>>) -> Self {
        Entry::Submenu { label: label.into(), entries }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        if let Entry::Item { enabled, .. } = &mut self {
            *enabled = !disabled;
        }
        self
    }

    pub fn selectable(&self) -> bool {
        match self {
            Entry::Item { enabled, .. } => *enabled,
            Entry::Swatches { colors, .. } => !colors.is_empty(),
            Entry::Submenu { entries, .. } => entries.iter().any(Entry::selectable),
            Entry::Separator => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupKey {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Escape,
}

#[derive(Debug, PartialEq)]
pub enum PopupOutcome<C> {
    Handled,
    Close,
    Run(C),
}

#[derive(Clone, Debug)]
pub struct Popup<C> {
    pub entries: Vec<Entry<C>>,
    pub x: f32,
    pub y: f32,
    pub hovered: Option<usize>,
    pub swatch: usize,
    pub submenu: Option<(usize, Box<Popup<C>>)>,
    pub for_button: bool,
}

impl<C: Clone> Popup<C> {
    pub fn new(entries: Vec<Entry<C>>, x: f32, y: f32) -> Self {
        let mut entries = entries;
        while matches!(entries.last(), Some(Entry::Separator)) {
            entries.pop();
        }
        Self { entries, x, y, hovered: None, swatch: 0, submenu: None, for_button: false }
    }

    pub fn for_button(mut self) -> Self {
        self.for_button = true;
        self
    }

    fn step(&mut self, forward: bool) {
        let count = self.entries.len();
        if count == 0 {
            return;
        }
        let mut index = self.hovered.unwrap_or(if forward { count - 1 } else { 0 });
        for _ in 0..count {
            index = if forward { (index + 1) % count } else { (index + count - 1) % count };
            if self.entries[index].selectable() {
                self.hovered = Some(index);
                self.swatch = 0;
                self.submenu = None;
                return;
            }
        }
    }

    fn open_submenu(&mut self, index: usize, focus: bool) {
        let Some(Entry::Submenu { entries, .. }) = self.entries.get(index) else { return };
        self.hovered = Some(index);
        if !self.submenu.as_ref().is_some_and(|(open, _)| *open == index) {
            self.submenu = Some((index, Box::new(Popup::new(entries.clone(), 0.0, 0.0))));
        }
        if let Some((_, child)) = self.submenu.as_mut().filter(|(_, child)| focus && child.hovered.is_none()) {
            child.step(true);
        }
    }

    fn focuses_submenu(&self) -> bool {
        self.submenu.as_ref().is_some_and(|(_, child)| child.hovered.is_some())
    }

    fn on_swatches(&self) -> bool {
        matches!(self.hovered.and_then(|index| self.entries.get(index)), Some(Entry::Swatches { .. }))
    }

    pub fn handle(&mut self, key: PopupKey) -> PopupOutcome<C> {
        if let Some((_, child)) = self.submenu.as_mut().filter(|(_, child)| child.hovered.is_some()) {
            let leaves = !child.focuses_submenu() && (key == PopupKey::Escape || (key == PopupKey::Left && !child.on_swatches()));
            if !leaves {
                return child.handle(key);
            }
            self.submenu = None;
            return PopupOutcome::Handled;
        }
        match key {
            PopupKey::Down => self.step(true),
            PopupKey::Up => self.step(false),
            PopupKey::Left | PopupKey::Right => {
                let Some(index) = self.hovered else { return PopupOutcome::Handled };
                match self.entries.get(index) {
                    Some(Entry::Swatches { colors, .. }) => {
                        let count = colors.len();
                        self.swatch = if key == PopupKey::Right { (self.swatch + 1) % count } else { (self.swatch + count - 1) % count };
                    }
                    Some(Entry::Submenu { .. }) if key == PopupKey::Right => self.open_submenu(index, true),
                    _ => {}
                }
            }
            PopupKey::Escape => return PopupOutcome::Close,
            PopupKey::Enter => {
                return match self.hovered {
                    Some(index) if matches!(self.entries.get(index), Some(Entry::Submenu { .. })) => {
                        self.open_submenu(index, true);
                        PopupOutcome::Handled
                    }
                    Some(index) => self.activate(index, self.swatch),
                    None => PopupOutcome::Close,
                };
            }
        }
        PopupOutcome::Handled
    }

    pub fn activate(&self, index: usize, swatch: usize) -> PopupOutcome<C> {
        match self.entries.get(index) {
            Some(Entry::Item { enabled: true, command, .. }) => PopupOutcome::Run(command.clone()),
            Some(Entry::Swatches { colors, .. }) => match colors.get(swatch) {
                Some((_, command)) => PopupOutcome::Run(command.clone()),
                None => PopupOutcome::Handled,
            },
            _ => PopupOutcome::Handled,
        }
    }

    fn level_mut(&mut self, depth: usize) -> Option<&mut Popup<C>> {
        if depth == 0 {
            return Some(self);
        }
        self.submenu.as_mut()?.1.level_mut(depth - 1)
    }

    pub fn point(&mut self, depth: usize, index: usize, swatch: usize) {
        let Some(level) = self.level_mut(depth) else { return };
        let Some(entry) = level.entries.get(index).filter(|entry| entry.selectable()) else { return };
        if matches!(entry, Entry::Submenu { .. }) {
            level.open_submenu(index, false);
            return;
        }
        level.hovered = Some(index);
        level.swatch = swatch;
        level.submenu = None;
    }

    pub fn press(&mut self, depth: usize, index: usize, swatch: usize) -> PopupOutcome<C> {
        let Some(level) = self.level_mut(depth) else { return PopupOutcome::Handled };
        if matches!(level.entries.get(index), Some(Entry::Submenu { .. })) {
            level.open_submenu(index, false);
            return PopupOutcome::Handled;
        }
        level.activate(index, swatch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Rgb;

    fn popup() -> Popup<u8> {
        Popup::new(
            vec![
                Entry::item("Copy", "⌘C", 1).disabled(true),
                Entry::item("Paste", "⌘V", 2),
                Entry::Separator,
                Entry::Swatches { colors: vec![(Rgb::new(1, 0, 0), 3), (Rgb::new(0, 1, 0), 4)], selected: None },
                Entry::Separator,
            ],
            0.0,
            0.0,
        )
    }

    #[test]
    fn trailing_separators_are_dropped() {
        assert_eq!(popup().entries.len(), 4);
    }

    #[test]
    fn arrows_skip_disabled_items_and_separators() {
        let mut popup = popup();
        popup.handle(PopupKey::Down);
        assert_eq!(popup.hovered, Some(1));
        popup.handle(PopupKey::Down);
        assert_eq!(popup.hovered, Some(3));
        popup.handle(PopupKey::Down);
        assert_eq!(popup.hovered, Some(1));
        popup.handle(PopupKey::Up);
        assert_eq!(popup.hovered, Some(3));
    }

    #[test]
    fn enter_runs_the_hovered_item_or_swatch() {
        let mut popup = popup();
        assert_eq!(popup.handle(PopupKey::Enter), PopupOutcome::Close);
        popup.handle(PopupKey::Down);
        assert_eq!(popup.handle(PopupKey::Enter), PopupOutcome::Run(2));
        popup.handle(PopupKey::Down);
        popup.handle(PopupKey::Right);
        assert_eq!(popup.handle(PopupKey::Enter), PopupOutcome::Run(4));
        assert_eq!(popup.activate(0, 0), PopupOutcome::Handled);
        assert_eq!(popup.handle(PopupKey::Escape), PopupOutcome::Close);
    }

    fn menu() -> Popup<u8> {
        Popup::new(
            vec![
                Entry::submenu("Shell", vec![Entry::item("New Tab", "", 1), Entry::item("Close", "", 2).disabled(true)]),
                Entry::submenu("Empty", vec![Entry::item("Nothing", "", 3).disabled(true)]),
                Entry::submenu(
                    "Edit",
                    vec![
                        Entry::item("Copy", "", 4),
                        Entry::Swatches { colors: vec![(Rgb::new(1, 0, 0), 5), (Rgb::new(0, 1, 0), 6)], selected: None },
                    ],
                ),
            ],
            0.0,
            0.0,
        )
    }

    #[test]
    fn keys_open_and_leave_submenus() {
        let mut popup = menu();
        popup.handle(PopupKey::Down);
        assert_eq!(popup.hovered, Some(0));
        assert!(popup.submenu.is_none());
        popup.handle(PopupKey::Right);
        assert_eq!(popup.submenu.as_ref().map(|(index, child)| (*index, child.hovered)), Some((0, Some(0))));
        assert_eq!(popup.handle(PopupKey::Down), PopupOutcome::Handled);
        assert_eq!(popup.submenu.as_ref().and_then(|(_, child)| child.hovered), Some(0));
        popup.handle(PopupKey::Left);
        assert!(popup.submenu.is_none());
        popup.handle(PopupKey::Down);
        assert_eq!(popup.hovered, Some(2));
        popup.handle(PopupKey::Enter);
        popup.handle(PopupKey::Down);
        popup.handle(PopupKey::Left);
        assert!(popup.submenu.is_some());
        popup.handle(PopupKey::Right);
        assert_eq!(popup.handle(PopupKey::Enter), PopupOutcome::Run(5));
        popup.handle(PopupKey::Escape);
        assert!(popup.submenu.is_none());
        assert_eq!(popup.handle(PopupKey::Escape), PopupOutcome::Close);
    }

    #[test]
    fn pointing_opens_submenus_and_pressing_runs_their_items() {
        let mut popup = menu();
        popup.point(0, 1, 0);
        assert!(popup.submenu.is_none());
        popup.point(0, 0, 0);
        assert_eq!(popup.submenu.as_ref().map(|(index, child)| (*index, child.hovered)), Some((0, None)));
        assert_eq!(popup.handle(PopupKey::Down), PopupOutcome::Handled);
        assert_eq!(popup.hovered, Some(2));
        popup.point(0, 0, 0);
        popup.point(1, 0, 0);
        assert_eq!(popup.submenu.as_ref().and_then(|(_, child)| child.hovered), Some(0));
        assert_eq!(popup.handle(PopupKey::Enter), PopupOutcome::Run(1));
        assert_eq!(popup.press(1, 1, 0), PopupOutcome::Handled);
        assert_eq!(popup.press(1, 0, 0), PopupOutcome::Run(1));
        assert_eq!(popup.press(0, 2, 0), PopupOutcome::Handled);
        assert_eq!(popup.press(1, 1, 1), PopupOutcome::Run(6));
        assert_eq!(popup.press(3, 0, 0), PopupOutcome::Handled);
    }
}
