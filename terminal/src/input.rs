use winit::event::{ElementState, KeyEvent, Modifiers};
use winit::keyboard::{Key, ModifiersKeyState, NamedKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;

use crate::config::OptionAsMeta;
use crate::emulator::Mode;
use crate::layout::Direction;
use crate::menu::MenuKey;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Copy,
    CopyOrInterrupt,
    Paste,
    SelectAll,
    Clear,
    NewWindow,
    NewTab,
    SplitRight,
    SplitDown,
    ClosePane,
    CloseTab,
    NextPane,
    PreviousPane,
    NextTab,
    PreviousTab,
    SelectTab(usize),
    FocusPane(Direction),
    ResizePane(Direction),
    ZoomPane,
    ToggleBroadcast,
    CommandPalette,
    Find,
    FindNext,
    FindPrevious,
    CheckForUpdates,
    Quit,
    FontBigger,
    FontSmaller,
    FontReset,
    ScrollPageUp,
    ScrollPageDown,
    ScrollTop,
    ScrollBottom,
    PreviousPrompt,
    NextPrompt,
    CopyLastOutput,
    RerunLastCommand,
    Settings,
    RenameTab,
    ToggleQuickTerminal,
    ToggleTabPosition,
    ReloadConfig,
    ToggleFullscreen,
    ToggleSecureInput,
    CopyLastCommand,
    SelectLastOutput,
    ImportTheme,
    NewSshTab,
    About,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chord {
    pub primary: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Chord {
    pub fn from_modifiers(modifiers: &Modifiers) -> Self {
        let state = modifiers.state();
        Self {
            primary: state.super_key(),
            ctrl: state.control_key(),
            alt: state.alt_key(),
            shift: state.shift_key(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyName {
    Char(String),
    Named(NamedKey),
}

pub fn key_name(event: &KeyEvent) -> Option<KeyName> {
    match event.key_without_modifiers() {
        Key::Character(text) => Some(KeyName::Char(text.to_lowercase())),
        Key::Named(named) => Some(KeyName::Named(named)),
        _ => None,
    }
}

pub fn text_of(event: &KeyEvent) -> Option<String> {
    event
        .text
        .as_deref()
        .filter(|text| !text.is_empty() && text.chars().all(|character| !character.is_control()))
        .map(str::to_string)
}

pub fn palette_key(event: &KeyEvent, chord: Chord) -> Option<crate::palette::Key> {
    use crate::palette::Key as PaletteKey;
    if event.state != ElementState::Pressed || chord.primary || chord.alt {
        return None;
    }
    if chord.ctrl {
        return match event.key_without_modifiers() {
            Key::Character(text) if text.as_str() == "n" => Some(PaletteKey::Down),
            Key::Character(text) if text.as_str() == "p" => Some(PaletteKey::Up),
            Key::Character(text) if matches!(text.as_str(), "c" | "g") => Some(PaletteKey::Escape),
            _ => None,
        };
    }
    match &event.logical_key {
        Key::Named(NamedKey::ArrowDown) => Some(PaletteKey::Down),
        Key::Named(NamedKey::ArrowUp) => Some(PaletteKey::Up),
        Key::Named(NamedKey::PageDown) => Some(PaletteKey::PageDown),
        Key::Named(NamedKey::PageUp) => Some(PaletteKey::PageUp),
        Key::Named(NamedKey::Enter) => Some(PaletteKey::Enter),
        Key::Named(NamedKey::Escape) => Some(PaletteKey::Escape),
        Key::Named(NamedKey::Backspace) => Some(PaletteKey::Backspace),
        Key::Named(NamedKey::Space) => Some(PaletteKey::Text(" ".to_string())),
        _ => text_of(event).map(PaletteKey::Text),
    }
}

pub fn menu_key(event: &KeyEvent, chord: Chord) -> Option<MenuKey> {
    if event.state != ElementState::Pressed {
        return None;
    }
    if chord.primary || chord.alt {
        return Some(MenuKey::Forward);
    }
    if chord.ctrl {
        return Some(match event.key_without_modifiers() {
            Key::Character(text) if text.as_str() == "n" => MenuKey::Down,
            Key::Character(text) if text.as_str() == "p" => MenuKey::Up,
            Key::Character(text) if matches!(text.as_str(), "c" | "g") => MenuKey::Escape,
            _ => MenuKey::Forward,
        });
    }
    if let Key::Named(named) = &event.logical_key {
        return Some(match named {
            NamedKey::ArrowDown => MenuKey::Down,
            NamedKey::ArrowUp => MenuKey::Up,
            NamedKey::PageDown => MenuKey::PageDown,
            NamedKey::PageUp => MenuKey::PageUp,
            NamedKey::Tab if chord.shift => MenuKey::ShiftTab,
            NamedKey::Tab => MenuKey::Tab,
            NamedKey::Enter => MenuKey::Enter,
            NamedKey::Escape => MenuKey::Escape,
            NamedKey::Backspace => MenuKey::Backspace,
            NamedKey::Shift | NamedKey::Control | NamedKey::Alt | NamedKey::Super | NamedKey::Meta => return None,
            _ => MenuKey::Forward,
        });
    }
    match event.text.as_deref() {
        Some(text) if !text.is_empty() && text.chars().all(|character| !character.is_control() && character != ' ') => {
            Some(MenuKey::Text(text.to_string()))
        }
        Some(_) => Some(MenuKey::Forward),
        None => None,
    }
}

pub fn alt_is_meta(modifiers: &Modifiers, option_as_meta: OptionAsMeta) -> bool {
    if !modifiers.state().alt_key() {
        return false;
    }
    if !cfg!(target_os = "macos") {
        return true;
    }
    let left = modifiers.lalt_state() == ModifiersKeyState::Pressed;
    let right = modifiers.ralt_state() == ModifiersKeyState::Pressed;
    match option_as_meta {
        OptionAsMeta::Off => false,
        OptionAsMeta::Both => true,
        OptionAsMeta::Left => left || !right,
        OptionAsMeta::Right => right,
    }
}

fn modifier_parameter(chord: Chord, meta: bool) -> u8 {
    1 + chord.shift as u8 + (meta as u8) * 2 + (chord.ctrl as u8) * 4
}

fn cursor_key(letter: char, parameter: u8, mode: Mode) -> Vec<u8> {
    if parameter > 1 {
        format!("\x1b[1;{parameter}{letter}").into_bytes()
    } else if mode.app_cursor {
        format!("\x1bO{letter}").into_bytes()
    } else {
        format!("\x1b[{letter}").into_bytes()
    }
}

fn tilde_key(number: u8, parameter: u8) -> Vec<u8> {
    if parameter > 1 {
        format!("\x1b[{number};{parameter}~").into_bytes()
    } else {
        format!("\x1b[{number}~").into_bytes()
    }
}

fn function_key(letter: char, parameter: u8) -> Vec<u8> {
    if parameter > 1 {
        format!("\x1b[1;{parameter}{letter}").into_bytes()
    } else {
        format!("\x1bO{letter}").into_bytes()
    }
}

pub fn control_code(character: char) -> Option<u8> {
    match character {
        'a'..='z' => Some(character as u8 - b'a' + 1),
        '@' | ' ' | '2' => Some(0),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '-' | '/' | '7' => Some(0x1f),
        '?' | '8' => Some(0x7f),
        _ => None,
    }
}

fn csi_u(code: u32, parameter: u8) -> Vec<u8> {
    if parameter > 1 {
        format!("\x1b[{code};{parameter}u").into_bytes()
    } else {
        format!("\x1b[{code}u").into_bytes()
    }
}

fn kitty_named_key(named: &NamedKey, parameter: u8, ctrl_or_meta: bool) -> Option<Vec<u8>> {
    match named {
        NamedKey::Enter if parameter > 1 => Some(csi_u(13, parameter)),
        NamedKey::Tab if parameter > 1 => Some(csi_u(9, parameter)),
        NamedKey::Backspace if parameter > 1 => Some(csi_u(127, parameter)),
        NamedKey::Escape => Some(csi_u(27, parameter)),
        NamedKey::Space if ctrl_or_meta => Some(csi_u(32, parameter)),
        _ => None,
    }
}

fn kitty_character_key(base: &str, parameter: u8) -> Option<Vec<u8>> {
    let character = base.chars().next()?;
    let unshifted = character.to_lowercase().next().unwrap_or(character);
    Some(csi_u(unshifted as u32, parameter))
}

fn with_meta(meta: bool, mut bytes: Vec<u8>) -> Vec<u8> {
    if meta {
        bytes.insert(0, 0x1b);
    }
    bytes
}

pub fn encode_key(event: &KeyEvent, chord: Chord, meta: bool, mode: Mode) -> Option<Vec<u8>> {
    if event.state != ElementState::Pressed {
        return None;
    }
    if chord.primary {
        return None;
    }
    let parameter = modifier_parameter(chord, meta);
    let kitty = mode.kitty_keys();
    let alt_gr = cfg!(windows) && chord.ctrl && chord.alt;
    if let Key::Named(named) = &event.logical_key {
        if kitty {
            if let Some(bytes) = kitty_named_key(named, parameter, chord.ctrl || meta) {
                return Some(bytes);
            }
        }
        let bytes = match named {
            NamedKey::Enter => Some(with_meta(meta, b"\r".to_vec())),
            NamedKey::Tab if chord.shift => Some(b"\x1b[Z".to_vec()),
            NamedKey::Tab => Some(with_meta(meta, b"\t".to_vec())),
            NamedKey::Backspace if chord.ctrl => Some(with_meta(meta, b"\x08".to_vec())),
            NamedKey::Backspace => Some(with_meta(meta, b"\x7f".to_vec())),
            NamedKey::Escape => Some(with_meta(meta, b"\x1b".to_vec())),
            NamedKey::Space if chord.ctrl => Some(with_meta(meta, b"\0".to_vec())),
            NamedKey::Space => Some(with_meta(meta, b" ".to_vec())),
            NamedKey::ArrowUp => Some(cursor_key('A', parameter, mode)),
            NamedKey::ArrowDown => Some(cursor_key('B', parameter, mode)),
            NamedKey::ArrowRight => Some(cursor_key('C', parameter, mode)),
            NamedKey::ArrowLeft => Some(cursor_key('D', parameter, mode)),
            NamedKey::Home => Some(cursor_key('H', parameter, mode)),
            NamedKey::End => Some(cursor_key('F', parameter, mode)),
            NamedKey::Insert => Some(tilde_key(2, parameter)),
            NamedKey::Delete => Some(tilde_key(3, parameter)),
            NamedKey::PageUp => Some(tilde_key(5, parameter)),
            NamedKey::PageDown => Some(tilde_key(6, parameter)),
            NamedKey::F1 => Some(function_key('P', parameter)),
            NamedKey::F2 => Some(function_key('Q', parameter)),
            NamedKey::F3 => Some(function_key('R', parameter)),
            NamedKey::F4 => Some(function_key('S', parameter)),
            NamedKey::F5 => Some(tilde_key(15, parameter)),
            NamedKey::F6 => Some(tilde_key(17, parameter)),
            NamedKey::F7 => Some(tilde_key(18, parameter)),
            NamedKey::F8 => Some(tilde_key(19, parameter)),
            NamedKey::F9 => Some(tilde_key(20, parameter)),
            NamedKey::F10 => Some(tilde_key(21, parameter)),
            NamedKey::F11 => Some(tilde_key(23, parameter)),
            NamedKey::F12 => Some(tilde_key(24, parameter)),
            _ => None,
        };
        if bytes.is_some() {
            return bytes;
        }
    }

    if kitty && (chord.ctrl || meta) && !alt_gr {
        if let Key::Character(base) = event.key_without_modifiers() {
            return kitty_character_key(&base, parameter);
        }
    }

    if chord.ctrl && !alt_gr {
        if let Key::Character(base) = event.key_without_modifiers() {
            let character = base.chars().next()?.to_ascii_lowercase();
            if let Some(code) = control_code(character) {
                return Some(with_meta(meta, vec![code]));
            }
        }
    }

    if meta && !alt_gr {
        let text = if cfg!(target_os = "macos") {
            match event.key_without_modifiers() {
                Key::Character(base) if chord.shift => base.to_uppercase(),
                Key::Character(base) => base.to_string(),
                _ => return None,
            }
        } else {
            event.text.as_ref()?.to_string()
        };
        return Some(with_meta(true, text.into_bytes()));
    }

    let text = event.text.as_ref()?;
    if text.is_empty() {
        return None;
    }
    Some(text.as_bytes().to_vec())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
}

pub fn mouse_report(
    button: MouseButton,
    pressed: bool,
    motion: bool,
    column: usize,
    line: usize,
    chord: Chord,
    mode: Mode,
) -> Option<Vec<u8>> {
    let mut code: u8 = match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        MouseButton::WheelUp => 64,
        MouseButton::WheelDown => 65,
    };
    if motion {
        code += 32;
    }
    if chord.shift {
        code += 4;
    }
    if chord.alt {
        code += 8;
    }
    if chord.ctrl {
        code += 16;
    }
    if mode.sgr_mouse {
        let suffix = if pressed { 'M' } else { 'm' };
        return Some(format!("\x1b[<{code};{};{}{suffix}", column + 1, line + 1).into_bytes());
    }
    if !pressed {
        code = (code & !0b11) | 3;
    }
    let column = column + 1 + 32;
    let line = line + 1 + 32;
    if mode.utf8_mouse {
        let mut bytes = vec![0x1b, b'[', b'M', 32 + code];
        for value in [column, line] {
            let character = char::from_u32(value as u32).filter(|_| value < 0x800)?;
            bytes.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
        }
        return Some(bytes);
    }
    if column > 255 || line > 255 {
        return None;
    }
    Some(vec![0x1b, b'[', b'M', 32 + code, column as u8, line as u8])
}

pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    if bracketed {
        let cleaned = text.replace('\x1b', "");
        format!("\x1b[200~{cleaned}\x1b[201~").into_bytes()
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_codes_match_xterm() {
        assert_eq!(control_code('c'), Some(3));
        assert_eq!(control_code('['), Some(0x1b));
        assert_eq!(control_code(' '), Some(0));
        assert_eq!(control_code('é'), None);
        assert_eq!(control_code('/'), Some(0x1f));
        assert_eq!(control_code('_'), Some(0x1f));
        assert_eq!(control_code('@'), Some(0));
        assert_eq!(control_code('\\'), Some(0x1c));
        assert_eq!(control_code(']'), Some(0x1d));
        assert_eq!(control_code('^'), Some(0x1e));
        assert_eq!(control_code('?'), Some(0x7f));
    }

    #[test]
    fn utf8_mouse_mode_encodes_large_coordinates_as_characters() {
        let mode = Mode { utf8_mouse: true, ..Mode::default() };
        let near = mouse_report(MouseButton::Left, true, false, 0, 4, Chord::default(), mode).unwrap();
        assert_eq!(near, vec![0x1b, b'[', b'M', 32, 33, 37]);
        let far = mouse_report(MouseButton::Left, true, false, 299, 0, Chord::default(), mode).unwrap();
        assert_eq!(far, [b"\x1b[M ".as_slice(), "\u{14c}!".as_bytes()].concat());
        assert_eq!(mouse_report(MouseButton::Left, true, false, 2015, 0, Chord::default(), mode), None);
        assert_eq!(mouse_report(MouseButton::Left, true, false, 299, 0, Chord::default(), Mode::default()), None);
    }

    #[test]
    fn cursor_keys_follow_application_mode() {
        assert_eq!(cursor_key('A', 1, Mode::default()), b"\x1b[A");
        assert_eq!(cursor_key('A', 1, Mode { app_cursor: true, ..Mode::default() }), b"\x1bOA");
        assert_eq!(cursor_key('D', 5, Mode { app_cursor: true, ..Mode::default() }), b"\x1b[1;5D");
    }

    #[test]
    fn sgr_mouse_reports_one_based_cells() {
        let chord = Chord::default();
        let press = mouse_report(MouseButton::Left, true, false, 0, 4, chord, Mode { sgr_mouse: true, ..Mode::default() });
        assert_eq!(press.unwrap(), b"\x1b[<0;1;5M");
        let release = mouse_report(MouseButton::Left, false, false, 9, 0, chord, Mode { sgr_mouse: true, ..Mode::default() });
        assert_eq!(release.unwrap(), b"\x1b[<0;10;1m");
    }

    #[test]
    fn legacy_mouse_release_uses_button_three() {
        let release = mouse_report(MouseButton::Right, false, false, 0, 0, Chord::default(), Mode::default());
        assert_eq!(release.unwrap(), vec![0x1b, b'[', b'M', 35, 33, 33]);
    }

    #[test]
    fn kitty_mode_reports_modified_enter_tab_and_backspace() {
        let shift = modifier_parameter(Chord { shift: true, ..Chord::default() }, false);
        let ctrl = modifier_parameter(Chord { ctrl: true, ..Chord::default() }, false);
        let alt = modifier_parameter(Chord::default(), true);
        assert_eq!(kitty_named_key(&NamedKey::Enter, shift, false).unwrap(), b"\x1b[13;2u");
        assert_eq!(kitty_named_key(&NamedKey::Enter, ctrl, true).unwrap(), b"\x1b[13;5u");
        assert_eq!(kitty_named_key(&NamedKey::Enter, alt, true).unwrap(), b"\x1b[13;3u");
        assert_eq!(kitty_named_key(&NamedKey::Tab, shift, false).unwrap(), b"\x1b[9;2u");
        assert_eq!(kitty_named_key(&NamedKey::Backspace, ctrl, true).unwrap(), b"\x1b[127;5u");
        assert_eq!(kitty_named_key(&NamedKey::Escape, 1, false).unwrap(), b"\x1b[27u");
        assert_eq!(kitty_named_key(&NamedKey::Space, ctrl, true).unwrap(), b"\x1b[32;5u");
    }

    #[test]
    fn kitty_mode_keeps_plain_keys_in_their_legacy_form() {
        for key in [NamedKey::Enter, NamedKey::Tab, NamedKey::Backspace, NamedKey::Space, NamedKey::ArrowUp] {
            assert_eq!(kitty_named_key(&key, 1, false), None);
        }
        let shift = modifier_parameter(Chord { shift: true, ..Chord::default() }, false);
        assert_eq!(kitty_named_key(&NamedKey::Space, shift, false), None);
    }

    #[test]
    fn kitty_mode_reports_ctrl_and_alt_letters_by_their_unshifted_key() {
        let ctrl = modifier_parameter(Chord { ctrl: true, ..Chord::default() }, false);
        let ctrl_shift = modifier_parameter(Chord { ctrl: true, shift: true, ..Chord::default() }, false);
        let alt = modifier_parameter(Chord::default(), true);
        assert_eq!(kitty_character_key("c", ctrl).unwrap(), b"\x1b[99;5u");
        assert_eq!(kitty_character_key("A", ctrl_shift).unwrap(), b"\x1b[97;6u");
        assert_eq!(kitty_character_key("x", alt).unwrap(), b"\x1b[120;3u");
        assert_eq!(kitty_character_key("", ctrl), None);
    }

    #[test]
    fn bracketed_paste_strips_escapes() {
        assert_eq!(paste_bytes("a\x1bb", true), b"\x1b[200~ab\x1b[201~");
        assert_eq!(paste_bytes("one\r\ntwo\n", false), b"one\rtwo\r");
    }
}
