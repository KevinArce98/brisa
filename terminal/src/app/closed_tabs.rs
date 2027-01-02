use super::*;

use crate::layout::Node;
use crate::session::{Restored, SavedText};

const CLOSED_TAB_LIMIT: usize = 10;

// A closed tab, kept in memory only: its folders, text and splits, not its programs.
pub(super) struct ClosedTab {
    window: WindowId,
    index: usize,
    tree: Restored,
    name: Option<String>,
    color: Option<String>,
    profile: Option<String>,
    profile_manual: bool,
}

fn closed_tree(window: &BrisaWindow, node: &Node) -> Option<Restored> {
    match node {
        Node::Leaf(pane) => {
            let pane = window.panes.get(pane)?;
            let text = crate::saved_screen::capture(&pane.session.term.lock(), &pane.shell.blocks);
            Some(Restored::Pane {
                directory: pane.directory.clone(),
                text: text.map(SavedText::Screen),
                scrollback: None,
                font_size: Some(pane.font_size),
            })
        }
        Node::Split { axis, ratio, first, second } => Some(Restored::Split {
            axis: *axis,
            ratio: *ratio,
            first: Box::new(closed_tree(window, first)?),
            second: Box::new(closed_tree(window, second)?),
        }),
    }
}

impl App {
    pub(super) fn remember_closed_tab(&mut self, window_id: WindowId, index: usize) {
        let Some(window) = self.windows.get(&window_id) else { return };
        let Some(tab) = window.tabs.get(index) else { return };
        let Some(tree) = closed_tree(window, &tab.root) else { return };
        self.closed_tabs.push(ClosedTab {
            window: window_id,
            index,
            tree,
            name: tab.name.clone(),
            color: tab.color.clone(),
            profile: tab.profile.clone(),
            profile_manual: tab.profile_manual,
        });
        if self.closed_tabs.len() > CLOSED_TAB_LIMIT {
            self.closed_tabs.remove(0);
        }
    }

    // The tab goes back to its place, or to the end of this window if its own is gone.
    pub(super) fn reopen_closed_tab(&mut self, window_id: WindowId) {
        let Some(closed) = self.closed_tabs.pop() else {
            crate::secure::beep();
            return;
        };
        let target = if self.windows.contains_key(&closed.window) { closed.window } else { window_id };
        let language = self.language();
        let Some(root) = self.restore_tree(target, closed.tree, language) else {
            crate::secure::beep();
            return;
        };
        let focused = root.panes()[0];
        let Some(window) = self.windows.get_mut(&target) else { return };
        let mut tab = Tab::with_root(root, focused);
        tab.name = closed.name;
        tab.color = closed.color;
        tab.profile = closed.profile;
        tab.profile_manual = closed.profile_manual;
        let index = if target == closed.window { closed.index.min(window.tabs.len()) } else { window.tabs.len() };
        window.tabs.insert(index, tab);
        if target != window_id {
            window.window.focus_window();
        }
        self.select_tab(target, index);
    }
}
