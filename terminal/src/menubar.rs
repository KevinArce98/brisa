use muda::accelerator::{Key, KeyAccelerator, Modifiers, NamedKey};
use muda::{AboutMetadata, CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};

use crate::i18n::Language;
use crate::keymap::Keymap;
use crate::menus::{self, Item, Native};
use crate::window::TAB_COLORS;

pub struct MenuBar {
    _menu: Menu,
    secure: Option<CheckMenuItem>,
    broadcast: Option<CheckMenuItem>,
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

fn native(native: Native, label: String, language: Language) -> PredefinedMenuItem {
    match native {
        Native::About => PredefinedMenuItem::about(
            Some(&label),
            Some(AboutMetadata {
                name: Some("Brisa".to_string()),
                version: Some(crate::update::current_version().to_string()),
                copyright: Some("© 2026 Kevin Arias".to_string()),
                credits: Some(crate::update::about_credits(language)),
                ..AboutMetadata::default()
            }),
        ),
        Native::Services => PredefinedMenuItem::services(Some(&label)),
        Native::Hide => PredefinedMenuItem::hide(Some(&label)),
        Native::HideOthers => PredefinedMenuItem::hide_others(Some(&label)),
        Native::ShowAll => PredefinedMenuItem::show_all(Some(&label)),
        Native::Minimize => PredefinedMenuItem::minimize(Some(&label)),
        Native::Maximize => PredefinedMenuItem::maximize(Some(&label)),
    }
}

fn tab_colors(label: String, language: Language) -> Option<Submenu> {
    let colors = Submenu::with_items(label, true, &[]).ok()?;
    let none = language.tr("None");
    let _ = colors.append(&MenuItem::with_id("color:none", none, true, None));
    for (id, ..) in TAB_COLORS {
        let label = crate::window::tab_color_name(id, language, true);
        let _ = colors.append(&MenuItem::with_id(format!("color:{id}"), label, true, None));
    }
    Some(colors)
}

impl MenuBar {
    pub fn build(keymap: &Keymap, language: Language, secure: bool, broadcast: bool) -> Self {
        let menu = Menu::new();
        let mut secure_item = None;
        let mut broadcast_item = None;
        let mut window_menu = None;
        for section in menus::sections(language, secure, broadcast) {
            let Ok(submenu) = Submenu::with_items(&section.title, true, &[]) else { continue };
            let lists_windows = section.items.iter().any(|entry| matches!(entry, Item::Native(Native::Minimize, _)));
            for entry in section.items {
                let _ = match entry {
                    Item::Action { name, label, checked: None } => {
                        let entry = item(keymap, &name, label);
                        if name == "quit" {
                            let _ = entry.set_key_accelerator(accelerator("cmd+q"));
                        }
                        submenu.append(&entry)
                    }
                    Item::Action { name, label, checked: Some(on) } => {
                        let entry = check(keymap, &name, label, on);
                        let appended = submenu.append(&entry);
                        match name.as_str() {
                            "toggle_secure_input" => secure_item = Some(entry),
                            "toggle_broadcast" => broadcast_item = Some(entry),
                            _ => {}
                        }
                        appended
                    }
                    Item::TabColors(label) => match tab_colors(label, language) {
                        Some(colors) => submenu.append(&colors),
                        None => Ok(()),
                    },
                    Item::Native(kind, label) => submenu.append(&native(kind, label, language)),
                    Item::Separator => submenu.append(&PredefinedMenuItem::separator()),
                };
            }
            let _ = menu.append(&submenu);
            if lists_windows {
                window_menu = Some(submenu);
            }
        }
        menu.init_for_nsapp();
        if let Some(window) = window_menu.as_ref() {
            window.set_as_windows_menu_for_nsapp();
        }
        Self { _menu: menu, secure: secure_item, broadcast: broadcast_item }
    }

    pub fn set_secure(&self, on: bool) {
        if let Some(item) = self.secure.as_ref() {
            item.set_checked(on);
        }
    }

    pub fn set_broadcast(&self, on: bool) {
        if let Some(item) = self.broadcast.as_ref() {
            item.set_checked(on);
        }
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
