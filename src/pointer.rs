//! The mouse pointer over a terminal: the one a program asks for (OSC 22), and which pointer wins.
//!
//! `ESC ] 22 ; pointer BEL` asks for the hand, `text` for the I-beam, `default` or nothing for none of its own.
//! alacritty drops the sequence, so `kitty::Filter` reads it on its way to the parser (macOS and Linux;
//! Windows has no filter, so programs there get the arrow).

use std::sync::Mutex;

use egui::CursorIcon;

/// What an OSC 22 body starts with.
const PREFIX: &[u8] = b"22;";
/// Longest body read; no pointer has a name near this long.
const MAX_BODY: usize = 64;

/// The pointer the program in a pane asked for. Written by the PTY reader, read by the UI.
#[derive(Default)]
pub struct Asked(Mutex<State>);

#[derive(Default)]
struct State {
    icon: Option<CursorIcon>,
    /// How often the pointer was asked for, see `forget`.
    count: u64,
}

impl Asked {
    /// A program asks for a pointer; `None` gives the choice back to Flint.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub fn set(&self, icon: Option<CursorIcon>) {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        state.icon = icon;
        state.count += 1;
    }

    pub fn get(&self) -> Option<CursorIcon> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).icon
    }

    pub fn count(&self) -> u64 {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).count
    }

    /// The program that asked has ended. `count` is from when that was looked up: what the next program asked
    /// for since then stays.
    pub fn forget(&self, count: u64) {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if state.count == count {
            state.icon = None;
        }
    }
}

/// Whether an OSC body, read up to here, is or can still become an OSC 22.
#[cfg_attr(not(unix), allow(dead_code))]
pub fn may_be_request(body: &[u8]) -> bool {
    body.len() <= MAX_BODY && (body.starts_with(PREFIX) || PREFIX.starts_with(body))
}

/// What a complete OSC body asks for: `Some(None)` is Flint's own pointer again. `None` when it isn't an OSC 22,
/// or names a pointer Flint doesn't have.
#[cfg_attr(not(unix), allow(dead_code))]
pub fn parse(body: &[u8]) -> Option<Option<CursorIcon>> {
    let name = std::str::from_utf8(body.strip_prefix(PREFIX)?).ok()?;
    match name {
        "" | "default" | "left_ptr" => Some(None),
        _ => named(name).map(Some),
    }
}

/// A pointer by its CSS name, or by the X11 name older programs use. `none` is left out on purpose: terminal
/// output must not be able to hide the pointer.
fn named(name: &str) -> Option<CursorIcon> {
    Some(match name {
        "pointer" | "hand" | "hand1" | "hand2" => CursorIcon::PointingHand,
        "text" | "xterm" => CursorIcon::Text,
        "vertical-text" => CursorIcon::VerticalText,
        "context-menu" => CursorIcon::ContextMenu,
        "help" | "question_arrow" => CursorIcon::Help,
        "progress" | "left_ptr_watch" => CursorIcon::Progress,
        "wait" | "watch" => CursorIcon::Wait,
        "cell" => CursorIcon::Cell,
        "crosshair" | "cross" => CursorIcon::Crosshair,
        "alias" => CursorIcon::Alias,
        "copy" => CursorIcon::Copy,
        "move" => CursorIcon::Move,
        "no-drop" => CursorIcon::NoDrop,
        "not-allowed" => CursorIcon::NotAllowed,
        "grab" => CursorIcon::Grab,
        "grabbing" => CursorIcon::Grabbing,
        "all-scroll" => CursorIcon::AllScroll,
        "col-resize" => CursorIcon::ResizeColumn,
        "row-resize" => CursorIcon::ResizeRow,
        "ew-resize" => CursorIcon::ResizeHorizontal,
        "ns-resize" => CursorIcon::ResizeVertical,
        "nesw-resize" => CursorIcon::ResizeNeSw,
        "nwse-resize" => CursorIcon::ResizeNwSe,
        "e-resize" => CursorIcon::ResizeEast,
        "se-resize" => CursorIcon::ResizeSouthEast,
        "s-resize" => CursorIcon::ResizeSouth,
        "sw-resize" => CursorIcon::ResizeSouthWest,
        "w-resize" => CursorIcon::ResizeWest,
        "nw-resize" => CursorIcon::ResizeNorthWest,
        "n-resize" => CursorIcon::ResizeNorth,
        "ne-resize" => CursorIcon::ResizeNorthEast,
        "zoom-in" => CursorIcon::ZoomIn,
        "zoom-out" => CursorIcon::ZoomOut,
        _ => return None,
    })
}

/// The pointer over terminal text. A link is a hand. A program that has the mouse gets the pointer it asked for,
/// else the arrow; while Shift is held the mouse selects text, so it is the I-beam again.
pub fn over_text(link: bool, mouse_mode: bool, shift: bool, asked: Option<CursorIcon>) -> CursorIcon {
    if link {
        CursorIcon::PointingHand
    } else if mouse_mode && shift {
        CursorIcon::Text
    } else if let Some(icon) = asked {
        icon
    } else if mouse_mode {
        CursorIcon::Default
    } else {
        CursorIcon::Text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_names_a_pointer_or_gives_it_back() {
        assert_eq!(parse(b"22;pointer"), Some(Some(CursorIcon::PointingHand)));
        assert_eq!(parse(b"22;text"), Some(Some(CursorIcon::Text)));
        assert_eq!(parse(b"22;default"), Some(None));
        assert_eq!(parse(b"22;"), Some(None));
        // Unknown names, the queries of kitty's longer form and hiding the pointer change nothing.
        for body in [&b"22;no-such-pointer"[..], b"22;?pointer,text", b"22;none", b"22;\xff", b"2;pointer", b"220;text"] {
            assert_eq!(parse(body), None, "{}", String::from_utf8_lossy(body));
        }
    }

    #[test]
    fn other_sequences_are_told_apart_at_once() {
        assert!(may_be_request(b"2"));
        assert!(may_be_request(b"22"));
        assert!(may_be_request(b"22;poin"));
        assert!(!may_be_request(b"8"));
        assert!(!may_be_request(b"2;"));
        assert!(!may_be_request(b"222"));
        assert!(!may_be_request(&[b"22;".to_vec(), vec![b'x'; 100]].concat()));
    }

    #[test]
    fn which_pointer_wins() {
        use CursorIcon::{Default, PointingHand, Text};
        // A shell: the I-beam. A program with the mouse: the arrow, and the I-beam while Shift selects.
        assert_eq!(over_text(false, false, false, None), Text);
        assert_eq!(over_text(false, false, true, None), Text);
        assert_eq!(over_text(false, true, false, None), Default);
        assert_eq!(over_text(false, true, true, None), Text);
        // What the program asked for, but not while Shift selects.
        assert_eq!(over_text(false, true, false, Some(PointingHand)), PointingHand);
        assert_eq!(over_text(false, true, true, Some(PointingHand)), Text);
        assert_eq!(over_text(false, false, false, Some(CursorIcon::Crosshair)), CursorIcon::Crosshair);
        // A link is a hand, whatever else is going on.
        for (mouse, shift) in [(false, false), (true, false), (true, true)] {
            assert_eq!(over_text(true, mouse, shift, Some(Text)), PointingHand);
        }
    }

    #[test]
    fn a_program_that_ended_loses_its_pointer_but_the_next_one_does_not() {
        let asked = Asked::default();
        asked.set(Some(CursorIcon::PointingHand));
        let seen = asked.count();
        asked.forget(seen);
        assert_eq!(asked.get(), None);
        asked.set(Some(CursorIcon::Grab));
        asked.forget(seen);
        assert_eq!(asked.get(), Some(CursorIcon::Grab));
    }
}
