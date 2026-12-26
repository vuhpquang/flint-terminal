//! Timing for performance work. Off unless `FLINT_PROFILE=1`.
//!
//! Prints one line every two seconds to stderr: frame time (p50, p95, max) over that
//! window, plus the startup and first-output timings. Nothing is written to disk.

use std::time::{Duration, Instant};

pub struct Profile {
    enabled: bool,
    process_start: Instant,
    first_frame_logged: bool,
    frames_ms: Vec<f64>,
    window_start: Instant,
    /// Milliseconds from a pane's spawn to its first output, for the panes that got one.
    first_output_ms: Vec<f64>,
}

impl Profile {
    pub fn from_env(process_start: Instant) -> Self {
        Profile {
            enabled: std::env::var_os("FLINT_PROFILE").is_some(),
            process_start,
            first_frame_logged: false,
            frames_ms: Vec::new(),
            window_start: Instant::now(),
            first_output_ms: Vec::new(),
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// One `update()` call. `tabs` and `panes` describe the state it drew.
    pub fn frame(&mut self, took: Duration, tabs: usize, panes: usize) {
        if !self.enabled {
            return;
        }
        if !self.first_frame_logged {
            self.first_frame_logged = true;
            eprintln!("[profile] startup_to_first_frame_ms={:.1}", self.process_start.elapsed().as_secs_f64() * 1000.0);
        }
        self.frames_ms.push(took.as_secs_f64() * 1000.0);
        if self.window_start.elapsed() >= Duration::from_secs(2) {
            self.flush(tabs, panes);
        }
    }

    pub fn first_output(&mut self, spawned: Instant) {
        if self.enabled {
            self.first_output_ms.push(spawned.elapsed().as_secs_f64() * 1000.0);
        }
    }

    fn flush(&mut self, tabs: usize, panes: usize) {
        let mut f = std::mem::take(&mut self.frames_ms);
        f.sort_by(|a, b| a.total_cmp(b));
        let pct = |p: f64| -> f64 {
            if f.is_empty() {
                0.0
            } else {
                f[((f.len() as f64 - 1.0) * p).round() as usize]
            }
        };
        let first = if self.first_output_ms.is_empty() {
            String::from("-")
        } else {
            let mut v = std::mem::take(&mut self.first_output_ms);
            v.sort_by(|a, b| a.total_cmp(b));
            format!("p50={:.0}ms max={:.0}ms n={}", v[v.len() / 2], v[v.len() - 1], v.len())
        };
        eprintln!(
            "[profile] tabs={tabs} panes={panes} frames={} update_ms p50={:.2} p95={:.2} max={:.2} first_output={first}",
            f.len(),
            pct(0.5),
            pct(0.95),
            pct(1.0),
        );
        self.window_start = Instant::now();
    }
}

/// A startup milestone, in milliseconds since the process started. Only with `FLINT_PROFILE=1`.
pub fn mark(process_start: Instant, label: &str) {
    if std::env::var_os("FLINT_PROFILE").is_some() {
        eprintln!("[profile] {label}_ms={:.1}", process_start.elapsed().as_secs_f64() * 1000.0);
    }
}

/// How long one operation on the UI thread took (for example, starting a shell). Only with
/// `FLINT_PROFILE=1`; prints each one, so keep it to rare operations.
pub fn duration(label: &str, took: std::time::Duration) {
    if std::env::var_os("FLINT_PROFILE").is_some() {
        eprintln!("[profile] {label}_ms={:.2}", took.as_secs_f64() * 1000.0);
    }
}
