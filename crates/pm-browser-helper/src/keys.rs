//! What a key press or release of the window comes to for the engine: editing commands, key events and typed text.

use hermit_engine::embed::{EditCommand, KeyInput, KeyKind};
use pm_browser::Key;

/// The shift modifier bit.
const SHIFT: u32 = 2;

/// The control modifier bit.
const CONTROL: u32 = 4;

/// The alt modifier bit.
const ALT: u32 = 8;

/// The command modifier bit.
const COMMAND: u32 = 128;

/// The modifier that makes an editing shortcut on this system.
#[cfg(target_os = "macos")]
const SHORTCUT: u32 = COMMAND;

/// The modifier that makes an editing shortcut on this system.
#[cfg(not(target_os = "macos"))]
const SHORTCUT: u32 = CONTROL;

/// The X11 keycode of the key a Windows virtual-key code names on a US keyboard, which is what the engine on
/// Linux derives the DOM `code` of a key event from; 0 for a key without one.
#[cfg(target_os = "linux")]
#[must_use]
pub fn native_code(code: i32) -> i32 {
    const LETTERS: [i32; 26] = [
        38, 56, 54, 40, 26, 41, 42, 43, 31, 44, 45, 46, 58, 57, 32, 33, 24, 27, 39, 28, 30, 55, 25,
        53, 29, 52,
    ];
    const DIGITS: [i32; 10] = [19, 10, 11, 12, 13, 14, 15, 16, 17, 18];
    const PAD: [i32; 10] = [90, 87, 88, 89, 83, 84, 85, 79, 80, 81];
    match code {
        65..=90 => LETTERS[(code - 65) as usize],
        48..=57 => DIGITS[(code - 48) as usize],
        96..=105 => PAD[(code - 96) as usize],
        112..=121 => 67 + (code - 112),
        122 => 95,
        123 => 96,
        8 => 22,
        9 => 23,
        13 => 36,
        16 => 50,
        17 => 37,
        18 => 64,
        20 => 66,
        27 => 9,
        32 => 65,
        33 => 112,
        34 => 117,
        35 => 115,
        36 => 110,
        37 => 113,
        38 => 111,
        39 => 114,
        40 => 116,
        44 => 107,
        45 => 118,
        46 => 119,
        91 => 133,
        106 => 63,
        107 => 86,
        109 => 82,
        110 => 91,
        111 => 106,
        144 => 77,
        145 => 78,
        186 => 47,
        187 => 21,
        188 => 59,
        189 => 20,
        190 => 60,
        191 => 61,
        192 => 49,
        219 => 34,
        220 => 51,
        221 => 35,
        222 => 48,
        _ => 0,
    }
}

/// The platform keycode of a key, which this helper only knows on Linux.
#[cfg(not(target_os = "linux"))]
#[must_use]
pub fn native_code(_code: i32) -> i32 {
    0
}

/// One thing to do for a key of the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyAction {
    /// Run an editing command in the focused frame.
    Edit(EditCommand),
    /// Send a key event.
    Send(KeyInput),
    /// Type text that no single key event can carry.
    Commit(String),
}

/// The letter a Windows virtual-key code names, lowercase, when it is a letter.
fn letter(code: i32) -> Option<char> {
    u8::try_from(code)
        .ok()
        .filter(u8::is_ascii_uppercase)
        .map(|byte| char::from(byte).to_ascii_lowercase())
}

/// The editing command a press of `key` asks for, when it is an editing shortcut.
///
/// A windowless page has no browser shell that binds these, so the helper runs
/// them itself: cut, copy, paste, select all and undo with the shortcut key,
/// redo with shift and Z, or, off macOS, with Y.
#[must_use]
pub fn shortcut_edit(key: &Key) -> Option<EditCommand> {
    let held = key.modifiers.0;
    if !key.pressed || held & SHORTCUT == 0 || held & ALT != 0 {
        return None;
    }
    let letter = letter(key.code)?;
    if held & SHIFT != 0 {
        return (letter == 'z').then_some(EditCommand::Redo);
    }
    match letter {
        'x' => Some(EditCommand::Cut),
        'c' => Some(EditCommand::Copy),
        'v' => Some(EditCommand::Paste),
        'a' => Some(EditCommand::SelectAll),
        'z' => Some(EditCommand::Undo),
        'y' if SHORTCUT == CONTROL => Some(EditCommand::Redo),
        _ => None,
    }
}

/// The actions a press or release of `key` comes to, in order.
///
/// A press with a code is a raw key-down; when it types text, with control and
/// command up, one character event follows per UTF-16 unit, or the text is
/// committed whole when it holds more than one unit. A release is a key-up. A
/// key without a code types only its text.
#[must_use]
pub fn actions(key: &Key) -> Vec<KeyAction> {
    if let Some(edit) = shortcut_edit(key) {
        return vec![KeyAction::Edit(edit)];
    }
    let modifiers = key.modifiers.0;
    let mut actions = Vec::new();
    let base = KeyInput {
        kind: KeyKind::RawDown,
        windows_key_code: key.code,
        native_key_code: native_code(key.code),
        modifiers,
        character: 0,
        unmodified_character: 0,
    };
    if !key.pressed {
        if key.code != 0 {
            actions.push(KeyAction::Send(KeyInput {
                kind: KeyKind::Up,
                ..base
            }));
        }
        return actions;
    }
    if key.code != 0 {
        actions.push(KeyAction::Send(base));
    }
    let typed = key
        .text
        .as_deref()
        .filter(|text| !text.is_empty() && modifiers & (CONTROL | COMMAND) == 0);
    if let Some(text) = typed {
        let units: Vec<u16> = text.encode_utf16().collect();
        if let [unit] = units[..] {
            actions.push(KeyAction::Send(KeyInput {
                kind: KeyKind::Char,
                windows_key_code: i32::from(unit),
                character: unit,
                unmodified_character: unit,
                ..base
            }));
        } else {
            actions.push(KeyAction::Commit(text.to_string()));
        }
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use pm_browser::Modifiers;

    /// A key of the window.
    fn key(pressed: bool, code: i32, text: Option<&str>, modifiers: u32) -> Key {
        Key {
            pressed,
            code,
            text: text.map(ToString::to_string),
            modifiers: Modifiers(modifiers),
        }
    }

    /// A typed letter is a raw key-down followed by its character.
    #[test]
    fn a_typed_letter_goes_down_and_types() {
        let sent = actions(&key(true, 65, Some("a"), 0));
        assert_eq!(sent.len(), 2);
        assert!(
            matches!(&sent[0], KeyAction::Send(input) if input.kind == KeyKind::RawDown && input.windows_key_code == 65)
        );
        assert!(
            matches!(&sent[1], KeyAction::Send(input) if input.kind == KeyKind::Char && input.character == 97)
        );
    }

    /// Control suppresses the character, and a release is only a key-up.
    #[test]
    fn control_types_nothing_and_a_release_is_up() {
        let sent = actions(&key(true, 66, Some("b"), CONTROL));
        assert_eq!(sent.len(), 1);
        let released = actions(&key(false, 66, None, 0));
        assert!(matches!(&released[..], [KeyAction::Send(input)] if input.kind == KeyKind::Up));
    }

    /// A key without a code types its text alone; a long text is committed whole.
    #[test]
    fn text_without_a_code() {
        let single = actions(&key(true, 0, Some("é"), 0));
        assert!(matches!(&single[..], [KeyAction::Send(input)] if input.kind == KeyKind::Char));
        let long = actions(&key(true, 0, Some("😀"), 0));
        assert_eq!(long, vec![KeyAction::Commit("😀".to_string())]);
    }

    /// The shortcut modifier with a letter runs an editing command.
    #[test]
    fn shortcuts_edit() {
        let cut = actions(&key(true, 88, None, SHORTCUT));
        assert_eq!(cut, vec![KeyAction::Edit(EditCommand::Cut)]);
        let redo = actions(&key(true, 90, None, SHORTCUT | SHIFT));
        assert_eq!(redo, vec![KeyAction::Edit(EditCommand::Redo)]);
        assert!(shortcut_edit(&key(true, 88, None, SHORTCUT | ALT)).is_none());
        assert!(shortcut_edit(&key(false, 88, None, SHORTCUT)).is_none());
    }
}
