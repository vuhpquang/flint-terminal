//! The last session: tabs, their split layout, the folder of each pane, and the active tab.
//! Saved while Flint runs (when something changes) and on quit; restored at the next start.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Node {
    Pane { cwd: Option<String> },
    Split {
        vertical: bool,
        /// Share of `a`; sessions saved before resizing had none, so they get half.
        #[serde(default = "half")]
        ratio: f32,
        a: Box<Node>,
        b: Box<Node>,
    },
}

fn half() -> f32 {
    crate::layout::HALF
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_without_ratio_restores_as_half() {
        let json = r#"{"kind":"split","vertical":true,"a":{"kind":"pane","cwd":null},"b":{"kind":"pane","cwd":null}}"#;
        let node: Node = serde_json::from_str(json).expect("old session parses");
        match node {
            Node::Split { ratio, .. } => assert_eq!(ratio, 0.5),
            Node::Pane { .. } => panic!("expected a split"),
        }
    }
}
