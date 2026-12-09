#[derive(Clone, Debug, PartialEq)]
pub enum Entry<C> {
    Item { label: String, detail: String, enabled: bool, command: C },
    Swatches { colors: Vec<(crate::config::Rgb, C)>, selected: Option<usize> },
    Separator,
}

impl<C> Entry<C> {
    pub fn item(label: impl Into<String>, detail: impl Into<String>, command: C) -> Self {
        Entry::Item { label: label.into(), detail: detail.into(), enabled: true, command }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        if let Entry::Item { enabled, .. } = &mut self {
            *enabled = !disabled;
        }
        self
    }

    fn selectable(&self) -> bool {
        match self {
            Entry::Item { enabled, .. } => *enabled,
            Entry::Swatches { colors, .. } => !colors.is_empty(),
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
}

impl<C: Clone> Popup<C> {
    pub fn new(entries: Vec<Entry<C>>, x: f32, y: f32) -> Self {
        let mut entries = entries;
        while matches!(entries.last(), Some(Entry::Separator)) {
            entries.pop();
        }
        Self { entries, x, y, hovered: None, swatch: 0 }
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
                return;
            }
        }
    }

    pub fn handle(&mut self, key: PopupKey) -> PopupOutcome<C> {
        match key {
            PopupKey::Down => self.step(true),
            PopupKey::Up => self.step(false),
            PopupKey::Left | PopupKey::Right => {
                if let Some(Entry::Swatches { colors, .. }) = self.hovered.and_then(|index| self.entries.get(index)) {
                    let count = colors.len();
                    self.swatch = if key == PopupKey::Right { (self.swatch + 1) % count } else { (self.swatch + count - 1) % count };
                }
            }
            PopupKey::Escape => return PopupOutcome::Close,
            PopupKey::Enter => {
                return match self.hovered {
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
}
