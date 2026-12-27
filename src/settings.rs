//! User settings, stored as JSON in the app's config folder.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::theme::ThemeMode;

/// Cursor shape for new panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CursorChoice {
    #[default]
    Block,
    Beam,
    Underline,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeMode,
    pub font_size: f32,
    /// Anonymous usage data to Pulse. On by default, a switch turns it off.
    pub share_usage: bool,
    /// `false`: no automatic update prompts. Manual "Check for Updates" still works.
    pub check_updates: bool,
    /// Unix seconds. No update prompt before this time.
    pub snoozed_until: i64,
    /// A version the user chose to skip. Only that version is hidden.
    pub skipped_version: Option<String>,
    /// Unix seconds of the last update check (manual or automatic).
    pub last_checked: i64,
    /// Random id of this install, sent with usage data. Never a hardware id.
    pub install_id: String,
    /// Version that last ran, to detect an update that was installed.
    pub last_version: String,
    /// Width of the tab sidebar in points.
    pub sidebar_width: f32,
    /// Family name of the terminal font; empty means the bundled JetBrains Mono Nerd Font Mono.
    pub font_family: String,
    /// Lines of scrollback kept per pane (applies to new panes).
    pub scrollback: usize,
    pub cursor: CursorChoice,
    /// Shell to start; empty means the login shell.
    pub shell: String,
    /// Copy the text as soon as a selection is made with the mouse.
    pub copy_on_select: bool,
    /// Option sends ESC + the key (Meta), so Alt+b / Alt+f work in shells. Off: Option types symbols.
    pub option_as_meta: bool,
    /// Middle click pastes the clipboard, as on Linux.
    pub middle_click_paste: bool,
    /// The cursor blinks when idle. Off: it stays solid.
    pub cursor_blink: bool,
    /// Play a short sound when a program rings the bell (at most once a second).
    pub bell_sound: bool,
    /// Command that opens a file from a `file:line` link. `{file}` and `{line}` are replaced;
    /// empty uses the default text editor. Run without a shell.
    pub editor: String,
    /// Secure keyboard entry (macOS): other apps cannot read the keys typed in Flint.
    pub secure_input: bool,
    /// Custom terminal colours; `None` keeps the theme's own.
    pub term_colors: Option<TermColorSettings>,
    /// Tell the user when a command that ran for a while finishes in a tab they are not looking at.
    pub notify_done: bool,
    /// Where the main window was: its outer position and inner size, in points. `None` on a first run.
    pub window: Option<WindowGeometry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Terminal colours as `#rrggbb` text: the foreground, the background and the 16 ANSI colours.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TermColorSettings {
    pub fg: String,
    pub bg: String,
    pub ansi: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemeMode::System,
            font_size: 13.0,
            share_usage: true,
            check_updates: true,
            snoozed_until: 0,
            skipped_version: None,
            last_checked: 0,
            install_id: uuid::Uuid::new_v4().to_string(),
            last_version: String::new(),
            sidebar_width: 212.0,
            font_family: String::new(),
            scrollback: 5_000,
            cursor: CursorChoice::default(),
            shell: String::new(),
            copy_on_select: true,
            option_as_meta: false,
            middle_click_paste: false,
            cursor_blink: true,
            bell_sound: true,
            editor: String::new(),
            secure_input: false,
            term_colors: None,
            notify_done: true,
            window: None,
        }
    }
}

pub fn config_dir() -> PathBuf {
    // FLINT_CONFIG_DIR isolates benchmark runs from the user's settings.
    if let Some(dir) = std::env::var_os("FLINT_CONFIG_DIR") {
        return PathBuf::from(dir);
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Flint")
}

fn path() -> PathBuf {
    config_dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read_to_string(path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let dir = config_dir();
        if std::fs::create_dir_all(&dir).is_ok() {
            if let Ok(json) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(path(), json);
            }
        }
    }
}
