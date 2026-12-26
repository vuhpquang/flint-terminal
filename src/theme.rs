//! Two themes, light and dark. Everything visible comes from here.

use alacritty_terminal::vte::ansi::{Color, NamedColor};
use egui::Color32;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            ThemeMode::System => system_dark,
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    /// Window and terminal background.
    pub bg: Color32,
    /// The focused pane's background, and the inactive panes' (the window colour).
    pub pane_active: Color32,
    pub pane_inactive: Color32,
    /// Cards and popups; a control track (segments, buttons).
    pub card: Color32,
    pub track: Color32,
    /// Sidebar background (a half step off `bg`).
    pub sidebar: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub border: Color32,
    pub hover: Color32,
    pub selected: Color32,
    /// The one accent: focus, cursor, the active tab mark.
    pub accent: Color32,
    /// The red dot: a tab that rang the bell or whose process ended.
    pub attention: Color32,
    pub selection: Color32,
    pub ansi: [Color32; 16],
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            Palette {
                dark,
                bg: rgb(0x0C0C0E),
                pane_active: rgb(0x16161A),
                pane_inactive: rgb(0x0C0C0E),
                card: rgb(0x1C1C21),
                track: rgb(0x26262C),
                sidebar: rgb(0x18181B),
                text: rgb(0xE8E8EA),
                muted: rgb(0x8E8E96),
                border: rgb(0x26262B),
                hover: rgb(0x222227),
                selected: rgb(0x2C2C33),
                accent: rgb(0xF2A65A),
                attention: rgb(0xFF5F57),
                selection: rgb(0x3A3A44),
                ansi: [
                    rgb(0x1E1E22), rgb(0xF7768E), rgb(0x9ECE6A), rgb(0xE0AF68),
                    rgb(0x7AA2F7), rgb(0xBB9AF7), rgb(0x7DCFFF), rgb(0xC0CAF5),
                    rgb(0x55555F), rgb(0xFF8FA3), rgb(0xB5E48C), rgb(0xF0C98A),
                    rgb(0x9DBBFF), rgb(0xD0AEFF), rgb(0x9EE3FF), rgb(0xE8E8EA),
                ],
            }
        } else {
            Palette {
                dark,
                bg: rgb(0xF2F2F4),
                pane_active: rgb(0xFFFFFF),
                pane_inactive: rgb(0xF2F2F4),
                card: rgb(0xFFFFFF),
                track: rgb(0xE6E6EB),
                sidebar: rgb(0xF6F6F7),
                text: rgb(0x1D1D1F),
                muted: rgb(0x6E6E76),
                border: rgb(0xE4E4E8),
                hover: rgb(0xEDEDF0),
                selected: rgb(0xE2E2E7),
                accent: rgb(0xB85C12),
                attention: rgb(0xE0443E),
                selection: rgb(0xC9DCF5),
                ansi: [
                    rgb(0x1D1D1F), rgb(0xC41E3A), rgb(0x2E7D32), rgb(0x9A6700),
                    rgb(0x1F5FBF), rgb(0x8E44AD), rgb(0x0E7490), rgb(0xD0D0D6),
                    rgb(0x6E6E76), rgb(0xE0443E), rgb(0x3A9A48), rgb(0xB8860B),
                    rgb(0x3B7DDD), rgb(0xA855C8), rgb(0x1B8FAF), rgb(0x1D1D1F),
                ],
            }
        }
    }

    /// Terminal default foreground / background.
    pub fn term_fg(&self) -> Color32 {
        self.text
    }
    pub fn term_bg(&self) -> Color32 {
        self.bg
    }

    /// Resolve an alacritty colour to a concrete colour in this theme.
    pub fn resolve(&self, color: Color) -> Color32 {
        match color {
            Color::Spec(c) => Color32::from_rgb(c.r, c.g, c.b),
            Color::Indexed(i) => self.indexed(i as usize),
            Color::Named(n) => match n {
                NamedColor::Foreground | NamedColor::BrightForeground | NamedColor::Cursor => self.term_fg(),
                NamedColor::Background => self.term_bg(),
                NamedColor::DimForeground => self.muted,
                other => match named_index(other) {
                    Some(i) => self.ansi[i],
                    None => self.term_fg(),
                },
            },
        }
    }

    fn indexed(&self, i: usize) -> Color32 {
        if i < 16 {
            return self.ansi[i];
        }
        if i < 232 {
            let i = i - 16;
            let level = |v: usize| if v == 0 { 0 } else { (55 + v * 40) as u8 };
            return Color32::from_rgb(level(i / 36), level((i / 6) % 6), level(i % 6));
        }
        let g = (8 + (i - 232) * 10) as u8;
        Color32::from_rgb(g, g, g)
    }
}

fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

fn named_index(n: NamedColor) -> Option<usize> {
    use NamedColor::*;
    Some(match n {
        Black | DimBlack => 0,
        Red | DimRed => 1,
        Green | DimGreen => 2,
        Yellow | DimYellow => 3,
        Blue | DimBlue => 4,
        Magenta | DimMagenta => 5,
        Cyan | DimCyan => 6,
        White | DimWhite => 7,
        BrightBlack => 8,
        BrightRed => 9,
        BrightGreen => 10,
        BrightYellow => 11,
        BrightBlue => 12,
        BrightMagenta => 13,
        BrightCyan => 14,
        BrightWhite => 15,
        _ => return None,
    })
}
