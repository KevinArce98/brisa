use muda::accelerator::{Key, KeyAccelerator, Modifiers, NamedKey};
use muda::{AboutMetadata, CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};

use crate::keymap::Keymap;
use crate::window::TAB_COLORS;

pub struct MenuBar {
    _menu: Menu,
    secure: CheckMenuItem,
    broadcast: CheckMenuItem,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuCommand {
    Action(String),
    TabColor(Option<String>),
}

pub fn command(id: &str) -> Option<MenuCommand> {
    if let Some(name) = id.strip_prefix("action:") {
        return Some(MenuCommand::Action(name.to_string()));
    }
    let color = id.strip_prefix("color:")?;
    Some(MenuCommand::TabColor((color != "none").then(|| color.to_string())))
}

fn accelerator(chord: &str) -> Option<KeyAccelerator> {
    let (body, key) = if let Some(body) = chord.strip_suffix("++") { (body, "+") } else { chord.rsplit_once('+').unwrap_or(("", chord)) };
    let mut modifiers = Modifiers::empty();
    for token in body.split('+').filter(|token| !token.is_empty()) {
        modifiers |= match token {
            "ctrl" => Modifiers::CONTROL,
            "opt" => Modifiers::ALT,
            "shift" => Modifiers::SHIFT,
            _ => Modifiers::META,
        };
    }
    let key = match key {
        "left" => Key::Named(NamedKey::ArrowLeft),
        "right" => Key::Named(NamedKey::ArrowRight),
        "up" => Key::Named(NamedKey::ArrowUp),
        "down" => Key::Named(NamedKey::ArrowDown),
        "backspace" => Key::Named(NamedKey::Backspace),
        "delete" => Key::Named(NamedKey::Delete),
        "return" => Key::Named(NamedKey::Enter),
        "tab" => Key::Named(NamedKey::Tab),
        "escape" => Key::Named(NamedKey::Escape),
        "space" => Key::Character(" ".to_string()),
        "pageup" => Key::Named(NamedKey::PageUp),
        "pagedown" => Key::Named(NamedKey::PageDown),
        "home" => Key::Named(NamedKey::Home),
        "end" => Key::Named(NamedKey::End),
        other if other.chars().count() == 1 => Key::Character(other.to_string()),
        _ => return None,
    };
    Some(KeyAccelerator::new(modifiers, key))
}

fn item(keymap: &Keymap, name: &str, label: String) -> MenuItem {
    let item = MenuItem::with_id(format!("action:{name}"), label, true, None);
    let chords = keymap.chords_for(name);
    let chord = chords.iter().find(|chord| !chord.ends_with("++")).or(chords.first());
    if let Some(accelerator) = chord.and_then(|chord| accelerator(chord)) {
        let _ = item.set_key_accelerator(Some(accelerator));
    }
    item
}

fn check(keymap: &Keymap, name: &str, label: String, checked: bool) -> CheckMenuItem {
    let item = CheckMenuItem::with_id(format!("action:{name}"), label, true, checked, None);
    if let Some(accelerator) = keymap.chords_for(name).first().and_then(|chord| accelerator(chord)) {
        let _ = item.set_key_accelerator(Some(accelerator));
    }
    item
}

impl MenuBar {
    pub fn build(keymap: &Keymap, spanish: bool, secure: bool, broadcast: bool) -> Self {
        let pick = |es: &str, en: &str| if spanish { es.to_string() } else { en.to_string() };
        let separator = PredefinedMenuItem::separator;
        let about = PredefinedMenuItem::about(
            Some(&pick("Acerca de Brisa", "About Brisa")),
            Some(AboutMetadata {
                name: Some("Brisa".to_string()),
                version: Some(crate::update::current_version().to_string()),
                copyright: Some("© 2026 Kevin Arias".to_string()),
                credits: Some(crate::update::about_credits(spanish)),
                ..AboutMetadata::default()
            }),
        );
        let secure_item = check(keymap, "toggle_secure_input", pick("Entrada de teclado segura", "Secure Keyboard Entry"), secure);
        let quit = MenuItem::with_id("action:quit", pick("Salir de Brisa", "Quit Brisa"), true, None);
        let app = Submenu::with_items(
            "Brisa",
            true,
            &[
                &about,
                &separator(),
                &item(keymap, "open_config", pick("Ajustes…", "Settings…")),
                &item(keymap, "reload_config", pick("Recargar ajustes", "Reload Settings")),
                &item(keymap, "check_for_updates", pick("Buscar actualizaciones…", "Check for Updates…")),
                &secure_item,
                &separator(),
                &PredefinedMenuItem::services(Some(&pick("Servicios", "Services"))),
                &separator(),
                &PredefinedMenuItem::hide(Some(&pick("Ocultar Brisa", "Hide Brisa"))),
                &PredefinedMenuItem::hide_others(Some(&pick("Ocultar otros", "Hide Others"))),
                &PredefinedMenuItem::show_all(Some(&pick("Mostrar todo", "Show All"))),
                &separator(),
                &quit,
            ],
        )
        .ok();
        let _ = quit.set_key_accelerator(accelerator("cmd+q"));

        let colors = Submenu::with_items(pick("Color de pestaña", "Tab Color"), true, &[]).ok();
        if let Some(colors) = colors.as_ref() {
            let _ = colors.append(&MenuItem::with_id("color:none", pick("Ninguno", "None"), true, None));
            for (id, ..) in TAB_COLORS {
                let label = crate::window::tab_color_name(id, spanish, true);
                let _ = colors.append(&MenuItem::with_id(format!("color:{id}"), label, true, None));
            }
        }
        let broadcast_item = check(keymap, "toggle_broadcast", pick("Escribir en todos los paneles", "Type in All Panes"), broadcast);
        let shell = Submenu::with_items("Shell", true, &[]).ok();
        if let Some(shell) = shell.as_ref() {
            let entries: Vec<Option<(&str, String)>> = vec![
                Some(("new_tab", pick("Nueva pestaña", "New Tab"))),
                Some(("new_window", pick("Nueva ventana", "New Window"))),
                Some(("new_ssh_tab", pick("Nueva pestaña SSH…", "New SSH Tab…"))),
                None,
                Some(("split_right", pick("Dividir a la derecha", "Split Right"))),
                Some(("split_down", pick("Dividir abajo", "Split Down"))),
                Some(("focus_next_pane", pick("Panel siguiente", "Next Pane"))),
                Some(("focus_previous_pane", pick("Panel anterior", "Previous Pane"))),
                Some(("focus_pane_left", pick("Panel de la izquierda", "Pane on the Left"))),
                Some(("focus_pane_right", pick("Panel de la derecha", "Pane on the Right"))),
                Some(("focus_pane_up", pick("Panel de arriba", "Pane Above"))),
                Some(("focus_pane_down", pick("Panel de abajo", "Pane Below"))),
            ];
            for entry in entries {
                match entry {
                    Some((name, label)) => {
                        let _ = shell.append(&item(keymap, name, label));
                    }
                    None => {
                        let _ = shell.append(&separator());
                    }
                }
            }
            let _ = shell.append(&broadcast_item);
            let _ = shell.append(&item(keymap, "zoom_pane", pick("Maximizar panel", "Zoom Pane")));
            let _ = shell.append(&separator());
            let _ = shell.append(&item(keymap, "rename_tab", pick("Renombrar pestaña…", "Rename Tab…")));
            if let Some(colors) = colors.as_ref() {
                let _ = shell.append(colors);
            }
            let _ = shell.append(&separator());
            let _ = shell.append(&item(keymap, "close_pane", pick("Cerrar panel", "Close Pane")));
            let _ = shell.append(&item(keymap, "close_tab", pick("Cerrar pestaña", "Close Tab")));
        }

        let edit = Submenu::with_items(
            pick("Edición", "Edit"),
            true,
            &[
                &item(keymap, "copy", pick("Copiar", "Copy")),
                &item(keymap, "paste", pick("Pegar", "Paste")),
                &item(keymap, "select_all", pick("Seleccionar todo", "Select All")),
                &separator(),
                &item(keymap, "find", pick("Buscar…", "Find…")),
                &item(keymap, "find_next", pick("Buscar siguiente", "Find Next")),
                &item(keymap, "find_previous", pick("Buscar anterior", "Find Previous")),
                &separator(),
                &item(keymap, "copy_last_output", pick("Copiar salida del último comando", "Copy Last Command Output")),
                &item(keymap, "select_last_output", pick("Seleccionar salida del último comando", "Select Last Command Output")),
                &item(keymap, "copy_last_command", pick("Copiar último comando", "Copy Last Command")),
                &item(keymap, "rerun_last_command", pick("Repetir último comando", "Run Last Command Again")),
                &separator(),
                &item(keymap, "clear", pick("Limpiar", "Clear")),
            ],
        )
        .ok();
        let view = Submenu::with_items(
            pick("Vista", "View"),
            true,
            &[
                &item(keymap, "font_bigger", pick("Aumentar texto", "Make Text Bigger")),
                &item(keymap, "font_smaller", pick("Reducir texto", "Make Text Smaller")),
                &item(keymap, "font_reset", pick("Tamaño original", "Actual Size")),
                &separator(),
                &item(keymap, "command_palette", pick("Paleta de comandos", "Command Palette")),
                &item(keymap, "previous_prompt", pick("Ir al comando anterior", "Jump to Previous Command")),
                &item(keymap, "next_prompt", pick("Ir al comando siguiente", "Jump to Next Command")),
                &separator(),
                &item(keymap, "import_theme", pick("Importar tema…", "Import Theme…")),
                &item(keymap, "toggle_fullscreen", pick("Pantalla completa", "Toggle Full Screen")),
            ],
        )
        .ok();
        let window = Submenu::with_items(
            pick("Ventana", "Window"),
            true,
            &[
                &PredefinedMenuItem::minimize(Some(&pick("Minimizar", "Minimize"))),
                &PredefinedMenuItem::maximize(Some("Zoom")),
                &separator(),
                &item(keymap, "toggle_quick_terminal", pick("Terminal rápida", "Quick Terminal")),
                &separator(),
                &item(keymap, "previous_tab", pick("Pestaña anterior", "Previous Tab")),
                &item(keymap, "next_tab", pick("Pestaña siguiente", "Next Tab")),
                &separator(),
            ],
        )
        .ok();
        if let Some(window) = window.as_ref() {
            for number in 1..=9 {
                let _ = window.append(&item(keymap, &format!("tab_{number}"), format!("{} {number}", pick("Pestaña", "Tab"))));
            }
        }
        let menu = Menu::new();
        for submenu in [app, shell, edit, view, window.clone()].into_iter().flatten() {
            let _ = menu.append(&submenu);
        }
        menu.init_for_nsapp();
        if let Some(window) = window.as_ref() {
            window.set_as_windows_menu_for_nsapp();
        }
        Self { _menu: menu, secure: secure_item, broadcast: broadcast_item }
    }

    pub fn set_secure(&self, on: bool) {
        self.secure.set_checked(on);
    }

    pub fn set_broadcast(&self, on: bool) {
        self.broadcast.set_checked(on);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_ids_decode_to_commands() {
        assert_eq!(command("action:new_tab"), Some(MenuCommand::Action("new_tab".to_string())));
        assert_eq!(command("color:ámbar"), Some(MenuCommand::TabColor(Some("ámbar".to_string()))));
        assert_eq!(command("color:none"), Some(MenuCommand::TabColor(None)));
        assert_eq!(command("other"), None);
        assert!(accelerator("shift+cmd+[").is_some());
        assert!(accelerator("ctrl+cmd+left").is_some());
        assert!(accelerator("cmd+f12").is_none());
    }
}
