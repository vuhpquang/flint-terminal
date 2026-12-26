//! User settings, stored as JSON in the app's config folder.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::theme::ThemeMode;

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
