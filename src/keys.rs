//! Turn egui key presses into the bytes a terminal program expects.

use egui::{Key, Modifiers};

pub fn key_bytes(key: Key, mods: Modifiers, app_cursor: bool) -> Option<Vec<u8>> {
    let fixed: &[u8] = match key {
        Key::Enter => b"\r",
        Key::Tab if mods.shift => b"\x1b[Z",
        Key::Tab => b"\t",
        Key::Backspace => b"\x7f",
        Key::Escape => b"\x1b",
        Key::ArrowUp if app_cursor => b"\x1bOA",
        Key::ArrowDown if app_cursor => b"\x1bOB",
        Key::ArrowRight if app_cursor => b"\x1bOC",
        Key::ArrowLeft if app_cursor => b"\x1bOD",
        Key::ArrowUp => b"\x1b[A",
        Key::ArrowDown => b"\x1b[B",
        Key::ArrowRight => b"\x1b[C",
        Key::ArrowLeft => b"\x1b[D",
        Key::Home => b"\x1b[H",
        Key::End => b"\x1b[F",
        Key::PageUp => b"\x1b[5~",
        Key::PageDown => b"\x1b[6~",
        Key::Delete => b"\x1b[3~",
        Key::Insert => b"\x1b[2~",
        _ => {
            if mods.ctrl {
                return control_byte(key).map(|b| vec![b]);
            }
            return None;
        }
    };
    Some(fixed.to_vec())
}

/// Ctrl+letter and a few Ctrl+symbol combinations.
fn control_byte(key: Key) -> Option<u8> {
    let name = format!("{key:?}");
    if name.len() == 1 && name.as_bytes()[0].is_ascii_uppercase() {
        return Some(name.as_bytes()[0] - b'A' + 1);
    }
    match key {
        Key::Space => Some(0),
        Key::OpenBracket => Some(0x1b),
        Key::Backslash => Some(0x1c),
        Key::CloseBracket => Some(0x1d),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_respect_application_cursor_mode() {
        assert_eq!(key_bytes(Key::ArrowUp, Modifiers::NONE, false).unwrap(), b"\x1b[A");
        assert_eq!(key_bytes(Key::ArrowUp, Modifiers::NONE, true).unwrap(), b"\x1bOA");
    }

    #[test]
    fn ctrl_letters_become_control_bytes() {
        let ctrl = Modifiers::CTRL;
        assert_eq!(key_bytes(Key::C, ctrl, false).unwrap(), vec![3]);
        assert_eq!(key_bytes(Key::D, ctrl, false).unwrap(), vec![4]);
        assert_eq!(key_bytes(Key::Enter, Modifiers::NONE, false).unwrap(), b"\r");
        assert!(key_bytes(Key::A, Modifiers::NONE, false).is_none(), "plain letters come as text");
    }
}
