use std::collections::BTreeMap;

use serde_json::Value;
use winit::keyboard::NamedKey;

use crate::i18n::Language;
use crate::input::{Action, Chord, KeyName};
use crate::layout::Direction;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Send(Vec<u8>),
    Shell(Vec<u8>),
    App(Action),
    Snippet(String),
}

const MODIFIER_ORDER: [&str; 4] = ["ctrl", "opt", "shift", "cmd"];

fn modifier(token: &str) -> Option<&'static str> {
    Some(match token {
        "cmd" | "command" | "super" | "win" => "cmd",
        "opt" | "option" | "alt" => "opt",
        "ctrl" | "control" => "ctrl",
        "shift" => "shift",
        _ => return None,
    })
}

fn compose(modifiers: &[&str], key: &str) -> String {
    let mut parts: Vec<&str> = MODIFIER_ORDER.iter().copied().filter(|name| modifiers.contains(name)).collect();
    parts.push(key);
    parts.join("+")
}

pub fn normalize(chord: &str) -> String {
    let mut text: String = chord.to_lowercase().chars().filter(|character| !character.is_whitespace()).collect();
    if text == "+" {
        return text;
    }
    let mut key = String::new();
    if text.ends_with("++") {
        key.push('+');
        text.truncate(text.len() - 2);
    }
    let mut parts: Vec<&str> = text.split('+').filter(|part| !part.is_empty()).collect();
    if key.is_empty() {
        key = parts.pop().unwrap_or_default().to_string();
    }
    let modifiers: Vec<&str> = parts.iter().filter_map(|part| modifier(part)).collect();
    compose(&modifiers, &key)
}

pub fn validated(chord: &str) -> Option<String> {
    let mut text: String = chord.to_lowercase().chars().filter(|character| !character.is_whitespace()).collect();
    if text == "+" {
        return Some(text);
    }
    if text.ends_with("++") {
        text.truncate(text.len() - 2);
        text.push_str("+plus");
    }
    let mut parts: Vec<&str> = text.split('+').collect();
    let key = parts.pop()?;
    if key.is_empty() || !parts.iter().all(|part| modifier(part).is_some()) {
        return None;
    }
    Some(normalize(chord))
}

pub fn chord_of(key: &KeyName, chord: Chord) -> Option<String> {
    let name = match key {
        KeyName::Char(text) if text == " " => "space".to_string(),
        KeyName::Char(text) => text.to_lowercase(),
        KeyName::Named(named) => named_key(named)?.to_string(),
    };
    let mut modifiers = Vec::new();
    if chord.ctrl {
        modifiers.push("ctrl");
    }
    if chord.alt {
        modifiers.push("opt");
    }
    if chord.shift {
        modifiers.push("shift");
    }
    if chord.primary {
        modifiers.push("cmd");
    }
    Some(compose(&modifiers, &name))
}

fn named_key(named: &NamedKey) -> Option<&'static str> {
    Some(match named {
        NamedKey::ArrowLeft => "left",
        NamedKey::ArrowRight => "right",
        NamedKey::ArrowUp => "up",
        NamedKey::ArrowDown => "down",
        NamedKey::Backspace => "backspace",
        NamedKey::Delete => "delete",
        NamedKey::Enter => "return",
        NamedKey::Tab => "tab",
        NamedKey::Escape => "escape",
        NamedKey::Space => "space",
        NamedKey::PageUp => "pageup",
        NamedKey::PageDown => "pagedown",
        NamedKey::Home => "home",
        NamedKey::End => "end",
        NamedKey::Insert => "insert",
        NamedKey::F1 => "f1",
        NamedKey::F2 => "f2",
        NamedKey::F3 => "f3",
        NamedKey::F4 => "f4",
        NamedKey::F5 => "f5",
        NamedKey::F6 => "f6",
        NamedKey::F7 => "f7",
        NamedKey::F8 => "f8",
        NamedKey::F9 => "f9",
        NamedKey::F10 => "f10",
        NamedKey::F11 => "f11",
        NamedKey::F12 => "f12",
        _ => return None,
    })
}

pub fn modifiers_of(chord: &str) -> &str {
    if let Some(body) = chord.strip_suffix("++") {
        return body;
    }
    chord.rsplit_once('+').map_or("", |(body, _)| body)
}

pub fn held_modifiers(chord: Chord) -> String {
    chord_of(&KeyName::Char("x".to_string()), chord).map(|text| modifiers_of(&text).to_string()).unwrap_or_default()
}

pub fn unescape(text: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '\\' {
            let mut buffer = [0u8; 4];
            bytes.extend_from_slice(character.encode_utf8(&mut buffer).as_bytes());
            continue;
        }
        match characters.next() {
            Some('e') => bytes.push(0x1b),
            Some('n') => bytes.push(0x0a),
            Some('r') => bytes.push(0x0d),
            Some('t') => bytes.push(0x09),
            Some('\\') => bytes.push(0x5c),
            Some('x') => {
                let digits: String = characters.clone().take(2).collect();
                if let (2, Ok(value)) = (digits.len(), u8::from_str_radix(&digits, 16)) {
                    bytes.push(value);
                    characters.next();
                    characters.next();
                }
            }
            Some(other) => {
                let mut buffer = [0u8; 4];
                bytes.extend_from_slice(other.encode_utf8(&mut buffer).as_bytes());
            }
            None => {}
        }
    }
    bytes
}

const DIRECTIONS: [(Direction, &str); 4] =
    [(Direction::Left, "left"), (Direction::Right, "right"), (Direction::Up, "up"), (Direction::Down, "down")];

const SIMPLE_ACTIONS: [(&str, Action); 50] = [
    ("copy", Action::Copy),
    ("copy_or_interrupt", Action::CopyOrInterrupt),
    ("paste", Action::Paste),
    ("select_all", Action::SelectAll),
    ("clear", Action::Clear),
    ("find", Action::Find),
    ("find_next", Action::FindNext),
    ("find_previous", Action::FindPrevious),
    ("quick_select", Action::QuickSelect),
    ("new_tab", Action::NewTab),
    ("new_window", Action::NewWindow),
    ("close_pane", Action::ClosePane),
    ("close_tab", Action::CloseTab),
    ("reopen_tab", Action::ReopenTab),
    ("split_right", Action::SplitRight),
    ("split_down", Action::SplitDown),
    ("focus_next_pane", Action::NextPane),
    ("focus_previous_pane", Action::PreviousPane),
    ("next_tab", Action::NextTab),
    ("previous_tab", Action::PreviousTab),
    ("font_bigger", Action::FontBigger),
    ("font_smaller", Action::FontSmaller),
    ("font_reset", Action::FontReset),
    ("open_config", Action::Settings),
    ("reload_config", Action::ReloadConfig),
    ("toggle_fullscreen", Action::ToggleFullscreen),
    ("previous_prompt", Action::PreviousPrompt),
    ("next_prompt", Action::NextPrompt),
    ("copy_last_output", Action::CopyLastOutput),
    ("open_last_output", Action::OpenLastOutput),
    ("command_palette", Action::CommandPalette),
    ("rename_tab", Action::RenameTab),
    ("zoom_pane", Action::ZoomPane),
    ("equalize_panes", Action::EqualizePanes),
    ("toggle_quick_terminal", Action::ToggleQuickTerminal),
    ("toggle_broadcast", Action::ToggleBroadcast),
    ("toggle_secure_input", Action::ToggleSecureInput),
    ("rerun_last_command", Action::RerunLastCommand),
    ("copy_last_command", Action::CopyLastCommand),
    ("select_last_output", Action::SelectLastOutput),
    ("import_theme", Action::ImportTheme),
    ("check_for_updates", Action::CheckForUpdates),
    ("new_ssh_tab", Action::NewSshTab),
    ("about", Action::About),
    ("toggle_tab_position", Action::ToggleTabPosition),
    ("quit", Action::Quit),
    ("scroll_page_up", Action::ScrollPageUp),
    ("scroll_page_down", Action::ScrollPageDown),
    ("scroll_top", Action::ScrollTop),
    ("scroll_bottom", Action::ScrollBottom),
];

pub fn action_named(name: &str) -> Option<Action> {
    if let Some((_, action)) = SIMPLE_ACTIONS.iter().find(|(known, _)| *known == name) {
        return Some(action.clone());
    }
    if let Some(number) = name.strip_prefix("tab_").and_then(|digit| digit.parse::<usize>().ok()).filter(|n| (1..=9).contains(n)) {
        return Some(Action::SelectTab(number));
    }
    for (direction, word) in DIRECTIONS {
        if name.strip_prefix("focus_pane_") == Some(word) {
            return Some(Action::FocusPane(direction));
        }
        if name.strip_prefix("resize_pane_") == Some(word) {
            return Some(Action::ResizePane(direction));
        }
        if name.strip_prefix("swap_pane_") == Some(word) {
            return Some(Action::SwapPane(direction));
        }
    }
    None
}

pub fn action_name(action: &Action) -> Option<String> {
    if let Some((name, _)) = SIMPLE_ACTIONS.iter().find(|(_, known)| known == action) {
        return Some(name.to_string());
    }
    let word = |direction: Direction| DIRECTIONS.iter().find(|(known, _)| *known == direction).map(|(_, word)| *word);
    match action {
        Action::SelectTab(number) => Some(format!("tab_{number}")),
        Action::FocusPane(direction) => Some(format!("focus_pane_{}", word(*direction)?)),
        Action::ResizePane(direction) => Some(format!("resize_pane_{}", word(*direction)?)),
        Action::SwapPane(direction) => Some(format!("swap_pane_{}", word(*direction)?)),
        _ => None,
    }
}

pub fn parse_action(text: &str) -> Option<KeyAction> {
    if let Some(rest) = text.strip_prefix("send:") {
        return Some(KeyAction::Send(unescape(rest)));
    }
    if let Some(rest) = text.strip_prefix("shell:") {
        return Some(KeyAction::Shell(unescape(rest)));
    }
    if let Some(name) = text.strip_prefix("snippet:").filter(|name| !name.is_empty()) {
        return Some(KeyAction::Snippet(name.to_string()));
    }
    action_named(text).map(KeyAction::App)
}

const MAC_DEFAULTS: &[(&str, &str)] = &[
    ("cmd+left", "send:\\x01"),
    ("cmd+right", "send:\\x05"),
    ("cmd+backspace", "send:\\x15"),
    ("cmd+delete", "send:\\x0b"),
    ("cmd+shift+left", "send:\\e[32~"),
    ("cmd+shift+right", "send:\\e[25~"),
    ("opt+left", "send:\\eb"),
    ("opt+right", "send:\\ef"),
    ("opt+backspace", "send:\\e\\x7f"),
    ("opt+delete", "send:\\ed"),
    ("opt+shift+left", "send:\\e[29~"),
    ("opt+shift+right", "send:\\e[31~"),
    ("shift+left", "send:\\e[1;2D"),
    ("shift+right", "send:\\e[1;2C"),
    ("cmd+x", "shell:\\x18\\x17"),
    ("cmd+z", "shell:\\x1f"),
    ("cmd+shift+z", "shell:\\eZ"),
    ("cmd+c", "copy"),
    ("cmd+v", "paste"),
    ("cmd+a", "select_all"),
    ("cmd+k", "clear"),
    ("cmd+f", "find"),
    ("cmd+g", "find_next"),
    ("cmd+shift+g", "find_previous"),
    ("cmd+shift+space", "quick_select"),
    ("cmd+t", "new_tab"),
    ("cmd+n", "new_window"),
    ("cmd+w", "close_pane"),
    ("cmd+shift+w", "close_tab"),
    ("cmd+shift+t", "reopen_tab"),
    ("cmd+d", "split_right"),
    ("cmd+shift+d", "split_down"),
    ("cmd+]", "focus_next_pane"),
    ("cmd+[", "focus_previous_pane"),
    ("cmd+shift+]", "next_tab"),
    ("cmd+shift+[", "previous_tab"),
    ("cmd+1", "tab_1"),
    ("cmd+2", "tab_2"),
    ("cmd+3", "tab_3"),
    ("cmd+4", "tab_4"),
    ("cmd+5", "tab_5"),
    ("cmd+6", "tab_6"),
    ("cmd+7", "tab_7"),
    ("cmd+8", "tab_8"),
    ("cmd+9", "tab_9"),
    ("cmd+=", "font_bigger"),
    ("cmd++", "font_bigger"),
    ("shift+cmd+=", "font_bigger"),
    ("cmd+-", "font_smaller"),
    ("cmd+0", "font_reset"),
    ("cmd+,", "open_config"),
    ("cmd+shift+,", "reload_config"),
    ("ctrl+cmd+f", "toggle_fullscreen"),
    ("cmd+up", "previous_prompt"),
    ("cmd+down", "next_prompt"),
    ("cmd+shift+c", "copy_last_output"),
    ("cmd+shift+p", "command_palette"),
    ("cmd+shift+r", "rename_tab"),
    ("cmd+shift+return", "zoom_pane"),
    ("ctrl+cmd+left", "resize_pane_left"),
    ("ctrl+cmd+right", "resize_pane_right"),
    ("ctrl+cmd+up", "resize_pane_up"),
    ("ctrl+cmd+down", "resize_pane_down"),
    ("opt+cmd+left", "focus_pane_left"),
    ("opt+cmd+right", "focus_pane_right"),
    ("opt+cmd+up", "focus_pane_up"),
    ("opt+cmd+down", "focus_pane_down"),
    ("ctrl+opt+cmd+left", "swap_pane_left"),
    ("ctrl+opt+cmd+right", "swap_pane_right"),
    ("ctrl+opt+cmd+up", "swap_pane_up"),
    ("ctrl+opt+cmd+down", "swap_pane_down"),
    ("ctrl+cmd+=", "equalize_panes"),
    ("opt+cmd+i", "toggle_broadcast"),
    ("cmd+shift+e", "rerun_last_command"),
    ("cmd+q", "quit"),
    ("shift+pageup", "scroll_page_up"),
    ("shift+pagedown", "scroll_page_down"),
    ("shift+home", "scroll_top"),
    ("shift+end", "scroll_bottom"),
];

const PC_DEFAULTS: &[(&str, &str)] = &[
    ("ctrl+left", "send:\\eb"),
    ("ctrl+right", "send:\\ef"),
    ("ctrl+backspace", "send:\\x17"),
    ("ctrl+delete", "send:\\ed"),
    ("ctrl+shift+x", "shell:\\x18\\x17"),
    ("ctrl+shift+z", "shell:\\x1f"),
    ("ctrl+shift+c", "copy"),
    ("ctrl+c", "copy_or_interrupt"),
    ("ctrl+shift+v", "paste"),
    ("shift+insert", "paste"),
    ("ctrl+shift+a", "select_all"),
    ("ctrl+shift+k", "clear"),
    ("ctrl+shift+f", "find"),
    ("f3", "find_next"),
    ("shift+f3", "find_previous"),
    ("ctrl+shift+space", "quick_select"),
    ("ctrl+shift+t", "new_tab"),
    ("ctrl+shift+n", "new_window"),
    ("ctrl+shift+w", "close_pane"),
    ("ctrl+shift+d", "split_right"),
    ("ctrl+opt+shift+d", "split_down"),
    ("ctrl+tab", "next_tab"),
    ("ctrl+shift+tab", "previous_tab"),
    ("opt+1", "tab_1"),
    ("opt+2", "tab_2"),
    ("opt+3", "tab_3"),
    ("opt+4", "tab_4"),
    ("opt+5", "tab_5"),
    ("opt+6", "tab_6"),
    ("opt+7", "tab_7"),
    ("opt+8", "tab_8"),
    ("opt+9", "tab_9"),
    ("ctrl+=", "font_bigger"),
    ("ctrl++", "font_bigger"),
    ("ctrl+shift+=", "font_bigger"),
    ("ctrl+-", "font_smaller"),
    ("ctrl+0", "font_reset"),
    ("ctrl+,", "open_config"),
    ("ctrl+shift+,", "reload_config"),
    ("f11", "toggle_fullscreen"),
    ("ctrl+shift+up", "previous_prompt"),
    ("ctrl+shift+down", "next_prompt"),
    ("ctrl+opt+shift+c", "copy_last_output"),
    ("ctrl+shift+p", "command_palette"),
    ("ctrl+shift+r", "rename_tab"),
    ("ctrl+shift+return", "zoom_pane"),
    ("ctrl+opt+shift+left", "resize_pane_left"),
    ("ctrl+opt+shift+right", "resize_pane_right"),
    ("ctrl+opt+shift+up", "resize_pane_up"),
    ("ctrl+opt+shift+down", "resize_pane_down"),
    ("ctrl+opt+left", "focus_pane_left"),
    ("ctrl+opt+right", "focus_pane_right"),
    ("ctrl+opt+up", "focus_pane_up"),
    ("ctrl+opt+down", "focus_pane_down"),
    ("ctrl+opt+=", "equalize_panes"),
    ("ctrl+opt+i", "toggle_broadcast"),
    ("ctrl+shift+e", "rerun_last_command"),
    ("ctrl+shift+q", "quit"),
    ("shift+pageup", "scroll_page_up"),
    ("shift+pagedown", "scroll_page_down"),
    ("shift+home", "scroll_top"),
    ("shift+end", "scroll_bottom"),
];

pub const WORD_EDITING_KEYS: &[&str] = &["ctrl+left", "ctrl+right", "ctrl+delete"];
pub const FULL_SCREEN_PROGRAM_KEYS: &[&str] = &["ctrl+left", "ctrl+right", "ctrl+delete", "f3", "shift+f3"];

pub fn defaults() -> Vec<(String, String)> {
    let mut list: Vec<(String, String)> = if cfg!(target_os = "macos") { MAC_DEFAULTS } else { PC_DEFAULTS }
        .iter()
        .map(|(chord, text)| (normalize(chord), text.to_string()))
        .collect();
    if cfg!(windows) {
        list.push(("ctrl+v".to_string(), "paste".to_string()));
    }
    list
}

pub fn label(chord: &str) -> String {
    let (body, key) = if chord == "+" {
        ("", "+")
    } else if let Some(body) = chord.strip_suffix("++") {
        (body, "+")
    } else {
        chord.rsplit_once('+').unwrap_or(("", chord))
    };
    let mac = cfg!(target_os = "macos");
    let mut text = String::new();
    for token in body.split('+').filter(|token| !token.is_empty()) {
        text.push_str(match (token, mac) {
            ("ctrl", true) => "⌃",
            ("opt", true) => "⌥",
            ("shift", true) => "⇧",
            ("cmd", true) => "⌘",
            ("ctrl", false) => "Ctrl+",
            ("opt", false) => "Alt+",
            ("shift", false) => "Shift+",
            _ => "Super+",
        });
    }
    let key = match key {
        "left" => "←".to_string(),
        "right" => "→".to_string(),
        "up" => "↑".to_string(),
        "down" => "↓".to_string(),
        "backspace" => if mac { "⌫" } else { "Backspace" }.to_string(),
        "delete" => if mac { "⌦" } else { "Delete" }.to_string(),
        "return" => if mac { "↩" } else { "Enter" }.to_string(),
        "tab" => if mac { "⇥" } else { "Tab" }.to_string(),
        "escape" => if mac { "⎋" } else { "Esc" }.to_string(),
        "space" => if mac { "␣" } else { "Space" }.to_string(),
        "pageup" => "PageUp".to_string(),
        "pagedown" => "PageDown".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "insert" => "Insert".to_string(),
        other => other.to_uppercase(),
    };
    text.push_str(&key);
    text
}

const NOT_TEXT: &str = "\u{0}";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    Combination(String),
    NotText(String),
    Unknown(String, String),
}

impl Problem {
    pub fn message(&self, language: Language) -> String {
        match self {
            Problem::Combination(chord) => language.tr_with("Shortcut {chord}: unrecognized combination.", &[("chord", chord)]),
            Problem::NotText(chord) => language.tr_with("Shortcut {chord}: the value must be text.", &[("chord", chord)]),
            Problem::Unknown(chord, text) => {
                language.tr_with("Shortcut {chord}: unknown action \"{text}\".", &[("chord", chord), ("text", text)])
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Keymap {
    bindings: BTreeMap<String, (String, KeyAction)>,
}

impl Keymap {
    pub fn new(overrides: &[(String, String)]) -> (Self, Vec<Problem>) {
        let mut keymap = Self::default();
        for (chord, text) in defaults() {
            keymap.set(&chord, &text);
        }
        let mut problems = Vec::new();
        for (chord, text) in overrides {
            let Some(normalized) = validated(chord) else {
                problems.push(Problem::Combination(chord.clone()));
                continue;
            };
            if text == NOT_TEXT {
                problems.push(Problem::NotText(chord.clone()));
            } else if text == "none" {
                keymap.bindings.remove(&normalized);
            } else if !keymap.set(&normalized, text) {
                problems.push(Problem::Unknown(chord.clone(), text.clone()));
            }
        }
        (keymap, problems)
    }

    pub fn from_json(keys: Option<&Value>) -> (Self, Vec<Problem>) {
        let overrides: Vec<(String, String)> = keys
            .and_then(Value::as_object)
            .map(|map| map.iter().map(|(chord, value)| (chord.clone(), value.as_str().unwrap_or(NOT_TEXT).to_string())).collect())
            .unwrap_or_default();
        Self::new(&overrides)
    }

    pub fn all(&self) -> serde_json::Map<String, Value> {
        self.bindings.iter().map(|(chord, (text, _))| (chord.clone(), Value::String(text.clone()))).collect()
    }

    fn set(&mut self, chord: &str, text: &str) -> bool {
        let Some(action) = parse_action(text) else { return false };
        self.bindings.insert(normalize(chord), (text.to_string(), action));
        true
    }

    pub fn lookup(&self, chord: &str, keys_of_the_program: &[&str]) -> Option<&KeyAction> {
        let (text, action) = self.bindings.get(chord)?;
        let is_default = || defaults().iter().any(|(default, bound)| default == chord && bound == text);
        (!keys_of_the_program.contains(&chord) || !is_default()).then_some(action)
    }

    pub fn chords_for(&self, text: &str) -> Vec<String> {
        let mut chords: Vec<String> =
            self.bindings.iter().filter(|(_, (bound, _))| bound == text).map(|(chord, _)| chord.clone()).collect();
        chords.sort_by_key(|chord| (chord.len(), chord.clone()));
        chords
    }

    pub fn label_for(&self, action: &Action) -> String {
        action_name(action).and_then(|name| self.chords_for(&name).into_iter().next()).map(|chord| label(&chord)).unwrap_or_default()
    }

    pub fn assign(&mut self, chord: &str, text: &str) -> bool {
        if parse_action(text).is_none() {
            return false;
        }
        let stale: Vec<String> = self.chords_for(text);
        for chord in stale {
            self.bindings.remove(&chord);
        }
        self.set(chord, text)
    }

    pub fn overrides(&self) -> serde_json::Map<String, Value> {
        let defaults = defaults();
        let mut map = serde_json::Map::new();
        for (chord, (text, _)) in &self.bindings {
            if !defaults.iter().any(|(default_chord, default_text)| default_chord == chord && default_text == text) {
                map.insert(chord.clone(), Value::String(text.clone()));
            }
        }
        for (chord, _) in defaults {
            if !self.bindings.contains_key(&chord) {
                map.insert(chord, Value::String("none".to_string()));
            }
        }
        map
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_normalize_like_the_swift_app() {
        assert_eq!(normalize("Cmd + Shift + T"), "shift+cmd+t");
        assert_eq!(normalize("option+command+left"), "opt+cmd+left");
        assert_eq!(normalize("cmd++"), "cmd++");
        assert_eq!(normalize("+"), "+");
        assert_eq!(validated("hyper+k"), None);
        assert_eq!(validated("cmd+"), None);
        assert_eq!(validated("ctrl+cmd+f").as_deref(), Some("ctrl+cmd+f"));
        assert_eq!(validated("cmd++").as_deref(), Some("cmd++"));
    }

    #[test]
    fn actions_parse_from_text() {
        assert_eq!(parse_action("send:\\e[1;2D\\x7f"), Some(KeyAction::Send(b"\x1b[1;2D\x7f".to_vec())));
        assert_eq!(parse_action("shell:\\x18\\x17"), Some(KeyAction::Shell(vec![0x18, 0x17])));
        assert_eq!(parse_action("snippet:Deploy"), Some(KeyAction::Snippet("Deploy".to_string())));
        assert_eq!(parse_action("snippet:"), None);
        assert_eq!(parse_action("tab_9"), Some(KeyAction::App(Action::SelectTab(9))));
        assert_eq!(parse_action("focus_pane_up"), Some(KeyAction::App(Action::FocusPane(Direction::Up))));
        assert_eq!(parse_action("open_config"), Some(KeyAction::App(Action::Settings)));
        assert_eq!(parse_action("make_coffee"), None);
        for (name, action) in SIMPLE_ACTIONS {
            assert_eq!(action_name(&action).as_deref(), Some(name));
        }
        assert_eq!(action_name(&Action::ResizePane(Direction::Left)).as_deref(), Some("resize_pane_left"));
    }

    #[test]
    fn defaults_are_valid_and_overrides_round_trip() {
        for (chord, text) in MAC_DEFAULTS.iter().chain(PC_DEFAULTS) {
            assert!(validated(chord).is_some(), "{chord}");
            assert!(parse_action(text).is_some(), "{text}");
        }
        let (keymap, problems) = Keymap::new(&[]);
        assert!(problems.is_empty());
        assert!(keymap.overrides().is_empty());
        let paste = if cfg!(target_os = "macos") { "cmd+v" } else { "shift+ctrl+v" };
        assert_eq!(keymap.lookup(&normalize(paste), &[]), Some(&KeyAction::App(Action::Paste)));

        let overrides = vec![
            ("ctrl+cmd+t".to_string(), "snippet:Tests".to_string()),
            (paste.to_string(), "none".to_string()),
            ("bogus+x".to_string(), "copy".to_string()),
            ("cmd+j".to_string(), "fly".to_string()),
        ];
        let (keymap, problems) = Keymap::new(&overrides);
        assert_eq!(problems, vec![Problem::Combination("bogus+x".to_string()), Problem::Unknown("cmd+j".to_string(), "fly".to_string())]);
        assert_eq!(problems[1].message(Language::English), "Shortcut cmd+j: unknown action \"fly\".");
        let (_, problems) = Keymap::from_json(Some(&serde_json::json!({"cmd+j": 3})));
        assert_eq!(problems[0].message(Language::Spanish), "Atajo cmd+j: el valor debe ser texto.");
        assert_eq!(keymap.lookup("ctrl+cmd+t", &[]), Some(&KeyAction::Snippet("Tests".to_string())));
        assert_eq!(keymap.lookup(&normalize(paste), &[]), None);
        let saved = keymap.overrides();
        assert_eq!(saved.get("ctrl+cmd+t"), Some(&Value::String("snippet:Tests".to_string())));
        assert_eq!(saved.get(&normalize(paste)), Some(&Value::String("none".to_string())));
        let (reloaded, _) = Keymap::from_json(Some(&Value::Object(saved)));
        assert_eq!(reloaded.lookup("ctrl+cmd+t", &[]), keymap.lookup("ctrl+cmd+t", &[]));
    }

    #[test]
    fn programs_get_their_own_keys_unless_the_user_bound_them() {
        let (keymap, _) = Keymap::new(&[]);
        for chord in FULL_SCREEN_PROGRAM_KEYS {
            assert_eq!(normalize(chord), *chord);
            let by_default = !cfg!(target_os = "macos");
            assert_eq!(keymap.lookup(chord, &[]).is_some(), by_default, "{chord}");
            assert_eq!(keymap.lookup(chord, FULL_SCREEN_PROGRAM_KEYS), None, "{chord}");
        }
        assert!(WORD_EDITING_KEYS.iter().all(|chord| FULL_SCREEN_PROGRAM_KEYS.contains(chord)));
        let (keymap, _) = Keymap::new(&[("ctrl+left".to_string(), "previous_tab".to_string()), ("f3".to_string(), "copy".to_string())]);
        let bound = |chord: &str| keymap.lookup(chord, FULL_SCREEN_PROGRAM_KEYS).cloned();
        assert_eq!(bound("ctrl+left"), Some(KeyAction::App(Action::PreviousTab)));
        assert_eq!(bound("f3"), Some(KeyAction::App(Action::Copy)));
        assert_eq!(bound(&keymap.chords_for("new_tab")[0]), Some(KeyAction::App(Action::NewTab)));
    }

    #[test]
    fn modifiers_are_split_from_the_key() {
        assert_eq!(modifiers_of("shift+cmd+t"), "shift+cmd");
        assert_eq!(modifiers_of("cmd++"), "cmd");
        assert_eq!(modifiers_of("f3"), "");
        assert_eq!(held_modifiers(Chord { primary: true, ..Chord::default() }), "cmd");
        assert_eq!(held_modifiers(Chord { ctrl: true, alt: true, ..Chord::default() }), "ctrl+opt");
    }

    #[test]
    fn assigning_moves_an_action_to_one_chord() {
        let (mut keymap, _) = Keymap::new(&[]);
        assert!(keymap.assign("ctrl+opt+n", "new_tab"));
        assert_eq!(keymap.chords_for("new_tab"), vec!["ctrl+opt+n".to_string()]);
        assert!(!keymap.assign("ctrl+opt+m", "nothing"));
    }

    #[test]
    fn labels_use_platform_symbols() {
        if cfg!(target_os = "macos") {
            assert_eq!(label("shift+cmd+t"), "⇧⌘T");
            assert_eq!(label("ctrl+cmd+left"), "⌃⌘←");
            assert_eq!(label("cmd++"), "⌘+");
        } else {
            assert_eq!(label("ctrl+shift+t"), "Ctrl+Shift+T");
            assert_eq!(label("opt+1"), "Alt+1");
        }
        assert_eq!(
            chord_of(&KeyName::Char("T".to_string()), Chord { primary: true, shift: true, ..Chord::default() }).as_deref(),
            Some("shift+cmd+t")
        );
        assert_eq!(chord_of(&KeyName::Named(NamedKey::Enter), Chord { ctrl: true, ..Chord::default() }).as_deref(), Some("ctrl+return"));
        assert_eq!(chord_of(&KeyName::Named(NamedKey::Shift), Chord::default()), None);
    }
}
