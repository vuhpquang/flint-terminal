//! Turn egui key presses into the bytes a terminal program expects.

use egui::{Key, Modifiers};

pub fn key_bytes(key: Key, mods: Modifiers, app_cursor: bool) -> Option<Vec<u8>> {
    // Shift+Enter and Option+Enter insert a newline in Claude Code (and other TUIs). Terminals
    // without the kitty keyboard protocol send ESC + CR for them, so Flint does the same.
    if key == Key::Enter && (mods.shift || mods.alt) {
        return Some(b"\x1b\r".to_vec());
    }
    // macOS editing keys, as Terminal.app sends them to the shell.
    if mods.alt {
        match key {
            Key::Backspace => return Some(b"\x1b\x7f".to_vec()), // delete the word before the cursor
            Key::ArrowLeft => return Some(b"\x1bb".to_vec()),     // word left
            Key::ArrowRight => return Some(b"\x1bf".to_vec()),    // word right
            _ => {}
        }
    }
    // macOS: Command edits the line, as Terminal.app does. Elsewhere Ctrl is a control key
    // (Ctrl+C, Ctrl+D, Ctrl+R…) and goes to the control-byte path below.
    if cfg!(target_os = "macos") && mods.command {
        return match key {
            Key::Backspace => Some(vec![0x15]), // kill the line before the cursor
            Key::ArrowLeft => Some(vec![0x01]), // start of line
            Key::ArrowRight => Some(vec![0x05]), // end of line
            _ => None,
        };
    }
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
            // Ctrl+V is paste (egui sends Event::Paste for it, not a key), so it is not a control byte here.
            if mods.ctrl && !(key == Key::V && !cfg!(target_os = "macos")) {
                return control_byte(key).map(|b| vec![b]);
            }
            return None;
        }
    };
    Some(fixed.to_vec())
}

/// Option+letter as Meta: ESC followed by the letter, so shells read Alt+b / Alt+f as word moves.
/// Used only when the Option as Meta setting is on; otherwise Option types the composed character.
pub fn meta_letter(key: Key, mods: Modifiers) -> Option<Vec<u8>> {
    if !mods.alt || mods.command || mods.ctrl {
        return None;
    }
    let name = format!("{key:?}");
    let letter = match name.as_bytes() {
        [c] if c.is_ascii_uppercase() => c.to_ascii_lowercase(),
        [b'N', b'u', b'm', d] if d.is_ascii_digit() => *d,
        _ => return None,
    };
    Some(vec![0x1b, letter])
}

/// Keys when a program has asked for the kitty protocol's "disambiguate" mode. Escape is sent as
/// CSI 27 u, and Enter, Tab and Backspace with a modifier as CSI code ; mods u, so Shift+Enter is
/// not the same as Enter. Plain keys keep their usual bytes (`None`).
pub fn kitty_bytes(key: Key, mods: Modifiers) -> Option<Vec<u8>> {
    let code = match key {
        Key::Escape => return Some(b"\x1b[27u".to_vec()),
        Key::Enter => 13,
        Key::Tab => 9,
        Key::Backspace => 127,
        _ => return None,
    };
    // xterm's modifier number: 1 + shift 1 + alt 2 + ctrl 4.
    let m = 1 + u8::from(mods.shift) + 2 * u8::from(mods.alt) + 4 * u8::from(mods.ctrl);
    if m == 1 {
        return None;
    }
    Some(format!("\x1b[{code};{m}u").into_bytes())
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
    fn option_and_command_editing_keys() {
        assert_eq!(key_bytes(Key::Backspace, Modifiers::ALT, false).unwrap(), b"\x1b\x7f");
        assert_eq!(key_bytes(Key::ArrowLeft, Modifiers::ALT, false).unwrap(), b"\x1bb");
        if cfg!(target_os = "macos") {
            assert_eq!(key_bytes(Key::Backspace, Modifiers::COMMAND, false).unwrap(), vec![0x15]);
            assert_eq!(key_bytes(Key::ArrowRight, Modifiers::COMMAND, false).unwrap(), vec![0x05]);
            assert!(key_bytes(Key::A, Modifiers::COMMAND, false).is_none());
        }
    }

    #[test]
    fn elsewhere_ctrl_letters_reach_the_shell() {
        if cfg!(target_os = "macos") {
            return;
        }
        // egui sets both flags for Ctrl on these platforms: these must still go to the shell as control bytes.
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        assert_eq!(key_bytes(Key::D, ctrl, false).unwrap(), vec![4]);
        assert_eq!(key_bytes(Key::R, ctrl, false).unwrap(), vec![18]);
        // Ctrl+V is paste (Event::Paste), not a byte.
        assert!(key_bytes(Key::V, ctrl, false).is_none());
    }

    #[test]
    fn arrows_respect_application_cursor_mode() {
        assert_eq!(key_bytes(Key::ArrowUp, Modifiers::NONE, false).unwrap(), b"\x1b[A");
        assert_eq!(key_bytes(Key::ArrowUp, Modifiers::NONE, true).unwrap(), b"\x1bOA");
    }

    #[test]
    fn option_as_meta_sends_escape_and_letter() {
        assert_eq!(meta_letter(Key::B, Modifiers::ALT).unwrap(), b"\x1bb");
        assert_eq!(meta_letter(Key::F, Modifiers::ALT).unwrap(), b"\x1bf");
        assert_eq!(meta_letter(Key::Num7, Modifiers::ALT).unwrap(), b"\x1b7");
        assert!(meta_letter(Key::B, Modifiers::NONE).is_none(), "no Option, no meta");
        assert!(meta_letter(Key::Enter, Modifiers::ALT).is_none());
        assert!(meta_letter(Key::B, Modifiers::ALT | Modifiers::COMMAND).is_none());
    }

    #[test]
    fn kitty_protocol_disambiguates_modified_keys() {
        assert_eq!(kitty_bytes(Key::Enter, Modifiers::SHIFT).unwrap(), b"\x1b[13;2u");
        assert_eq!(kitty_bytes(Key::Tab, Modifiers::SHIFT).unwrap(), b"\x1b[9;2u");
        assert_eq!(kitty_bytes(Key::Backspace, Modifiers::ALT).unwrap(), b"\x1b[127;3u");
        assert_eq!(kitty_bytes(Key::Escape, Modifiers::NONE).unwrap(), b"\x1b[27u");
        assert!(kitty_bytes(Key::Enter, Modifiers::NONE).is_none(), "plain Enter stays CR");
        assert!(kitty_bytes(Key::A, Modifiers::SHIFT).is_none(), "text comes as text");
    }

    #[test]
    fn ctrl_letters_become_control_bytes() {
        let ctrl = Modifiers::CTRL;
        assert_eq!(key_bytes(Key::C, ctrl, false).unwrap(), vec![3]);
        assert_eq!(key_bytes(Key::D, ctrl, false).unwrap(), vec![4]);
        assert_eq!(key_bytes(Key::Enter, Modifiers::NONE, false).unwrap(), b"\r");
        // Shift+Enter inserts a newline in Claude Code: ESC + CR, not a submit.
        assert_eq!(key_bytes(Key::Enter, Modifiers::SHIFT, false).unwrap(), b"\x1b\r");
        assert_eq!(key_bytes(Key::Enter, Modifiers::ALT, false).unwrap(), b"\x1b\r");
        assert!(key_bytes(Key::A, Modifiers::NONE, false).is_none(), "plain letters come as text");
    }
}
