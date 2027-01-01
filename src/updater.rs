//! Update checks against GitHub Releases, and installing a downloaded release.
//!
//! A release has the asset `Flint-X.Y.Z.zip` holding `Flint.app`, tagged `vX.Y.Z`
//! and marked Latest. The download is verified (bundle id, code signature) before the
//! running copy is replaced.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::Deserialize;

pub const REPO: &str = "vuhpquang/flint-terminal";
pub const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;
pub const BUNDLE_ID: &str = "com.vuhpquang.flint";
/// Only the Mac app swaps itself in place. Linux and Windows open the release page instead.
pub const CAN_INSTALL: bool = cfg!(target_os = "macos");

/// The GitHub release page of a version, for the platforms that install by hand.
pub fn release_page(version: &str) -> String {
    format!("https://github.com/{REPO}/releases/tag/v{version}")
}

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub asset_url: String,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    body: String,
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
}

/// The newest release if it is newer than this build, otherwise `None`.
pub fn check_latest() -> Result<Option<Release>, String> {
    let api = get_release("latest")?.ok_or("GitHub has no release of Flint. Try again later.")?;
    offer(api, env!("CARGO_PKG_VERSION"))
}

/// The release notes of a version, for What's New. `None` when it has no release (a build that is not out yet).
pub fn release_notes(version: &str) -> Result<Option<String>, String> {
    Ok(get_release(&format!("tags/v{version}"))?.map(|api| api.body))
}

/// One release from the GitHub API: `latest` or `tags/vX.Y.Z`. `None` when there is no such release.
fn get_release(which: &str) -> Result<Option<ApiRelease>, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/{which}");
    let mut req = ureq::get(&url)
        .config()
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "Flint");
    if let Ok(token) = std::env::var("FLINT_GITHUB_TOKEN") {
        req = req.header("Authorization", &format!("Bearer {token}"));
    }
    let mut answer = match req.call() {
        Ok(answer) => answer,
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(e) => return Err(format!("Couldn't reach GitHub ({e}). Check your connection and try again.")),
    };
    answer
        .body_mut()
        .read_json()
        .map(Some)
        .map_err(|e| format!("Couldn't read GitHub's answer ({e}). Try again later."))
}

/// The release as an offer, if it is newer than `current` and has a file for this platform.
fn offer(api: ApiRelease, current: &str) -> Result<Option<Release>, String> {
    let version = api.tag_name.trim_start_matches('v').to_string();
    let latest = semver::Version::parse(&version).map_err(|e| e.to_string())?;
    let current = semver::Version::parse(current).map_err(|e| e.to_string())?;
    if latest <= current {
        return Ok(None);
    }
    let Some(asset) = api.assets.iter().find(|a| is_own_asset(&a.name)) else {
        // Linux and Windows files are attached later than the Mac one, or not at all: nothing to offer yet.
        return if CAN_INSTALL { Err("The new version has no file for the Mac yet. Try again later.".into()) } else { Ok(None) };
    };
    Ok(Some(Release {
        version,
        asset_url: asset.browser_download_url.clone(),
        notes: api.body,
    }))
}

/// Whether a release file is the one this platform takes.
fn is_own_asset(name: &str) -> bool {
    if cfg!(target_os = "macos") {
        name.starts_with("Flint-") && name.ends_with(".zip")
    } else if cfg!(target_os = "windows") {
        name.ends_with("-windows-x86_64.zip")
    } else {
        name.ends_with("-linux-x86_64.tar.gz")
    }
}

/// A failed install. `code` is a fixed word safe to send to telemetry; `message` is for the UI only.
#[derive(Debug)]
pub struct InstallError {
    pub code: &'static str,
    pub message: String,
}

fn fail(code: &'static str, message: impl Into<String>) -> InstallError {
    InstallError { code, message: message.into() }
}

/// Download, verify and stage the release, then swap it in once this process exits.
/// Returns after the swap is scheduled; the caller should quit.
///
/// The new bundle must satisfy the designated requirement of the running copy (the same
/// signing identity). GitHub alone is not trusted: a release by anyone else is refused.
pub fn install(release: &Release) -> Result<(), InstallError> {
    if !CAN_INSTALL {
        return Err(fail("unsupported", "Only the Mac app can update itself. Download the new version from the release page."));
    }
    let current = current_app_bundle().ok_or_else(|| fail("not_bundled", "This copy isn't running from Flint.app, so it can't update itself. Download the new version from the release page."))?;
    let requirement = pinned_requirement(&current)?;

    let work = std::env::temp_dir().join(format!("flint-update-{}", release.version));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| fail("extract", e.to_string()))?;
    let zip = work.join("update.zip");

    let mut req = ureq::get(&release.asset_url)
        .config()
        .timeout_global(Some(Duration::from_secs(600)))
        .build()
        .header("User-Agent", "Flint");
    if let Ok(token) = std::env::var("FLINT_GITHUB_TOKEN") {
        req = req.header("Authorization", &format!("Bearer {token}"));
    }
    let unfinished = |e: ureq::Error| fail("download", format!("The download didn't finish ({e}). Try again."));
    let mut body = req.call().map_err(unfinished)?;
    let bytes = body
        .body_mut()
        .with_config()
        .limit(MAX_DOWNLOAD)
        .read_to_vec()
        .map_err(unfinished)?;
    std::fs::write(&zip, bytes).map_err(|e| fail("download", e.to_string()))?;

    // ditto keeps the signature and the executable bit; the zip crate would not.
    run("ditto", &["-x", "-k", path_str(&zip), path_str(&work)]).map_err(|e| fail("extract", e))?;
    let new_app = work.join("Flint.app");
    if !new_app.is_dir() {
        return Err(fail("extract", "The download has no Flint.app in it, so nothing was installed. Try again later."));
    }
    let id = run_output("plutil", &["-extract", "CFBundleIdentifier", "raw", path_str(&new_app.join("Contents/Info.plist"))])
        .map_err(|e| fail("bundle_id", e))?;
    if id.trim() != BUNDLE_ID {
        return Err(fail("bundle_id", "The download isn't Flint, so nothing was installed."));
    }
    run("codesign", &["--verify", "--deep", "--strict", path_str(&new_app)])
        .map_err(|e| fail("signature", format!("The new version's signature isn't valid, so nothing was installed ({e}).")))?;
    run("codesign", &["--verify", "--deep", "--strict", &format!("-R={requirement}"), path_str(&new_app)]).map_err(|_| {
        fail(
            "identity",
            "The new version isn't signed like this copy, so nothing was installed. Check the release page before you install it by hand.",
        )
    })?;

    schedule_swap(&current, &new_app).map_err(|e| fail("install", e))
}

/// The designated requirement of the running copy, read from its signature.
fn pinned_requirement(app: &Path) -> Result<String, InstallError> {
    let out = Command::new("codesign")
        .args(["-d", "-r-"])
        .arg(app)
        .output()
        .map_err(|e| fail("identity", e.to_string()))?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    // codesign prints "# designated => <requirement>".
    text.lines()
        .find_map(|l| l.split_once("designated => ").map(|(_, r)| r))
        .map(|r| r.trim().to_string())
        .filter(|r| !r.is_empty())
        .ok_or_else(|| fail("identity", "This copy has no signature to check the new version against. Download it from the release page."))
}

/// `Flint.app` that contains the running executable.
fn current_app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .map(Path::to_path_buf)
}

/// A helper shell waits for this process to exit, swaps the bundle and reopens it.
fn schedule_swap(current: &Path, new_app: &Path) -> Result<(), String> {
    let script = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done
rm -rf "$2" && mv "$3" "$2" && open "$2""#;
    Command::new("/bin/sh")
        .args(["-c", script, "flint-update", &std::process::id().to_string(), path_str(current), path_str(new_app)])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn path_str(p: &Path) -> &str {
    p.to_str().unwrap_or_default()
}

fn run(cmd: &str, args: &[&str]) -> Result<(), String> {
    let out = Command::new(cmd).args(args).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn run_output(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd).args(args).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::{ApiAsset, ApiRelease, offer};

    fn release(tag: &str, files: &[&str]) -> ApiRelease {
        let assets = files.iter().map(|n| ApiAsset { name: n.to_string(), browser_download_url: format!("https://example.com/{n}") });
        ApiRelease { tag_name: tag.into(), body: String::new(), assets: assets.collect() }
    }

    const ALL: &[&str] = &["flint-1.0.0-linux-x86_64.tar.gz", "flint-1.0.0-windows-x86_64.zip", "Flint-1.0.0.zip"];

    #[test]
    fn one_point_zero_is_newer_than_every_0_x() {
        for current in ["0.1.0", "0.2.5", "0.10.0", "0.99.99"] {
            let found = offer(release("v1.0.0", ALL), current).unwrap();
            assert_eq!(found.map(|r| r.version).as_deref(), Some("1.0.0"), "from {current}");
        }
        for current in ["1.0.0", "1.0.1", "1.10.0"] {
            assert!(offer(release("v1.0.0", ALL), current).unwrap().is_none(), "from {current}");
        }
        assert!(offer(release("v1.10.0", ALL), "1.9.0").unwrap().is_some());
        assert!(offer(release("v0.2.5", ALL), "1.0.0").unwrap().is_none());
    }

    #[test]
    fn a_release_without_this_platforms_file_is_not_offered() {
        let others: Vec<&str> = ALL.iter().copied().filter(|n| !super::is_own_asset(n)).collect();
        assert_eq!(others.len(), 2);
        match offer(release("v1.0.0", &others), "0.2.5") {
            Ok(found) => assert!(found.is_none() && !super::CAN_INSTALL),
            Err(_) => assert!(super::CAN_INSTALL),
        }
    }

    #[test]
    fn bundle_id_is_stable() {
        // Changing this would stop installed copies from accepting the update.
        assert_eq!(super::BUNDLE_ID, "com.vuhpquang.flint");
    }
}
