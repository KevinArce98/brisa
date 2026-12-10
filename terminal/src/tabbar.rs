use crate::layout::Rect;

#[derive(Clone, Debug, PartialEq)]
pub struct TabSlot {
    pub rect: Rect,
    pub close: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TabBar {
    pub rect: Rect,
    pub tabs: Vec<TabSlot>,
    pub new_tab: Rect,
    pub menu: Option<Rect>,
    pub first: usize,
    pub visible: usize,
}

const HIDDEN: f32 = -100_000.0;

fn window_of(count: usize, fits: usize, first: usize) -> (usize, usize) {
    let fits = fits.max(1).min(count.max(1));
    (first.min(count.saturating_sub(fits)), fits)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabHit {
    Tab(usize),
    Close(usize),
    NewTab,
    Menu,
    Empty,
}

pub fn layout(top: f32, width: f32, height: f32, count: usize, scale: f32, first: usize, with_menu: bool) -> TabBar {
    let rect = Rect::new(0.0, top, width, height);
    let inset = (8.0 * scale).round();
    let gap = (4.0 * scale).round();
    let pill = (height - 6.0 * scale).min(26.0 * scale).round();
    let pill_top = top + ((height - pill) / 2.0).round();
    let menu = with_menu.then(|| Rect::new(width - inset - pill, pill_top, pill, pill));
    let new_tab_right = menu.map_or(width - inset, |menu| menu.x - gap);
    let new_tab = Rect::new(new_tab_right - pill, pill_top, pill, pill);
    let available = (new_tab.x - inset * 2.0).max(0.0);
    let minimum = (96.0 * scale).round();
    let fits = (((available + gap) / (minimum + gap)).floor() as usize).max(1);
    let (first, visible) = window_of(count, fits, first);
    let shown = count.min(visible);
    let tab_width = if shown == 0 {
        0.0
    } else {
        ((available - gap * (shown - 1) as f32) / shown as f32).min(240.0 * scale).max(0.0).floor()
    };
    let close_size = (pill * 0.6).round();
    let tabs = (0..count)
        .map(|index| {
            let x = if (first..first + visible).contains(&index) { inset + (index - first) as f32 * (tab_width + gap) } else { HIDDEN };
            let tab = Rect::new(x, pill_top, tab_width, pill);
            let close = Rect::new(
                tab.right() - close_size - (6.0 * scale).round(),
                pill_top + ((pill - close_size) / 2.0).round(),
                close_size,
                close_size,
            );
            TabSlot { rect: tab, close }
        })
        .collect();
    TabBar { rect, tabs, new_tab, menu, first, visible }
}

pub fn sidebar(top: f32, width: f32, height: f32, count: usize, scale: f32, scroll: usize, with_menu: bool) -> TabBar {
    let rect = Rect::new(0.0, top, width, height);
    let inset = (8.0 * scale).round();
    let first_row = (6.0 * scale).round();
    let gap = (2.0 * scale).round();
    let row = (30.0 * scale).round();
    let row_width = (width - (19.0 * scale).round()).max(0.0);
    let close_size = (row * 0.6).round();
    let button = (26.0 * scale).round();
    let room = (height - first_row * 3.0 - button).max(row);
    let fits = (((room + gap) / (row + gap)).floor() as usize).max(1);
    let (first, visible) = window_of(count, fits, scroll);
    let tabs = (0..count)
        .map(|index| {
            let y = if (first..first + visible).contains(&index) { top + first_row + (index - first) as f32 * (row + gap) } else { HIDDEN };
            let tab = Rect::new(inset, y, row_width, row);
            let close = Rect::new(
                tab.right() - close_size - (6.0 * scale).round(),
                tab.y + ((row - close_size) / 2.0).round(),
                close_size,
                close_size,
            );
            TabSlot { rect: tab, close }
        })
        .collect();
    let new_tab = Rect::new(inset, top + height - first_row - button, button, button);
    let menu = with_menu.then(|| Rect::new(new_tab.right() + gap * 2.0, new_tab.y, button, button));
    TabBar { rect, tabs, new_tab, menu, first, visible }
}

pub fn sidebar_handle(bar: &TabBar, scale: f32) -> Rect {
    let width = (6.0 * scale).round();
    Rect::new(bar.rect.right() - width, bar.rect.y, width, bar.rect.height)
}

pub fn hit(bar: &TabBar, x: f32, y: f32) -> Option<TabHit> {
    if !bar.rect.contains(x, y) {
        return None;
    }
    if bar.new_tab.contains(x, y) {
        return Some(TabHit::NewTab);
    }
    if bar.menu.is_some_and(|menu| menu.contains(x, y)) {
        return Some(TabHit::Menu);
    }
    for (index, slot) in bar.tabs.iter().enumerate() {
        if slot.close.contains(x, y) {
            return Some(TabHit::Close(index));
        }
        if slot.rect.contains(x, y) {
            return Some(TabHit::Tab(index));
        }
    }
    Some(TabHit::Empty)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_share_the_width_up_to_a_maximum() {
        let bar = layout(0.0, 1000.0, 34.0, 2, 1.0, 0, false);
        assert_eq!(bar.tabs[0].rect.width, 240.0);
        assert_eq!(bar.tabs[1].rect.x, 252.0);
        assert_eq!(bar.new_tab.x, 966.0);
        let crowded = layout(0.0, 346.0, 34.0, 3, 1.0, 0, false);
        assert_eq!(crowded.tabs[0].rect.width, 96.0);
        assert_eq!(crowded.tabs[2].rect.x, 208.0);
        let overflowing = layout(0.0, 346.0, 34.0, 6, 1.0, 9, false);
        assert_eq!((overflowing.first, overflowing.visible), (3, 3));
        assert!(overflowing.tabs[0].rect.x < 0.0);
        assert_eq!(overflowing.tabs[3].rect.x, 8.0);
        assert_eq!(hit(&overflowing, 20.0, 17.0), Some(TabHit::Tab(3)));
    }

    #[test]
    fn sidebar_stacks_tabs_with_the_new_tab_row_last() {
        let bar = sidebar(28.0, 200.0, 600.0, 2, 1.0, 0, false);
        assert_eq!(bar.tabs[0].rect, Rect::new(8.0, 34.0, 181.0, 30.0));
        assert_eq!(bar.tabs[1].rect.y, 66.0);
        assert_eq!(bar.new_tab, Rect::new(8.0, 596.0, 26.0, 26.0));
        assert_eq!(hit(&bar, 50.0, 80.0), Some(TabHit::Tab(1)));
        assert_eq!(hit(&bar, 20.0, 610.0), Some(TabHit::NewTab));
        assert_eq!(hit(&bar, 50.0, 400.0), Some(TabHit::Empty));
        assert_eq!(hit(&bar, 250.0, 80.0), None);
        assert_eq!(sidebar_handle(&bar, 1.0), Rect::new(194.0, 28.0, 6.0, 600.0));
    }

    #[test]
    fn renaming_replaces_the_selected_name_first() {
        let mut rename = crate::window::Rename { index: 0, text: "build".to_string(), selected: true };
        rename.type_text("a");
        assert_eq!(rename.text, "a");
        rename.type_text("pi\u{7}");
        assert_eq!(rename.text, "api");
        rename.backspace();
        assert_eq!(rename.text, "ap");
        rename.selected = true;
        rename.backspace();
        assert!(rename.text.is_empty());
        rename.type_text(&"x".repeat(200));
        assert_eq!(rename.text.chars().count(), 120);
    }

    #[test]
    fn hits_distinguish_close_buttons_below_the_title_bar() {
        let bar = layout(28.0, 1000.0, 34.0, 2, 1.0, 0, false);
        assert_eq!(hit(&bar, 20.0, 45.0), Some(TabHit::Tab(0)));
        let close = bar.tabs[1].close;
        assert_eq!(hit(&bar, close.x + 2.0, close.y + 2.0), Some(TabHit::Close(1)));
        assert_eq!(hit(&bar, 975.0, 45.0), Some(TabHit::NewTab));
        assert_eq!(hit(&bar, 700.0, 45.0), Some(TabHit::Empty));
        assert_eq!(hit(&bar, 20.0, 10.0), None);
    }

    #[test]
    fn the_menu_button_sits_after_the_new_tab_button() {
        let bar = layout(0.0, 1000.0, 34.0, 2, 1.0, 0, true);
        assert_eq!(bar.menu, Some(Rect::new(966.0, 4.0, 26.0, 26.0)));
        assert_eq!(bar.new_tab.x, 936.0);
        assert_eq!(hit(&bar, 975.0, 17.0), Some(TabHit::Menu));
        assert_eq!(hit(&bar, 945.0, 17.0), Some(TabHit::NewTab));
        assert!(bar.tabs[1].rect.right() <= bar.new_tab.x - 8.0);
        let side = sidebar(0.0, 200.0, 600.0, 1, 1.0, 0, true);
        assert_eq!(side.menu, Some(Rect::new(38.0, 568.0, 26.0, 26.0)));
        assert_eq!(hit(&side, 50.0, 580.0), Some(TabHit::Menu));
        assert_eq!(layout(0.0, 1000.0, 34.0, 2, 1.0, 0, false).menu, None);
    }
}
