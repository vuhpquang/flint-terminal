//! Anonymous usage data to Pulse (https://pulse.vuhpquang.com), when the user allows it.
//! Events queue in memory and are sent at most once a minute, from a background thread.
//! Nothing identifying is sent: no paths, commands, names or terminal content.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::util::iso_now;

const ENDPOINT: &str = "https://pulse.vuhpquang.com/e";
const SOURCE: &str = "flint-terminal";
const FLUSH_EVERY: Duration = Duration::from_secs(60);

pub struct Telemetry {
    queue: Vec<Value>,
    last_flush: Instant,
    client: Value,
}

impl Telemetry {
    pub fn new(install_id: &str) -> Self {
        Telemetry {
            queue: Vec::new(),
            last_flush: Instant::now(),
            client: json!({
                "id": install_id,
                "version": env!("CARGO_PKG_VERSION"),
                "os": std::env::consts::OS,
                "osVersion": os_version(),
                "arch": std::env::consts::ARCH,
                "locale": std::env::var("LANG").unwrap_or_default(),
            }),
        }
    }

    /// Queue an event. `enabled` is the user's switch; when off, nothing is kept.
    pub fn record(&mut self, enabled: bool, name: &str, props: Value) {
        // Benchmark runs never report.
        if !enabled || self.queue.len() >= 500 || std::env::var_os("FLINT_NO_TELEMETRY").is_some() {
            return;
        }
        self.queue.push(json!({ "name": name, "at": iso_now(), "props": props }));
    }

    /// Send the queue if a minute has passed (or `force`), in the background.
    pub fn maybe_flush(&mut self, force: bool) {
        if self.queue.is_empty() || (!force && self.last_flush.elapsed() < FLUSH_EVERY) {
            return;
        }
        self.last_flush = Instant::now();
        let body = json!({ "source": SOURCE, "client": self.client, "events": self.queue }).to_string();
        self.queue.clear();
        std::thread::spawn(move || post(&body));
    }
}

fn post(body: &str) {
    let _ = ureq::post(ENDPOINT)
        .config()
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .header("Content-Type", "text/plain")
        .send(body);
}

fn os_version() -> String {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_default()
    }
    #[cfg(target_os = "linux")]
    {
        // VERSION_ID from /etc/os-release, e.g. "24.04" on Ubuntu.
        std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find_map(|l| l.strip_prefix("VERSION_ID="))
                    .map(|v| v.trim_matches('"').to_string())
            })
            .unwrap_or_default()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        String::new()
    }
}
