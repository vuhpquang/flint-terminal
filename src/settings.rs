//! User settings, stored as JSON in the app's config folder.

use std::path::{Path, PathBuf};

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
    /// An update a background check finds is downloaded and used from the next start. Only while `check_updates` is on.
    pub auto_install: bool,
    /// A version that could not be installed that way: it is offered instead.
    pub failed_version: Option<String>,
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
            auto_install: false,
            failed_version: None,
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

const FILE: &str = "settings.json";

impl Settings {
    pub fn load() -> Self {
        Settings::load_from(&config_dir())
    }

    fn load_from(dir: &Path) -> Self {
        std::fs::read_to_string(dir.join(FILE))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        self.save_to(&config_dir());
    }

    fn save_to(&self, dir: &Path) {
        if std::fs::create_dir_all(dir).is_ok() {
            if let Ok(json) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(dir.join(FILE), json);
            }
        }
    }

    /// Whether Flint may put this version in place without being asked.
    pub fn installs_by_itself(&self, version: &str) -> bool {
        crate::updater::CAN_INSTALL
            && self.check_updates
            && self.auto_install
            && self.skipped_version.as_deref() != Some(version)
            && self.failed_version.as_deref() != Some(version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updater::CAN_INSTALL;

    #[test]
    fn updates_are_installed_by_themselves_only_when_switched_on() {
        let mut s = Settings::default();
        assert!(s.check_updates && !s.auto_install, "off by default");
        assert!(!s.installs_by_itself("1.2.0"));
        s.auto_install = true;
        assert_eq!(s.installs_by_itself("1.2.0"), CAN_INSTALL);
        s.check_updates = false;
        assert!(!s.installs_by_itself("1.2.0"), "not while automatic checks are off");
        s.check_updates = true;
        s.skipped_version = Some("1.2.0".into());
        s.failed_version = Some("1.3.0".into());
        assert!(!s.installs_by_itself("1.2.0") && !s.installs_by_itself("1.3.0"));
        assert_eq!(s.installs_by_itself("1.4.0"), CAN_INSTALL);
    }

    #[test]
    fn the_switch_is_kept_and_older_settings_have_it_off() {
        let dir = std::env::temp_dir().join(format!("flint-settings-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Settings { auto_install: true, check_updates: false, ..Settings::default() }.save_to(&dir);
        let s = Settings::load_from(&dir);
        assert!(s.auto_install && !s.check_updates, "its value stays while the checks are off");
        std::fs::write(dir.join(FILE), r#"{"check_updates":true,"last_version":"1.1.0"}"#).unwrap();
        let s = Settings::load_from(&dir);
        assert!(!s.auto_install && s.last_version == "1.1.0");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
