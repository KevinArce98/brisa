use winit::event::{ElementState, KeyEvent};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;

use crate::emulator::Mode;
use crate::input::Chord;

const SHIFT: u8 = 1;
const ALT: u8 = 2;
const CTRL: u8 = 4;
const SUPER: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Press,
    Repeat,
    Release,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyInput {
    pub logical: Key,
    pub unmodified: Key,
    pub physical: Option<KeyCode>,
    pub text: Option<String>,
    pub action: Action,
}

impl KeyInput {
    pub fn of(event: &KeyEvent) -> Self {
        let action = match (event.state, event.repeat) {
            (ElementState::Released, _) => Action::Release,
            (ElementState::Pressed, true) => Action::Repeat,
            (ElementState::Pressed, false) => Action::Press,
        };
        let physical = match event.physical_key {
            PhysicalKey::Code(code) => Some(code),
            PhysicalKey::Unidentified(_) => None,
        };
        Self {
            logical: event.logical_key.clone(),
            unmodified: event.key_without_modifiers(),
            physical,
            text: event.text.as_ref().map(|text| text.to_string()),
            action,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Encoded {
    Bytes(Vec<u8>),
    Legacy,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Letter(char),
    Tilde(u32),
    Unicode(u32),
}

fn legacy_form(named: &NamedKey) -> Option<Form> {
    Some(match named {
        NamedKey::ArrowUp => Form::Letter('A'),
        NamedKey::ArrowDown => Form::Letter('B'),
        NamedKey::ArrowRight => Form::Letter('C'),
        NamedKey::ArrowLeft => Form::Letter('D'),
        NamedKey::End => Form::Letter('F'),
        NamedKey::Home => Form::Letter('H'),
        NamedKey::F1 => Form::Letter('P'),
        NamedKey::F2 => Form::Letter('Q'),
        NamedKey::F4 => Form::Letter('S'),
        NamedKey::Insert => Form::Tilde(2),
        NamedKey::Delete => Form::Tilde(3),
        NamedKey::PageUp => Form::Tilde(5),
        NamedKey::PageDown => Form::Tilde(6),
        NamedKey::F3 => Form::Tilde(13),
        NamedKey::F5 => Form::Tilde(15),
        NamedKey::F6 => Form::Tilde(17),
        NamedKey::F7 => Form::Tilde(18),
        NamedKey::F8 => Form::Tilde(19),
        NamedKey::F9 => Form::Tilde(20),
        NamedKey::F10 => Form::Tilde(21),
        NamedKey::F11 => Form::Tilde(23),
        NamedKey::F12 => Form::Tilde(24),
        _ => return None,
    })
}

fn private_key(named: &NamedKey) -> Option<u32> {
    const FUNCTION_KEYS: [NamedKey; 23] = [
        NamedKey::F13,
        NamedKey::F14,
        NamedKey::F15,
        NamedKey::F16,
        NamedKey::F17,
        NamedKey::F18,
        NamedKey::F19,
        NamedKey::F20,
        NamedKey::F21,
        NamedKey::F22,
        NamedKey::F23,
        NamedKey::F24,
        NamedKey::F25,
        NamedKey::F26,
        NamedKey::F27,
        NamedKey::F28,
        NamedKey::F29,
        NamedKey::F30,
        NamedKey::F31,
        NamedKey::F32,
        NamedKey::F33,
        NamedKey::F34,
        NamedKey::F35,
    ];
    if let Some(index) = FUNCTION_KEYS.iter().position(|key| key == named) {
        return Some(57376 + index as u32);
    }
    Some(match named {
        NamedKey::PrintScreen => 57361,
        NamedKey::Pause => 57362,
        NamedKey::ContextMenu => 57363,
        NamedKey::MediaPlay => 57428,
        NamedKey::MediaPause => 57429,
        NamedKey::MediaPlayPause => 57430,
        NamedKey::MediaStop => 57432,
        NamedKey::MediaFastForward => 57433,
        NamedKey::MediaRewind => 57434,
        NamedKey::MediaTrackNext => 57435,
        NamedKey::MediaTrackPrevious => 57436,
        NamedKey::MediaRecord => 57437,
        NamedKey::AudioVolumeDown => 57438,
        NamedKey::AudioVolumeUp => 57439,
        NamedKey::AudioVolumeMute => 57440,
        _ => return None,
    })
}

fn modifier_key(code: KeyCode) -> Option<(u32, u8)> {
    Some(match code {
        KeyCode::CapsLock => (57358, 0),
        KeyCode::ScrollLock => (57359, 0),
        KeyCode::NumLock => (57360, 0),
        KeyCode::ShiftLeft => (57441, SHIFT),
        KeyCode::ControlLeft => (57442, CTRL),
        KeyCode::AltLeft => (57443, ALT),
        KeyCode::SuperLeft => (57444, SUPER),
        KeyCode::ShiftRight => (57447, SHIFT),
        KeyCode::ControlRight => (57448, CTRL),
        KeyCode::AltRight => (57449, ALT),
        KeyCode::SuperRight => (57450, SUPER),
        _ => return None,
    })
}

fn keypad_key(code: KeyCode, logical: &Key) -> Option<u32> {
    let navigation = match logical {
        Key::Named(NamedKey::ArrowLeft) => Some(57417),
        Key::Named(NamedKey::ArrowRight) => Some(57418),
        Key::Named(NamedKey::ArrowUp) => Some(57419),
        Key::Named(NamedKey::ArrowDown) => Some(57420),
        Key::Named(NamedKey::PageUp) => Some(57421),
        Key::Named(NamedKey::PageDown) => Some(57422),
        Key::Named(NamedKey::Home) => Some(57423),
        Key::Named(NamedKey::End) => Some(57424),
        Key::Named(NamedKey::Insert) => Some(57425),
        Key::Named(NamedKey::Delete) => Some(57426),
        Key::Named(NamedKey::Clear) => Some(57427),
        _ => None,
    };
    let digit = |index: u32| navigation.unwrap_or(57399 + index);
    Some(match code {
        KeyCode::Numpad0 => digit(0),
        KeyCode::Numpad1 => digit(1),
        KeyCode::Numpad2 => digit(2),
        KeyCode::Numpad3 => digit(3),
        KeyCode::Numpad4 => digit(4),
        KeyCode::Numpad5 => digit(5),
        KeyCode::Numpad6 => digit(6),
        KeyCode::Numpad7 => digit(7),
        KeyCode::Numpad8 => digit(8),
        KeyCode::Numpad9 => digit(9),
        KeyCode::NumpadDecimal => navigation.unwrap_or(57409),
        KeyCode::NumpadDivide => 57410,
        KeyCode::NumpadMultiply => 57411,
        KeyCode::NumpadSubtract => 57412,
        KeyCode::NumpadAdd => 57413,
        KeyCode::NumpadEnter => 57414,
        KeyCode::NumpadEqual => 57415,
        KeyCode::NumpadComma => 57416,
        _ => return None,
    })
}

fn base_layout_key(code: KeyCode) -> Option<char> {
    const LETTERS: [KeyCode; 26] = [
        KeyCode::KeyA,
        KeyCode::KeyB,
        KeyCode::KeyC,
        KeyCode::KeyD,
        KeyCode::KeyE,
        KeyCode::KeyF,
        KeyCode::KeyG,
        KeyCode::KeyH,
        KeyCode::KeyI,
        KeyCode::KeyJ,
        KeyCode::KeyK,
        KeyCode::KeyL,
        KeyCode::KeyM,
        KeyCode::KeyN,
        KeyCode::KeyO,
        KeyCode::KeyP,
        KeyCode::KeyQ,
        KeyCode::KeyR,
        KeyCode::KeyS,
        KeyCode::KeyT,
        KeyCode::KeyU,
        KeyCode::KeyV,
        KeyCode::KeyW,
        KeyCode::KeyX,
        KeyCode::KeyY,
        KeyCode::KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [
        KeyCode::Digit0,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    if let Some(index) = LETTERS.iter().position(|letter| *letter == code) {
        return Some((b'a' + index as u8) as char);
    }
    if let Some(index) = DIGITS.iter().position(|digit| *digit == code) {
        return Some((b'0' + index as u8) as char);
    }
    Some(match code {
        KeyCode::Minus => '-',
        KeyCode::Equal => '=',
        KeyCode::BracketLeft => '[',
        KeyCode::BracketRight => ']',
        KeyCode::Backslash => '\\',
        KeyCode::Semicolon => ';',
        KeyCode::Quote => '\'',
        KeyCode::Backquote => '`',
        KeyCode::Comma => ',',
        KeyCode::Period => '.',
        KeyCode::Slash => '/',
        KeyCode::Space => ' ',
        _ => return None,
    })
}

fn first_character(key: &Key) -> Option<char> {
    match key {
        Key::Character(text) => text.chars().next(),
        Key::Named(NamedKey::Space) => Some(' '),
        _ => None,
    }
}

struct Report<'a> {
    form: Form,
    alternates: Option<(Option<u32>, Option<u32>)>,
    bits: u8,
    action: Action,
    text: &'a [u32],
}

impl Report<'_> {
    fn bytes(&self) -> Vec<u8> {
        let mut modifiers = String::new();
        if self.bits != 0 || self.action != Action::Press {
            modifiers = (1 + self.bits as u32).to_string();
            match self.action {
                Action::Press => {}
                Action::Repeat => modifiers.push_str(":2"),
                Action::Release => modifiers.push_str(":3"),
            }
        }
        let text: Vec<String> = self.text.iter().map(u32::to_string).collect();
        let sequence = match self.form {
            Form::Letter(letter) if modifiers.is_empty() => format!("\x1b[{letter}"),
            Form::Letter(letter) => format!("\x1b[1;{modifiers}{letter}"),
            Form::Tilde(number) if modifiers.is_empty() => format!("\x1b[{number}~"),
            Form::Tilde(number) => format!("\x1b[{number};{modifiers}~"),
            Form::Unicode(code) => {
                let mut key = code.to_string();
                match self.alternates {
                    Some((Some(shifted), Some(base))) => key.push_str(&format!(":{shifted}:{base}")),
                    Some((Some(shifted), None)) => key.push_str(&format!(":{shifted}")),
                    Some((None, Some(base))) => key.push_str(&format!("::{base}")),
                    _ => {}
                }
                match (modifiers.is_empty(), text.is_empty()) {
                    (true, true) => format!("\x1b[{key}u"),
                    (false, true) => format!("\x1b[{key};{modifiers}u"),
                    (_, false) => format!("\x1b[{key};{modifiers};{}u", text.join(":")),
                }
            }
        };
        sequence.into_bytes()
    }
}

pub fn encode(input: &KeyInput, chord: Chord, meta: bool, flags: u8) -> Encoded {
    let disambiguate = flags & (Mode::KITTY_DISAMBIGUATE | Mode::KITTY_ALL_KEYS) != 0;
    let report_all = flags & Mode::KITTY_ALL_KEYS != 0;
    let report_events = flags & Mode::KITTY_EVENT_TYPES != 0;
    let report_alternates = flags & Mode::KITTY_ALTERNATE_KEYS != 0;
    let report_text = report_all && flags & Mode::KITTY_ASSOCIATED_TEXT != 0;
    let action = match input.action {
        Action::Release if !report_events => return Encoded::Nothing,
        Action::Repeat if !report_events => Action::Press,
        action => action,
    };
    if chord.primary {
        return Encoded::Nothing;
    }
    let mut bits = (chord.shift as u8 * SHIFT) | (meta as u8 * ALT) | (chord.ctrl as u8 * CTRL);
    let release_or_nothing = |legacy: bool| match action {
        Action::Release => Encoded::Nothing,
        _ if legacy => Encoded::Legacy,
        _ => Encoded::Nothing,
    };

    if let Some((code, bit)) = input.physical.and_then(modifier_key) {
        if !report_all {
            return release_or_nothing(true);
        }
        if action == Action::Release {
            bits &= !bit;
        } else {
            bits |= bit;
        }
        return Encoded::Bytes(Report { form: Form::Unicode(code), alternates: None, bits, action, text: &[] }.bytes());
    }

    if report_all && let Some(code) = input.physical.and_then(|physical| keypad_key(physical, &input.logical)) {
        let text = associated_text(input, action, report_text);
        return Encoded::Bytes(Report { form: Form::Unicode(code), alternates: None, bits, action, text: &text }.bytes());
    }

    if let Key::Named(named) = &input.logical {
        let plain_form = match named {
            NamedKey::Enter => Some(13),
            NamedKey::Tab => Some(9),
            NamedKey::Backspace => Some(127),
            _ => None,
        };
        if let Some(code) = plain_form {
            if !report_all && (action == Action::Release || bits == 0 || !disambiguate) {
                return release_or_nothing(true);
            }
            return Encoded::Bytes(Report { form: Form::Unicode(code), alternates: None, bits, action, text: &[] }.bytes());
        }
        if *named == NamedKey::Escape {
            if !disambiguate {
                return release_or_nothing(true);
            }
            return Encoded::Bytes(Report { form: Form::Unicode(27), alternates: None, bits, action, text: &[] }.bytes());
        }
        if let Some(form) = legacy_form(named) {
            if !report_all && action == Action::Press {
                return Encoded::Legacy;
            }
            return Encoded::Bytes(Report { form, alternates: None, bits, action, text: &[] }.bytes());
        }
        if let Some(code) = private_key(named) {
            if !disambiguate {
                return release_or_nothing(true);
            }
            return Encoded::Bytes(Report { form: Form::Unicode(code), alternates: None, bits, action, text: &[] }.bytes());
        }
        if *named != NamedKey::Space {
            return release_or_nothing(true);
        }
    }

    let Some(base) = first_character(&input.unmodified) else { return release_or_nothing(true) };
    let code = base.to_lowercase().next().unwrap_or(base) as u32;
    let alt_gr = cfg!(windows) && chord.ctrl && chord.alt;
    let escaped = disambiguate && (chord.ctrl || meta) && !alt_gr;
    if !report_all && !escaped {
        return release_or_nothing(true);
    }
    let alternates = report_alternates.then(|| {
        let shifted = first_character(&input.logical).map(|character| character as u32).filter(|shifted| chord.shift && *shifted != code);
        let layout = input.physical.and_then(base_layout_key).map(|character| character as u32).filter(|layout| *layout != code);
        (shifted, layout)
    });
    let text = associated_text(input, action, report_text);
    Encoded::Bytes(Report { form: Form::Unicode(code), alternates, bits, action, text: &text }.bytes())
}

fn associated_text(input: &KeyInput, action: Action, report_text: bool) -> Vec<u32> {
    if !report_text || action == Action::Release {
        return Vec::new();
    }
    let text = input.text.as_deref().unwrap_or_default();
    if text.chars().any(char::is_control) {
        return Vec::new();
    }
    text.chars().map(|character| character as u32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISAMBIGUATE: u8 = Mode::KITTY_DISAMBIGUATE;
    const EVENTS: u8 = Mode::KITTY_EVENT_TYPES;
    const ALTERNATES: u8 = Mode::KITTY_ALTERNATE_KEYS;
    const ALL_KEYS: u8 = Mode::KITTY_ALL_KEYS;
    const TEXT: u8 = Mode::KITTY_ASSOCIATED_TEXT;

    fn character(base: &str, shifted: &str, code: KeyCode, action: Action) -> KeyInput {
        KeyInput {
            logical: Key::Character(shifted.into()),
            unmodified: Key::Character(base.into()),
            physical: Some(code),
            text: Some(shifted.to_string()),
            action,
        }
    }

    fn named(key: NamedKey, code: KeyCode, text: Option<&str>, action: Action) -> KeyInput {
        KeyInput { logical: Key::Named(key), unmodified: Key::Named(key), physical: Some(code), text: text.map(str::to_string), action }
    }

    fn chord(shift: bool, ctrl: bool) -> Chord {
        Chord { primary: false, ctrl, alt: false, shift }
    }

    fn bytes(input: &KeyInput, chord: Chord, meta: bool, flags: u8) -> String {
        match encode(input, chord, meta, flags) {
            Encoded::Bytes(bytes) => String::from_utf8(bytes).unwrap(),
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn disambiguation_alone_keeps_text_and_plain_enter_tab_and_backspace() {
        let plain = Chord::default();
        assert_eq!(bytes(&character("a", "a", KeyCode::KeyA, Action::Press), plain, false, DISAMBIGUATE), "Legacy");
        assert_eq!(bytes(&character("a", "A", KeyCode::KeyA, Action::Press), chord(true, false), false, DISAMBIGUATE), "Legacy");
        assert_eq!(bytes(&named(NamedKey::Enter, KeyCode::Enter, Some("\r"), Action::Press), plain, false, DISAMBIGUATE), "Legacy");
        assert_eq!(
            bytes(&named(NamedKey::Enter, KeyCode::Enter, Some("\r"), Action::Press), chord(true, false), false, DISAMBIGUATE),
            "\x1b[13;2u"
        );
        assert_eq!(
            bytes(&named(NamedKey::Tab, KeyCode::Tab, Some("\t"), Action::Press), chord(true, false), false, DISAMBIGUATE),
            "\x1b[9;2u"
        );
        assert_eq!(
            bytes(&named(NamedKey::Enter, KeyCode::Enter, Some("\r"), Action::Press), chord(false, true), false, DISAMBIGUATE),
            "\x1b[13;5u"
        );
        assert_eq!(bytes(&named(NamedKey::Enter, KeyCode::Enter, Some("\r"), Action::Press), plain, true, DISAMBIGUATE), "\x1b[13;3u");
        assert_eq!(
            bytes(&named(NamedKey::Backspace, KeyCode::Backspace, None, Action::Press), chord(false, true), false, DISAMBIGUATE),
            "\x1b[127;5u"
        );
        assert_eq!(bytes(&named(NamedKey::Escape, KeyCode::Escape, None, Action::Press), plain, false, DISAMBIGUATE), "\x1b[27u");
        assert_eq!(bytes(&character("c", "c", KeyCode::KeyC, Action::Press), chord(false, true), false, DISAMBIGUATE), "\x1b[99;5u");
        assert_eq!(bytes(&character("a", "A", KeyCode::KeyA, Action::Press), chord(true, true), false, DISAMBIGUATE), "\x1b[97;6u");
        assert_eq!(bytes(&character("x", "x", KeyCode::KeyX, Action::Press), plain, true, DISAMBIGUATE), "\x1b[120;3u");
        assert_eq!(
            bytes(&named(NamedKey::Space, KeyCode::Space, Some(" "), Action::Press), chord(false, true), false, DISAMBIGUATE),
            "\x1b[32;5u"
        );
        assert_eq!(
            bytes(&named(NamedKey::Space, KeyCode::Space, Some(" "), Action::Press), chord(true, false), false, DISAMBIGUATE),
            "Legacy"
        );
        assert_eq!(bytes(&named(NamedKey::ArrowUp, KeyCode::ArrowUp, None, Action::Press), plain, false, DISAMBIGUATE), "Legacy");
        assert_eq!(bytes(&named(NamedKey::F13, KeyCode::F13, None, Action::Press), plain, false, DISAMBIGUATE), "\x1b[57376u");
    }

    #[test]
    fn without_event_types_repeats_are_presses_and_releases_are_dropped() {
        let ctrl = chord(false, true);
        assert_eq!(bytes(&character("c", "c", KeyCode::KeyC, Action::Repeat), ctrl, false, DISAMBIGUATE), "\x1b[99;5u");
        assert_eq!(bytes(&character("c", "c", KeyCode::KeyC, Action::Release), ctrl, false, DISAMBIGUATE), "Nothing");
    }

    #[test]
    fn event_types_mark_repeats_and_releases_of_escaped_keys() {
        let flags = DISAMBIGUATE | EVENTS;
        let plain = Chord::default();
        let ctrl = chord(false, true);
        assert_eq!(bytes(&character("c", "c", KeyCode::KeyC, Action::Press), ctrl, false, flags), "\x1b[99;5u");
        assert_eq!(bytes(&character("c", "c", KeyCode::KeyC, Action::Repeat), ctrl, false, flags), "\x1b[99;5:2u");
        assert_eq!(bytes(&character("c", "c", KeyCode::KeyC, Action::Release), ctrl, false, flags), "\x1b[99;5:3u");
        assert_eq!(bytes(&named(NamedKey::Escape, KeyCode::Escape, None, Action::Release), plain, false, flags), "\x1b[27;1:3u");
        assert_eq!(bytes(&named(NamedKey::ArrowUp, KeyCode::ArrowUp, None, Action::Repeat), plain, false, flags), "\x1b[1;1:2A");
        assert_eq!(bytes(&named(NamedKey::Delete, KeyCode::Delete, None, Action::Release), plain, false, flags), "\x1b[3;1:3~");
    }

    #[test]
    fn text_keys_and_enter_tab_backspace_send_no_release_without_all_keys() {
        let flags = DISAMBIGUATE | EVENTS;
        let plain = Chord::default();
        assert_eq!(bytes(&character("a", "a", KeyCode::KeyA, Action::Repeat), plain, false, flags), "Legacy");
        assert_eq!(bytes(&character("a", "a", KeyCode::KeyA, Action::Release), plain, false, flags), "Nothing");
        assert_eq!(bytes(&named(NamedKey::Enter, KeyCode::Enter, Some("\r"), Action::Release), plain, false, flags), "Nothing");
        assert_eq!(
            bytes(&named(NamedKey::Backspace, KeyCode::Backspace, None, Action::Release), chord(false, true), false, flags),
            "Nothing"
        );
        assert_eq!(bytes(&named(NamedKey::Shift, KeyCode::ShiftLeft, None, Action::Press), chord(true, false), false, flags), "Legacy");
    }

    #[test]
    fn all_keys_turns_every_key_into_an_escape_code() {
        let flags = ALL_KEYS | EVENTS;
        let plain = Chord::default();
        let shift = chord(true, false);
        assert_eq!(bytes(&character("a", "a", KeyCode::KeyA, Action::Press), plain, false, flags), "\x1b[97u");
        assert_eq!(bytes(&character("a", "A", KeyCode::KeyA, Action::Press), shift, false, flags), "\x1b[97;2u");
        assert_eq!(bytes(&character("a", "a", KeyCode::KeyA, Action::Release), plain, false, flags), "\x1b[97;1:3u");
        assert_eq!(bytes(&named(NamedKey::Enter, KeyCode::Enter, Some("\r"), Action::Press), plain, false, flags), "\x1b[13u");
        assert_eq!(bytes(&named(NamedKey::Enter, KeyCode::Enter, Some("\r"), Action::Release), plain, false, flags), "\x1b[13;1:3u");
        assert_eq!(bytes(&named(NamedKey::Tab, KeyCode::Tab, Some("\t"), Action::Press), plain, false, flags), "\x1b[9u");
        assert_eq!(bytes(&named(NamedKey::Backspace, KeyCode::Backspace, None, Action::Press), plain, false, flags), "\x1b[127u");
        assert_eq!(bytes(&named(NamedKey::Space, KeyCode::Space, Some(" "), Action::Press), plain, false, flags), "\x1b[32u");
        assert_eq!(bytes(&named(NamedKey::ArrowLeft, KeyCode::ArrowLeft, None, Action::Press), plain, false, flags), "\x1b[D");
        assert_eq!(bytes(&named(NamedKey::F1, KeyCode::F1, None, Action::Press), plain, false, flags), "\x1b[P");
        assert_eq!(bytes(&named(NamedKey::F3, KeyCode::F3, None, Action::Press), chord(false, true), false, flags), "\x1b[13;5~");
    }

    #[test]
    fn modifier_keys_report_their_own_bit_on_press_and_clear_it_on_release() {
        let flags = ALL_KEYS | EVENTS;
        let shift = chord(true, false);
        assert_eq!(
            bytes(&named(NamedKey::Shift, KeyCode::ShiftLeft, None, Action::Press), Chord::default(), false, flags),
            "\x1b[57441;2u"
        );
        assert_eq!(bytes(&named(NamedKey::Shift, KeyCode::ShiftLeft, None, Action::Release), shift, false, flags), "\x1b[57441;1:3u");
        assert_eq!(bytes(&named(NamedKey::Control, KeyCode::ControlRight, None, Action::Press), shift, false, flags), "\x1b[57448;6u");
        assert_eq!(
            bytes(&named(NamedKey::CapsLock, KeyCode::CapsLock, None, Action::Press), Chord::default(), false, flags),
            "\x1b[57358u"
        );
    }

    #[test]
    fn keypad_keys_have_their_own_codes_when_every_key_is_reported() {
        let plain = Chord::default();
        let digit = KeyInput {
            logical: Key::Character("4".into()),
            unmodified: Key::Character("4".into()),
            physical: Some(KeyCode::Numpad4),
            text: Some("4".to_string()),
            action: Action::Press,
        };
        assert_eq!(bytes(&digit, plain, false, ALL_KEYS), "\x1b[57403u");
        assert_eq!(bytes(&digit, plain, false, DISAMBIGUATE), "Legacy");
        let left = KeyInput { logical: Key::Named(NamedKey::ArrowLeft), text: None, ..digit.clone() };
        assert_eq!(bytes(&left, plain, false, ALL_KEYS), "\x1b[57417u");
        let enter = named(NamedKey::Enter, KeyCode::NumpadEnter, Some("\r"), Action::Press);
        assert_eq!(bytes(&enter, plain, false, ALL_KEYS), "\x1b[57414u");
    }

    #[test]
    fn alternate_keys_add_the_shifted_and_the_base_layout_key() {
        let flags = DISAMBIGUATE | ALTERNATES;
        assert_eq!(bytes(&character("a", "A", KeyCode::KeyA, Action::Press), chord(true, true), false, flags), "\x1b[97:65;6u");
        assert_eq!(bytes(&character("a", "a", KeyCode::KeyA, Action::Press), chord(false, true), false, flags), "\x1b[97;5u");
        let cyrillic = character("с", "с", KeyCode::KeyC, Action::Press);
        assert_eq!(bytes(&cyrillic, chord(false, true), false, flags), "\x1b[1089::99;5u");
        let shifted_cyrillic = character("с", "С", KeyCode::KeyC, Action::Press);
        assert_eq!(bytes(&shifted_cyrillic, chord(true, true), false, flags), "\x1b[1089:1057:99;6u");
        assert_eq!(bytes(&character("a", "A", KeyCode::KeyA, Action::Press), chord(true, false), false, flags), "Legacy");
    }

    #[test]
    fn associated_text_rides_on_presses_and_repeats_only() {
        let flags = ALL_KEYS | EVENTS | TEXT;
        let plain = Chord::default();
        let shift = chord(true, false);
        assert_eq!(bytes(&character("a", "a", KeyCode::KeyA, Action::Press), plain, false, flags), "\x1b[97;;97u");
        assert_eq!(bytes(&character("a", "A", KeyCode::KeyA, Action::Press), shift, false, flags), "\x1b[97;2;65u");
        assert_eq!(bytes(&character("a", "A", KeyCode::KeyA, Action::Repeat), shift, false, flags), "\x1b[97;2:2;65u");
        assert_eq!(bytes(&character("a", "A", KeyCode::KeyA, Action::Release), shift, false, flags), "\x1b[97;2:3u");
        assert_eq!(bytes(&named(NamedKey::Enter, KeyCode::Enter, Some("\r"), Action::Press), plain, false, flags), "\x1b[13u");
        assert_eq!(bytes(&character("a", "a", KeyCode::KeyA, Action::Press), plain, false, TEXT | DISAMBIGUATE), "Legacy");
    }

    #[test]
    fn app_shortcuts_never_reach_the_program() {
        let primary = Chord { primary: true, ..Chord::default() };
        assert_eq!(bytes(&character("c", "c", KeyCode::KeyC, Action::Press), primary, false, ALL_KEYS), "Nothing");
    }
}
