use accesskit::{Action, Live, Node, NodeId, Rect as AccessRect, Role, TreeId, TreeInfo, TreeUpdate};

use crate::layout::{PaneId, Rect};

pub const ROOT: NodeId = NodeId(1);
const TABS: NodeId = NodeId(2);
const ANNOUNCEMENT: NodeId = NodeId(3);
const DIALOG: NodeId = NodeId(4);
const BUTTON_BASE: u64 = 10;
const TAB_BASE: u64 = 100;
const PANE_BASE: u64 = 1_000_000;

pub struct TabEntry {
    pub title: String,
    pub selected: bool,
    pub area: Option<Rect>,
}

pub struct PaneEntry {
    pub id: PaneId,
    pub area: Rect,
    pub text: String,
    pub focused: bool,
}

pub struct DialogEntry {
    pub title: String,
    pub message: String,
    pub buttons: Vec<(String, Option<Rect>)>,
    pub default: usize,
}

pub struct Snapshot {
    pub title: String,
    pub spanish: bool,
    pub tabs: Vec<TabEntry>,
    pub panes: Vec<PaneEntry>,
    pub announcement: String,
    pub dialog: Option<DialogEntry>,
}

pub fn tab_node(index: usize) -> NodeId {
    NodeId(TAB_BASE + index as u64)
}

pub fn pane_node(pane: PaneId) -> NodeId {
    NodeId(PANE_BASE + pane)
}

pub fn button_node(index: usize) -> NodeId {
    NodeId(BUTTON_BASE + index as u64)
}

pub fn button_of(node: NodeId) -> Option<usize> {
    (BUTTON_BASE..TAB_BASE).contains(&node.0).then(|| (node.0 - BUTTON_BASE) as usize)
}

pub fn tab_of(node: NodeId) -> Option<usize> {
    (TAB_BASE..PANE_BASE).contains(&node.0).then(|| (node.0 - TAB_BASE) as usize)
}

pub fn pane_of(node: NodeId) -> Option<PaneId> {
    (node.0 >= PANE_BASE).then(|| node.0 - PANE_BASE)
}

fn bounds(area: Rect) -> AccessRect {
    AccessRect { x0: area.x as f64, y0: area.y as f64, x1: area.right() as f64, y1: area.bottom() as f64 }
}

pub fn last_lines(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(count)..].join("\n")
}

pub fn tree(snapshot: &Snapshot) -> TreeUpdate {
    let mut nodes = Vec::new();
    let mut children = Vec::new();
    let pick = |es: &str, en: &str| if snapshot.spanish { es.to_string() } else { en.to_string() };
    if !snapshot.tabs.is_empty() {
        let mut tab_ids = Vec::new();
        for (index, tab) in snapshot.tabs.iter().enumerate() {
            let mut node = Node::new(Role::Tab);
            node.set_label(tab.title.clone());
            node.set_selected(tab.selected);
            node.add_action(Action::Click);
            node.add_action(Action::Focus);
            if let Some(area) = tab.area {
                node.set_bounds(bounds(area));
            }
            tab_ids.push(tab_node(index));
            nodes.push((tab_node(index), node));
        }
        let mut list = Node::new(Role::TabList);
        list.set_label(pick("Pestañas", "Tabs"));
        list.set_children(tab_ids);
        nodes.push((TABS, list));
        children.push(TABS);
    }
    let mut focus = ROOT;
    for pane in &snapshot.panes {
        let mut node = Node::new(Role::Terminal);
        node.set_label("Terminal".to_string());
        node.set_value(pane.text.clone());
        node.set_bounds(bounds(pane.area));
        node.add_action(Action::Focus);
        if pane.focused {
            focus = pane_node(pane.id);
        }
        children.push(pane_node(pane.id));
        nodes.push((pane_node(pane.id), node));
    }
    if let Some(dialog) = &snapshot.dialog {
        let mut button_ids = Vec::new();
        for (index, (label, area)) in dialog.buttons.iter().enumerate().take((TAB_BASE - BUTTON_BASE) as usize) {
            let mut node = Node::new(Role::Button);
            node.set_label(label.clone());
            node.add_action(Action::Click);
            node.add_action(Action::Focus);
            if let Some(area) = area {
                node.set_bounds(bounds(*area));
            }
            button_ids.push(button_node(index));
            nodes.push((button_node(index), node));
        }
        let mut node = Node::new(Role::AlertDialog);
        node.set_label(dialog.title.clone());
        node.set_description(dialog.message.clone());
        node.set_modal();
        node.set_children(button_ids.clone());
        nodes.push((DIALOG, node));
        children.push(DIALOG);
        focus = button_ids.get(dialog.default).or(button_ids.first()).copied().unwrap_or(DIALOG);
    }
    let mut announcement = Node::new(Role::Status);
    announcement.set_live(Live::Polite);
    announcement.set_value(snapshot.announcement.clone());
    nodes.push((ANNOUNCEMENT, announcement));
    children.push(ANNOUNCEMENT);
    let mut root = Node::new(Role::Window);
    root.set_label(snapshot.title.clone());
    root.set_children(children);
    nodes.insert(0, (ROOT, root));
    TreeUpdate { nodes, tree: Some(TreeInfo::new(ROOT)), tree_id: TreeId::ROOT, focus }
}

pub fn announcement(spanish: bool, status: i32, failed: bool, last_line: Option<&str>) -> String {
    let head = match (spanish, failed) {
        (true, false) => "Comando terminado".to_string(),
        (true, true) => format!("Comando falló, código {status}"),
        (false, false) => "Command finished".to_string(),
        (false, true) => format!("Command failed, code {status}"),
    };
    match last_line.map(str::trim).filter(|line| !line.is_empty()) {
        Some(line) => format!("{head}. {line}"),
        None => head,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_lists_tabs_panes_and_the_live_region() {
        let snapshot = Snapshot {
            title: "Brisa".to_string(),
            spanish: false,
            tabs: vec![
                TabEntry { title: "one".to_string(), selected: true, area: Some(Rect::new(0.0, 0.0, 10.0, 10.0)) },
                TabEntry { title: "two".to_string(), selected: false, area: None },
            ],
            panes: vec![PaneEntry { id: 7, area: Rect::new(0.0, 10.0, 100.0, 50.0), text: "$ ls".to_string(), focused: true }],
            announcement: String::new(),
            dialog: None,
        };
        let update = tree(&snapshot);
        assert_eq!(update.focus, pane_node(7));
        assert_eq!(update.nodes[0].0, ROOT);
        assert_eq!(update.nodes.len(), 6);
        let snapshot = Snapshot {
            dialog: Some(DialogEntry {
                title: "Paste?".to_string(),
                message: "sudo rm".to_string(),
                buttons: vec![("Cancel".to_string(), None), ("Paste".to_string(), Some(Rect::new(0.0, 0.0, 10.0, 10.0)))],
                default: 1,
            }),
            ..snapshot
        };
        let update = tree(&snapshot);
        assert_eq!(update.focus, button_node(1));
        assert_eq!(button_of(button_node(1)), Some(1));
        assert_eq!(tab_of(button_node(1)), None);
        let dialog = update.nodes.iter().find(|(id, _)| *id == DIALOG).map(|(_, node)| node).unwrap();
        assert_eq!(dialog.role(), Role::AlertDialog);
        assert_eq!(dialog.children(), &[button_node(0), button_node(1)]);
        assert_eq!(tab_of(tab_node(1)), Some(1));
        assert_eq!(pane_of(pane_node(7)), Some(7));
        assert_eq!(pane_of(tab_node(1)), None);
    }

    #[test]
    fn announcements_follow_the_swift_wording() {
        assert_eq!(announcement(true, 0, false, Some("  ok ")), "Comando terminado. ok");
        assert_eq!(announcement(false, 2, true, None), "Command failed, code 2");
        assert_eq!(last_lines("a\nb\nc", 2), "b\nc");
    }
}
