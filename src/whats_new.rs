//! When What's New opens by itself: once after an update, never on the first run. The version whose notes were
//! shown last has a file of its own (`whats-new` in the config folder): `settings.json` is written by every window,
//! also by one that still runs the version before, and that one would take the record away.

use std::path::{Path, PathBuf};

/// The record of one config folder.
pub struct Seen(PathBuf);

impl Seen {
    pub fn new(config: &Path) -> Self {
        Seen(config.join("whats-new"))
    }

    /// At every start: whether the notes of `current` have not been shown yet. `last_version` is the version that ran
    /// before this start, empty on a first run; it stands in for the record, which Flint keeps since 1.2.0.
    pub fn is_due(&self, current: &str, last_version: &str) -> bool {
        let seen = std::fs::read_to_string(&self.0).map(|s| s.trim().to_string()).unwrap_or_default();
        let before = if seen.is_empty() { last_version } else { &seen };
        let due = !before.is_empty() && crate::updater::is_newer(current, before);
        if seen.is_empty() {
            // Still due at the next start if the notes can't be shown in this one (no connection).
            self.record(if due { before } else { current });
        }
        due
    }

    /// The notes of `version` were shown.
    pub fn record(&self, version: &str) {
        if let Some(dir) = self.0.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&self.0, version);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_record(name: &str, test: impl FnOnce(Seen)) {
        let dir = std::env::temp_dir().join(format!("flint-whats-new-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        test(Seen::new(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_first_run_records_silently() {
        with_record("first", |seen| {
            assert!(!seen.is_due("1.2.0", ""));
            assert!(!seen.is_due("1.2.0", "1.2.0"), "nor at the next start");
            assert!(seen.is_due("1.3.0", "1.2.0"), "the next version is an update");
        });
    }

    #[test]
    fn an_update_from_a_version_without_the_record_is_due_once() {
        with_record("old", |seen| {
            assert!(seen.is_due("1.2.0", "1.1.0"));
            // Not shown (no connection): the settings say 1.2.0 ran, and it is still due.
            assert!(seen.is_due("1.2.0", "1.2.0"));
            seen.record("1.2.0");
            assert!(!seen.is_due("1.2.0", "1.2.0"), "shown once, not after a restart");
        });
    }

    #[test]
    fn every_new_version_is_due_once_and_an_older_one_never() {
        with_record("next", |seen| {
            seen.record("1.9.0");
            assert!(seen.is_due("1.10.0", "1.9.0"));
            seen.record("1.10.0");
            assert!(!seen.is_due("1.10.0", "1.10.0"));
            assert!(!seen.is_due("1.9.0", "1.10.0"), "went back");
            assert!(!seen.is_due("1.10.0", "1.9.0"), "and forth again");
            assert!(seen.is_due("1.10.1", "1.10.0"));
        });
    }
}
