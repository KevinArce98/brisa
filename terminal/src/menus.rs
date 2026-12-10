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

pub fn sections(spanish: bool, secure: bool, broadcast: bool) -> Vec<Section> {
    let mac = cfg!(target_os = "macos");
    let pick = |es: &str, en: &str| if spanish { es.to_string() } else { en.to_string() };
    let action = |name: &str, label: String| Item::Action { name: name.to_string(), label, checked: None };
    let check = |name: &str, label: String, on: bool| Item::Action { name: name.to_string(), label, checked: Some(on) };

    let mut app = vec![
        Item::Native(Native::About, pick("Acerca de Brisa", "About Brisa")),
        Item::Separator,
        action("open_config", pick("Ajustes…", "Settings…")),
        action("reload_config", pick("Recargar ajustes", "Reload Settings")),
        action("check_for_updates", pick("Buscar actualizaciones…", "Check for Updates…")),
    ];
    if mac {
        app.extend([
            check("toggle_secure_input", pick("Entrada de teclado segura", "Secure Keyboard Entry"), secure),
            Item::Separator,
            Item::Native(Native::Services, pick("Servicios", "Services")),
            Item::Separator,
            Item::Native(Native::Hide, pick("Ocultar Brisa", "Hide Brisa")),
            Item::Native(Native::HideOthers, pick("Ocultar otros", "Hide Others")),
            Item::Native(Native::ShowAll, pick("Mostrar todo", "Show All")),
        ]);
    }
    app.extend([Item::Separator, action("quit", pick("Salir de Brisa", "Quit Brisa"))]);

    let shell = vec![
        action("new_tab", pick("Nueva pestaña", "New Tab")),
        action("new_window", pick("Nueva ventana", "New Window")),
        action("new_ssh_tab", pick("Nueva pestaña SSH…", "New SSH Tab…")),
        Item::Separator,
        action("split_right", pick("Dividir a la derecha", "Split Right")),
        action("split_down", pick("Dividir abajo", "Split Down")),
        action("focus_next_pane", pick("Panel siguiente", "Next Pane")),
        action("focus_previous_pane", pick("Panel anterior", "Previous Pane")),
        action("focus_pane_left", pick("Panel de la izquierda", "Pane on the Left")),
        action("focus_pane_right", pick("Panel de la derecha", "Pane on the Right")),
        action("focus_pane_up", pick("Panel de arriba", "Pane Above")),
        action("focus_pane_down", pick("Panel de abajo", "Pane Below")),
        check("toggle_broadcast", pick("Escribir en todos los paneles", "Type in All Panes"), broadcast),
        action("zoom_pane", pick("Maximizar panel", "Zoom Pane")),
        Item::Separator,
        action("rename_tab", pick("Renombrar pestaña…", "Rename Tab…")),
        Item::TabColors(pick("Color de pestaña", "Tab Color")),
        Item::Separator,
        action("close_pane", pick("Cerrar panel", "Close Pane")),
        action("close_tab", pick("Cerrar pestaña", "Close Tab")),
    ];

    let edit = vec![
        action("copy", pick("Copiar", "Copy")),
        action("paste", pick("Pegar", "Paste")),
        action("select_all", pick("Seleccionar todo", "Select All")),
        Item::Separator,
        action("find", pick("Buscar…", "Find…")),
        action("find_next", pick("Buscar siguiente", "Find Next")),
        action("find_previous", pick("Buscar anterior", "Find Previous")),
        Item::Separator,
        action("copy_last_output", pick("Copiar salida del último comando", "Copy Last Command Output")),
        action("select_last_output", pick("Seleccionar salida del último comando", "Select Last Command Output")),
        action("copy_last_command", pick("Copiar último comando", "Copy Last Command")),
        action("rerun_last_command", pick("Repetir último comando", "Run Last Command Again")),
        Item::Separator,
        action("clear", pick("Limpiar", "Clear")),
    ];

    let view = vec![
        action("font_bigger", pick("Aumentar texto", "Make Text Bigger")),
        action("font_smaller", pick("Reducir texto", "Make Text Smaller")),
        action("font_reset", pick("Tamaño original", "Actual Size")),
        Item::Separator,
        action("command_palette", pick("Paleta de comandos", "Command Palette")),
        action("previous_prompt", pick("Ir al comando anterior", "Jump to Previous Command")),
        action("next_prompt", pick("Ir al comando siguiente", "Jump to Next Command")),
        Item::Separator,
        action("import_theme", pick("Importar tema…", "Import Theme…")),
        action("toggle_fullscreen", pick("Pantalla completa", "Toggle Full Screen")),
    ];

    let mut window = vec![
        Item::Native(Native::Minimize, pick("Minimizar", "Minimize")),
        Item::Native(Native::Maximize, if mac { "Zoom".to_string() } else { pick("Maximizar", "Maximize") }),
        Item::Separator,
        action("toggle_quick_terminal", pick("Terminal rápida", "Quick Terminal")),
        Item::Separator,
        action("previous_tab", pick("Pestaña anterior", "Previous Tab")),
        action("next_tab", pick("Pestaña siguiente", "Next Tab")),
        Item::Separator,
    ];
    window.extend((1..=9).map(|number| action(&format!("tab_{number}"), format!("{} {number}", pick("Pestaña", "Tab")))));

    vec![
        Section { title: "Brisa".to_string(), items: app },
        Section { title: "Shell".to_string(), items: shell },
        Section { title: pick("Edición", "Edit"), items: edit },
        Section { title: pick("Vista", "View"), items: view },
        Section { title: pick("Ventana", "Window"), items: window },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_menu_action_is_a_known_action() {
        for spanish in [false, true] {
            for section in sections(spanish, false, false) {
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
        assert_eq!(checked(sections(false, false, true), "toggle_broadcast"), Some(true));
        assert_eq!(checked(sections(false, false, false), "toggle_broadcast"), Some(false));
        assert_eq!(checked(sections(false, true, false), "toggle_secure_input").is_some(), cfg!(target_os = "macos"));
    }
}
