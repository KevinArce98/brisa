use crate::i18n::Language;

pub const IN_WINDOW: bool = !cfg!(target_os = "macos");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Native {
    About,
    Services,
    Hide,
    HideOthers,
    ShowAll,
    Minimize,
    Maximize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Action { name: String, label: String, checked: Option<bool> },
    TabColors(String),
    Native(Native, String),
    Separator,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: String,
    pub items: Vec<Item>,
}

pub fn sections(language: Language, secure: bool, broadcast: bool) -> Vec<Section> {
    let mac = cfg!(target_os = "macos");
    let tr = |english: &'static str| language.tr(english).to_string();
    let action = |name: &str, label: String| Item::Action { name: name.to_string(), label, checked: None };
    let check = |name: &str, label: String, on: bool| Item::Action { name: name.to_string(), label, checked: Some(on) };

    let mut app = vec![
        Item::Native(Native::About, tr("About Brisa")),
        Item::Separator,
        action("open_config", tr("Settings…")),
        action("reload_config", tr("Reload Settings")),
        action("check_for_updates", tr("Check for Updates…")),
    ];
    if mac {
        app.extend([
            check("toggle_secure_input", tr("Secure Keyboard Entry"), secure),
            Item::Separator,
            Item::Native(Native::Services, tr("Services")),
            Item::Separator,
            Item::Native(Native::Hide, tr("Hide Brisa")),
            Item::Native(Native::HideOthers, tr("Hide Others")),
            Item::Native(Native::ShowAll, tr("Show All")),
        ]);
    }
    app.extend([Item::Separator, action("quit", tr("Quit Brisa"))]);

    let shell = vec![
        action("new_tab", tr("New Tab")),
        action("new_window", tr("New Window")),
        action("new_ssh_tab", tr("New SSH Tab…")),
        Item::Separator,
        action("split_right", tr("Split Right")),
        action("split_down", tr("Split Down")),
        action("focus_next_pane", tr("Next Pane")),
        action("focus_previous_pane", tr("Previous Pane")),
        action("focus_pane_left", tr("Pane on the Left")),
        action("focus_pane_right", tr("Pane on the Right")),
        action("focus_pane_up", tr("Pane Above")),
        action("focus_pane_down", tr("Pane Below")),
        check("toggle_broadcast", tr("Type in All Panes"), broadcast),
        action("zoom_pane", tr("Zoom Pane")),
        action("equalize_panes", tr("Equalize Pane Sizes")),
        Item::Separator,
        action("rename_tab", tr("Rename Tab…")),
        Item::TabColors(tr("Tab Color")),
        Item::Separator,
        action("close_pane", tr("Close Pane")),
        action("close_tab", tr("Close Tab")),
        action("reopen_tab", tr("Reopen Closed Tab")),
    ];

    let edit = vec![
        action("copy", tr("Copy")),
        action("paste", tr("Paste")),
        action("select_all", tr("Select All")),
        Item::Separator,
        action("find", tr("Find…")),
        action("find_next", tr("Find Next")),
        action("find_previous", tr("Find Previous")),
        action("quick_select", tr("Quick Select")),
        Item::Separator,
        action("copy_last_output", tr("Copy Last Command Output")),
        action("select_last_output", tr("Select Last Command Output")),
        action("open_last_output", tr("Open Last Command Output in Editor")),
        action("copy_last_command", tr("Copy Last Command")),
        action("rerun_last_command", tr("Run Last Command Again")),
        Item::Separator,
        action("clear", tr("Clear")),
    ];

    let view = vec![
        action("font_bigger", tr("Make Text Bigger")),
        action("font_smaller", tr("Make Text Smaller")),
        action("font_reset", tr("Actual Size")),
        Item::Separator,
        action("command_palette", tr("Command Palette")),
        action("previous_prompt", tr("Jump to Previous Command")),
        action("next_prompt", tr("Jump to Next Command")),
        Item::Separator,
        action("import_theme", tr("Import Theme…")),
        action("toggle_fullscreen", tr("Toggle Full Screen")),
    ];

    let mut window = vec![
        Item::Native(Native::Minimize, tr("Minimize")),
        Item::Native(Native::Maximize, if mac { tr("Zoom") } else { tr("Maximize") }),
        Item::Separator,
        action("toggle_quick_terminal", tr("Quick Terminal")),
        Item::Separator,
        action("previous_tab", tr("Previous Tab")),
        action("next_tab", tr("Next Tab")),
        Item::Separator,
    ];
    window.extend((1..=9).map(|number| action(&format!("tab_{number}"), format!("{} {number}", tr("Tab")))));

    vec![
        Section { title: "Brisa".to_string(), items: app },
        Section { title: tr("Shell"), items: shell },
        Section { title: tr("Edit"), items: edit },
        Section { title: tr("View"), items: view },
        Section { title: tr("Window"), items: window },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_menu_action_is_a_known_action() {
        for language in Language::ALL {
            for section in sections(language, false, false) {
                assert!(!section.items.is_empty());
                for item in section.items {
                    if let Item::Action { name, .. } = item {
                        assert!(crate::keymap::action_named(&name).is_some(), "unknown action {name}");
                    }
                }
            }
        }
    }

    #[test]
    fn checks_follow_the_current_state() {
        let checked = |sections: Vec<Section>, wanted: &str| {
            sections.into_iter().flat_map(|section| section.items).find_map(|item| match item {
                Item::Action { name, checked, .. } if name == wanted => checked,
                _ => None,
            })
        };
        assert_eq!(checked(sections(Language::English, false, true), "toggle_broadcast"), Some(true));
        assert_eq!(checked(sections(Language::English, false, false), "toggle_broadcast"), Some(false));
        assert_eq!(checked(sections(Language::English, true, false), "toggle_secure_input").is_some(), cfg!(target_os = "macos"));
    }
}
