use global_hotkey::hotkey::{Code, HotKey, Modifiers};

use crate::config::QuickPosition;

pub const ANIMATION_IN: f32 = 0.16;
pub const ANIMATION_OUT: f32 = 0.14;
pub const TOGGLE_FLAG: &str = "--toggle-quick";

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
pub enum Binding {
    #[default]
    App,
    Asking,
    Desktop(Option<String>),
    Command(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

const MODIFIERS: [(&str, &[&str]); 4] = [
    ("ctrl", &["ctrl", "control"]),
    ("opt", &["opt", "option", "alt"]),
    ("shift", &["shift"]),
    ("cmd", &["cmd", "command", "super", "win"]),
];

fn split(text: &str) -> Option<(Vec<String>, String)> {
    let compact: String = text.to_lowercase().chars().filter(|character| !character.is_whitespace()).collect();
    let (body, key) = match compact.strip_suffix("++") {
        Some(body) => (body.to_string(), "+".to_string()),
        None => {
            let (body, key) = compact.rsplit_once('+').unwrap_or(("", compact.as_str()));
            (body.to_string(), key.to_string())
        }
    };
    let tokens = body.split('+').filter(|token| !token.is_empty()).map(str::to_string).collect();
    Some((tokens, key))
}

pub fn normalize(text: &str) -> Option<String> {
    let (tokens, key) = split(text)?;
    if key.is_empty() {
        return None;
    }
    let mut found = Vec::new();
    for token in &tokens {
        let canonical = MODIFIERS.iter().find(|(_, aliases)| aliases.contains(&token.as_str())).map(|(name, _)| *name)?;
        if !found.contains(&canonical) {
            found.push(canonical);
        }
    }
    if found.is_empty() {
        return None;
    }
    let ordered: Vec<&str> = MODIFIERS.iter().map(|(name, _)| *name).filter(|name| found.contains(name)).collect();
    Some(format!("{}+{key}", ordered.join("+")))
}

fn code(key: &str) -> Option<Code> {
    Some(match key {
        "space" => Code::Space,
        "return" | "enter" => Code::Enter,
        "escape" | "esc" => Code::Escape,
        "tab" => Code::Tab,
        "`" => Code::Backquote,
        _ => {
            let mut characters = key.chars();
            let character = characters.next()?;
            if characters.next().is_some() {
                return None;
            }
            match character {
                'a'..='z' => format!("Key{}", character.to_ascii_uppercase()).parse().ok()?,
                '0'..='9' => format!("Digit{character}").parse().ok()?,
                _ => return None,
            }
        }
    })
}

pub fn hotkey(text: &str) -> Option<HotKey> {
    let normalized = normalize(text)?;
    let (body, key) = normalized.rsplit_once('+')?;
    let mut modifiers = Modifiers::empty();
    for token in body.split('+') {
        modifiers |= match token {
            "ctrl" => Modifiers::CONTROL,
            "opt" => Modifiers::ALT,
            "shift" => Modifiers::SHIFT,
            _ => Modifiers::META,
        };
    }
    Some(HotKey::new(Some(modifiers), code(key)?))
}

#[cfg(any(test, all(unix, not(target_os = "macos"))))]
pub fn portal_trigger(text: &str) -> Option<String> {
    let normalized = normalize(text)?;
    let (body, key) = normalized.rsplit_once('+')?;
    let key = match key {
        "space" => "space",
        "return" | "enter" => "Return",
        "escape" | "esc" => "Escape",
        "tab" => "Tab",
        "`" => "grave",
        other if other.len() == 1 && other.chars().all(|character| character.is_ascii_alphanumeric()) => other,
        _ => return None,
    };
    let mut parts: Vec<&str> = body
        .split('+')
        .map(|token| match token {
            "ctrl" => "CTRL",
            "opt" => "ALT",
            "shift" => "SHIFT",
            _ => "LOGO",
        })
        .collect();
    parts.push(key);
    Some(parts.join("+"))
}

#[cfg(any(test, not(target_os = "macos")))]
pub fn toggle_item(token: Option<&str>) -> String {
    match token.filter(|token| !token.is_empty() && !token.contains(char::is_whitespace)) {
        Some(token) => format!("{TOGGLE_FLAG}={token}"),
        None => TOGGLE_FLAG.to_string(),
    }
}

pub fn toggle_request(item: &str) -> Option<Option<String>> {
    let rest = item.strip_prefix(TOGGLE_FLAG)?;
    match rest.strip_prefix('=') {
        Some(token) => Some(Some(token.to_string()).filter(|token| !token.is_empty())),
        None => rest.is_empty().then_some(None),
    }
}

pub fn symbols(text: &str) -> String {
    let Some(normalized) = normalize(text) else { return text.to_string() };
    let Some((body, key)) = normalized.rsplit_once('+') else { return text.to_string() };
    let mac = cfg!(target_os = "macos");
    let mut shown: Vec<String> = body
        .split('+')
        .map(|token| {
            match (token, mac) {
                ("ctrl", true) => "⌃",
                ("opt", true) => "⌥",
                ("shift", true) => "⇧",
                ("cmd", true) => "⌘",
                ("ctrl", false) => "Ctrl+",
                ("opt", false) => "Alt+",
                ("shift", false) => "Shift+",
                _ => "Super+",
            }
            .to_string()
        })
        .collect();
    shown.push(match key {
        "space" => if mac { "␣" } else { "Space" }.to_string(),
        "return" | "enter" => "↩".to_string(),
        "escape" | "esc" => "⎋".to_string(),
        "tab" => "⇥".to_string(),
        other => other.to_uppercase(),
    });
    shown.concat()
}

pub fn frames(area: Frame, position: QuickPosition, size: f32) -> (Frame, Frame) {
    let size = size.clamp(0.2, 1.0) as f64;
    let shown = match position {
        QuickPosition::Top => Frame { height: (area.height * size).round(), ..area },
        QuickPosition::Bottom => {
            let height = (area.height * size).round();
            Frame { y: area.y + area.height - height, height, ..area }
        }
        QuickPosition::Left => Frame { width: (area.width * size).round(), ..area },
        QuickPosition::Right => {
            let width = (area.width * size).round();
            Frame { x: area.x + area.width - width, width, ..area }
        }
    };
    let hidden = match position {
        QuickPosition::Top => Frame { y: shown.y - shown.height, ..shown },
        QuickPosition::Bottom => Frame { y: shown.y + shown.height, ..shown },
        QuickPosition::Left => Frame { x: shown.x - shown.width, ..shown },
        QuickPosition::Right => Frame { x: shown.x + shown.width, ..shown },
    };
    (shown, hidden)
}

pub fn ease(progress: f32, entering: bool) -> f64 {
    let t = progress.clamp(0.0, 1.0) as f64;
    if entering { 1.0 - (1.0 - t).powi(3) } else { t.powi(3) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys_normalize_to_a_canonical_order() {
        assert_eq!(normalize("Opt + Ctrl + Space").as_deref(), Some("ctrl+opt+space"));
        assert_eq!(normalize("cmd+shift++").as_deref(), Some("shift+cmd++"));
        assert_eq!(normalize("command+alt+`").as_deref(), Some("opt+cmd+`"));
        assert_eq!(normalize("space"), None);
        assert_eq!(normalize("hyper+space"), None);
        assert_eq!(normalize("ctrl+"), None);
    }

    #[test]
    fn registerable_keys_become_hotkeys() {
        let expected = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space);
        assert_eq!(hotkey("ctrl+opt+space"), Some(expected));
        assert_eq!(hotkey("cmd+k"), Some(HotKey::new(Some(Modifiers::META), Code::KeyK)));
        assert_eq!(hotkey("ctrl+7"), Some(HotKey::new(Some(Modifiers::CONTROL), Code::Digit7)));
        assert_eq!(hotkey("ctrl+f5"), None);
        assert_eq!(hotkey("ctrl+shift++"), None);
    }

    #[test]
    fn portal_triggers_use_the_xdg_shortcut_names() {
        assert_eq!(portal_trigger("ctrl+opt+space").as_deref(), Some("CTRL+ALT+space"));
        assert_eq!(portal_trigger("shift+cmd+k").as_deref(), Some("SHIFT+LOGO+k"));
        assert_eq!(portal_trigger("ctrl+`").as_deref(), Some("CTRL+grave"));
        assert_eq!(portal_trigger("ctrl+enter").as_deref(), Some("CTRL+Return"));
        assert_eq!(portal_trigger("ctrl+f5"), None);
        assert_eq!(portal_trigger("space"), None);
    }

    #[test]
    fn toggle_items_carry_the_activation_token() {
        assert_eq!(toggle_item(None), "--toggle-quick");
        assert_eq!(toggle_item(Some("abc_1")), "--toggle-quick=abc_1");
        assert_eq!(toggle_item(Some("bad token")), "--toggle-quick");
        assert_eq!(toggle_request("--toggle-quick"), Some(None));
        assert_eq!(toggle_request("--toggle-quick=abc_1"), Some(Some("abc_1".to_string())));
        assert_eq!(toggle_request("--toggle-quick="), Some(None));
        assert_eq!(toggle_request("--toggle-quickly"), None);
        assert_eq!(toggle_request("/home/me/--toggle-quick"), None);
    }

    #[test]
    fn symbols_follow_the_platform() {
        if cfg!(target_os = "macos") {
            assert_eq!(symbols("ctrl+opt+space"), "⌃⌥␣");
            assert_eq!(symbols("cmd+shift+k"), "⇧⌘K");
        } else {
            assert_eq!(symbols("ctrl+opt+space"), "Ctrl+Alt+Space");
        }
    }

    #[test]
    fn frames_slide_from_their_edge() {
        let area = Frame { x: 0.0, y: 25.0, width: 1000.0, height: 800.0 };
        let (shown, hidden) = frames(area, QuickPosition::Top, 0.45);
        assert_eq!(shown, Frame { x: 0.0, y: 25.0, width: 1000.0, height: 360.0 });
        assert_eq!(hidden.y, -335.0);
        let (shown, hidden) = frames(area, QuickPosition::Right, 0.3);
        assert_eq!(shown, Frame { x: 700.0, y: 25.0, width: 300.0, height: 800.0 });
        assert_eq!(hidden.x, 1000.0);
        let (shown, _) = frames(area, QuickPosition::Bottom, 0.5);
        assert_eq!(shown.y, 425.0);
        assert_eq!(ease(0.0, true), 0.0);
        assert_eq!(ease(1.0, false), 1.0);
    }
}
