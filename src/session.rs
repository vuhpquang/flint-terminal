//! The last session: tabs, their split layout, the folder of each pane, and the active tab.
//! Saved while Flint runs (when something changes) and on quit; restored at the next start.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Node {
    Pane { cwd: Option<String> },
    Split { vertical: bool, a: Box<Node>, b: Box<Node> },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TabState {
    pub title: Option<String>,
    pub layout: Node,
    /// Index of the focused pane, counted from the left/top in layout order.
    pub focused: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<TabState>,
    pub active: usize,
}

fn path() -> PathBuf {
    crate::settings::config_dir().join("session.json")
}

impl Session {
    pub fn load() -> Option<Session> {
        let text = std::fs::read_to_string(path()).ok()?;
        let session: Session = serde_json::from_str(&text).ok()?;
        (!session.tabs.is_empty()).then_some(session)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn save_if_changed(&self, last: &mut String) {
        let json = self.to_json();
        if json != *last {
            let dir = crate::settings::config_dir();
            if std::fs::create_dir_all(&dir).is_ok() {
                let _ = std::fs::write(path(), &json);
            }
            *last = json;
        }
    }
}
