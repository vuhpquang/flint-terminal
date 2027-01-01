//! Update checks against GitHub Releases, and installing a downloaded release.
//!
//! A release has the asset `Flint-X.Y.Z.zip` holding `Flint.app`, tagged `vX.Y.Z`
//! and marked Latest. An install has two halves, the same whether the user asked for it or Flint does it by itself:
//! `download` verifies the new app (bundle id, code signature, same signer) and leaves it in `update/` in the config
//! folder, where it waits; `put_in_place` verifies it again and swaps it in while Flint quits. So a running Flint is
//! never changed or stopped.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::Deserialize;

pub const REPO: &str = "vuhpquang/flint-terminal";
pub const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;
pub const BUNDLE_ID: &str = "com.vuhpquang.flint";
/// The app in a release file, and the name of one that waits.
const APP: &str = "Flint.app";
/// Only the Mac app replaces itself. Linux and Windows open the release page instead.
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
    let url = format!("{}/repos/{REPO}/releases/{which}", api_base());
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

/// GitHub's API. A debug build reads FLINT_TEST_FEED instead, to try an update against a local server.
fn api_base() -> String {
    if cfg!(debug_assertions) {
        if let Ok(feed) = std::env::var("FLINT_TEST_FEED") {
            return feed;
        }
    }
    "https://api.github.com".into()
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

/// Download and verify a release, and leave it waiting for `put_in_place`. Nothing about the running copy changes,
/// whatever happens here. One that waits already is used as it is.
///
/// The new app must satisfy the designated requirement of the running copy (the same
/// signing identity). GitHub alone is not trusted: a release by anyone else is refused.
pub fn download(release: &Release) -> Result<(), InstallError> {
    if !CAN_INSTALL {
        return Err(fail("unsupported", "Only the Mac app can update itself. Download the new version from the release page."));
    }
    let current = current_app_bundle().ok_or_else(|| fail("not_bundled", "This copy isn't running from Flint.app, so it can't update itself. Download the new version from the release page."))?;
    if !replaceable(&current) {
        return Err(fail("no_permission", "Flint can't replace the copy it runs from. Move Flint to Applications and try again."));
    }
    download_to(&waiting_dir(), release, &pinned_requirement(&current)?)
}

/// Swap the waiting version in, as the last thing before this process ends. Returns its version, or `None` when there
/// was nothing to do. It happens in one step: a failure leaves the copy that is there.
///
/// `asked`: the user wants it now. Otherwise another window of this copy (⌘N) still running means not yet: the last
/// one to quit does it. `allowed` has the last word on the version.
pub fn put_in_place(asked: bool, allowed: impl Fn(&str) -> bool) -> Result<Option<String>, InstallError> {
    if !CAN_INSTALL || !waiting_dir().exists() {
        return Ok(None);
    }
    let Some(current) = current_app_bundle() else { return Ok(None) };
    if !asked && in_use_by_others(&current) {
        return Ok(None);
    }
    swap_waiting(&waiting_dir(), &current, env!("CARGO_PKG_VERSION"), allowed)
}

/// Open the app again once this process is gone.
pub fn reopen() {
    let Some(app) = current_app_bundle() else { return };
    // FLINT_… settings of this run (a test copy's own folder) go with it; `open` starts from a clean environment.
    let kept: Vec<String> = std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .filter(|(name, _)| name.starts_with("FLINT_") && name != "FLINT_GITHUB_TOKEN")
        .flat_map(|(name, value)| ["--env".to_string(), format!("{name}={value}")])
        .collect();
    let script = r#"pid=$1; shift; while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done; exec /usr/bin/open "$@""#;
    let _ = Command::new("/bin/sh")
        .args(["-c", script, "flint-update", &std::process::id().to_string()])
        .args(kept)
        .arg(app)
        .spawn();
}

/// Where a verified new version waits until Flint quits.
fn waiting_dir() -> PathBuf {
    crate::settings::config_dir().join("update")
}

/// `download`, with its folder and the requirement given.
fn download_to(dir: &Path, release: &Release, requirement: &str) -> Result<(), InstallError> {
    let waiting = dir.join(APP);
    if version_of(&waiting).as_deref() == Some(release.version.as_str()) && verify(&waiting, requirement).is_ok() {
        return Ok(());
    }
    clear_leftovers(dir);
    let work = dir.join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| fail("extract", e.to_string()))?;
    let result = fetch(&work, release, requirement).and_then(|new_app| {
        let _ = std::fs::remove_dir_all(&waiting);
        std::fs::rename(new_app, &waiting).map_err(|e| fail("extract", e.to_string()))
    });
    let _ = std::fs::remove_dir_all(&work);
    // Goes only when it is empty, so when nothing waits.
    let _ = std::fs::remove_dir(dir);
    result
}

/// The release's `Flint.app`, downloaded into `work` and verified.
fn fetch(work: &Path, release: &Release, requirement: &str) -> Result<PathBuf, InstallError> {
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
    run("/usr/bin/ditto", &["-x", "-k", path_str(&zip), path_str(work)]).map_err(|e| fail("extract", e))?;
    let new_app = work.join(APP);
    if !new_app.is_dir() {
        return Err(fail("extract", "The download has no Flint.app in it, so nothing was installed. Try again later."));
    }
    verify(&new_app, requirement)?;
    // A file with another version in it would be offered, and installed, again and again.
    if version_of(&new_app).as_deref() != Some(release.version.as_str()) {
        return Err(fail("version", format!("The download isn't Flint {}, so nothing was installed. Try again later.", release.version)));
    }
    Ok(new_app)
}

/// Whether an app is Flint, unchanged since it was signed, and signed by the same identity as the running copy.
fn verify(app: &Path, requirement: &str) -> Result<(), InstallError> {
    let id = plist_value(app, "CFBundleIdentifier").map_err(|e| fail("bundle_id", e))?;
    if id != BUNDLE_ID {
        return Err(fail("bundle_id", "The download isn't Flint, so nothing was installed."));
    }
    run("/usr/bin/codesign", &["--verify", "--deep", "--strict", path_str(app)])
        .map_err(|e| fail("signature", format!("The new version's signature isn't valid, so nothing was installed ({e}).")))?;
    run("/usr/bin/codesign", &["--verify", "--deep", "--strict", &format!("-R={requirement}"), path_str(app)]).map_err(|_| {
        fail(
            "identity",
            "The new version isn't signed like this copy, so nothing was installed. Check the release page before you install it by hand.",
        )
    })
}

/// `put_in_place`, with its folders and the running version given.
fn swap_waiting(dir: &Path, current: &Path, running: &str, allowed: impl Fn(&str) -> bool) -> Result<Option<String>, InstallError> {
    let waiting = dir.join(APP);
    let Some(version) = version_of(&waiting) else { return Ok(None) };
    // The copy on disk may be newer than the running one: someone installed it by hand meanwhile. Never go back.
    let installed = version_of(current).unwrap_or_default();
    if !is_newer(&version, running) || !is_newer(&version, &installed) {
        let _ = std::fs::remove_dir_all(dir);
        return Ok(None);
    }
    if !allowed(&version) {
        return Ok(None);
    }
    // It may have waited for days: check it once more, against the copy it replaces.
    let result = pinned_requirement(current).and_then(|requirement| {
        verify(&waiting, &requirement)?;
        exchange(&waiting, current).map_err(|e| fail("install", format!("Flint couldn't be replaced ({e}).")))
    });
    // What is left there now is the old version, or one that can't be used.
    let _ = std::fs::remove_dir_all(dir);
    result.map(|()| Some(version))
}

/// Two folders change places in one step, so there is a whole app at `current` at every moment.
#[cfg(target_os = "macos")]
fn exchange(new: &Path, current: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let swap = |a: &Path, b: &Path| {
        let (a, b) = (std::ffi::CString::new(a.as_os_str().as_bytes())?, std::ffi::CString::new(b.as_os_str().as_bytes())?);
        // SAFETY: two C strings that outlive the call.
        match unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } {
            0 => Ok(()),
            _ => Err(std::io::Error::last_os_error()),
        }
    };
    match swap(new, current) {
        // Flint runs from another disk than its config folder: bring the new app there first.
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
            let near = current.with_file_name(format!(".Flint-update-{}", std::process::id()));
            let result = run("/usr/bin/ditto", &[path_str(new), path_str(&near)])
                .map_err(std::io::Error::other)
                .and_then(|()| swap(&near, current));
            let _ = std::fs::remove_dir_all(&near);
            result
        }
        result => result,
    }
}

#[cfg(not(target_os = "macos"))]
fn exchange(_new: &Path, _current: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Whether this user may replace the app: its folder and the app itself can be written to.
#[cfg(target_os = "macos")]
fn replaceable(app: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let writable = |p: &Path| {
        // SAFETY: a C string that outlives the call.
        std::ffi::CString::new(p.as_os_str().as_bytes()).is_ok_and(|p| unsafe { libc::access(p.as_ptr(), libc::W_OK) } == 0)
    };
    writable(app) && app.parent().is_some_and(writable)
}

#[cfg(not(target_os = "macos"))]
fn replaceable(_app: &Path) -> bool {
    false
}

/// Whether another process runs from this app: a window opened with ⌘N is one.
#[cfg(target_os = "macos")]
fn in_use_by_others(app: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let app = app.canonicalize().unwrap_or_else(|_| app.to_path_buf());
    let mut pids = vec![0 as libc::pid_t; 16_384];
    // SAFETY: both calls write at most the size they are given into buffers of that size.
    let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size_of_val(pids.as_slice()) as libc::c_int) };
    pids.truncate(count.max(0) as usize);
    pids.into_iter().filter(|pid| *pid > 0 && *pid as u32 != std::process::id()).any(|pid| {
        let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        let length = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
        length > 0 && Path::new(std::ffi::OsStr::from_bytes(&path[..length as usize])).starts_with(&app)
    })
}

#[cfg(not(target_os = "macos"))]
fn in_use_by_others(_app: &Path) -> bool {
    false
}

/// Remove downloads that were cut short: their folder is named after a process that is gone.
fn clear_leftovers(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let gone = entry.file_name().to_str().and_then(|n| n.parse::<i32>().ok()).is_some_and(|pid| !alive(pid));
        if gone {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(unix)]
fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only asks whether the process is there.
    unsafe { libc::kill(pid, 0) == 0 }
}

#[cfg(not(unix))]
fn alive(_pid: i32) -> bool {
    false
}

/// Whether `a` is a later version than `b`. A version that can't be read is older than every other.
pub fn is_newer(a: &str, b: &str) -> bool {
    match (semver::Version::parse(a), semver::Version::parse(b)) {
        (Ok(a), Ok(b)) => a > b,
        (Ok(_), Err(_)) => true,
        _ => false,
    }
}

/// The version an app bundle has, if it is there.
fn version_of(app: &Path) -> Option<String> {
    app.is_dir().then(|| plist_value(app, "CFBundleShortVersionString").ok()).flatten()
}

fn plist_value(app: &Path, key: &str) -> Result<String, String> {
    run_output("/usr/bin/plutil", &["-extract", key, "raw", path_str(&app.join("Contents/Info.plist"))]).map(|v| v.trim().to_string())
}

/// The designated requirement of the running copy, read from its signature.
fn pinned_requirement(app: &Path) -> Result<String, InstallError> {
    let out = Command::new("/usr/bin/codesign")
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

fn path_str(p: &Path) -> &str {
    p.to_str().unwrap_or_default()
}

fn run(cmd: &str, args: &[&str]) -> Result<(), String> {
    run_output(cmd, args).map(|_| ())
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

/// The two halves of an install, with real app bundles in a folder of their own.
#[cfg(all(test, target_os = "macos"))]
mod install_tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    /// What a copy signed by the right identity satisfies; ad-hoc signed test apps have only their bundle id.
    const ANY_FLINT: &str = "identifier \"com.vuhpquang.flint\"";

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("flint-install-test-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Folder(dir)
        }

        /// An app of that version, signed ad hoc, at `place`/Flint.app.
        fn app(&self, place: &str, version: &str, id: &str) -> PathBuf {
            let app = self.0.join(place).join(APP);
            std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
            let plist = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>{id}</string>\
                 <key>CFBundleExecutable</key><string>flint</string><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"
            );
            std::fs::write(app.join("Contents/Info.plist"), plist).unwrap();
            std::fs::copy("/usr/bin/true", app.join("Contents/MacOS/flint")).unwrap();
            run("/usr/bin/codesign", &["--force", "-s", "-", path_str(&app)]).unwrap();
            app
        }

        /// The release file of an app: a zip with Flint.app in it.
        fn zip(&self, app: &Path) -> Vec<u8> {
            let zip = self.0.join("release.zip");
            run("/usr/bin/ditto", &["-c", "-k", "--keepParent", path_str(app), path_str(&zip)]).unwrap();
            std::fs::read(zip).unwrap()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Answers one request with `body`, of which it claims `claimed` bytes.
    fn serve(status: &'static str, body: Vec<u8>, claimed: usize) -> String {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/Flint.zip", server.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut client, _) = server.accept().unwrap();
            let _ = client.read(&mut [0; 4096]);
            let _ = client.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {claimed}\r\nConnection: close\r\n\r\n").as_bytes());
            let _ = client.write_all(&body);
        });
        url
    }

    fn release(version: &str, asset_url: String) -> Release {
        Release { version: version.into(), notes: String::new(), asset_url }
    }

    fn code<T: std::fmt::Debug>(result: Result<T, InstallError>) -> &'static str {
        result.expect_err("it should have failed").code
    }

    #[test]
    fn a_download_waits_and_is_swapped_in_later() {
        let folder = Folder::new("whole");
        let current = folder.app("installed", "1.0.0", BUNDLE_ID);
        let zip = folder.zip(&folder.app("new", "1.1.0", BUNDLE_ID));
        let dir = folder.0.join("update");
        let url = serve("200 OK", zip.clone(), zip.len());

        download_to(&dir, &release("1.1.0", url), ANY_FLINT).unwrap();
        assert_eq!(version_of(&dir.join(APP)).as_deref(), Some("1.1.0"));
        assert_eq!(version_of(&current).as_deref(), Some("1.0.0"), "the running copy is not touched by the download");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "only the app is left");
        // It waits already, so the second time needs no server.
        download_to(&dir, &release("1.1.0", "http://127.0.0.1:1/".into()), ANY_FLINT).unwrap();

        // Ad-hoc signatures never match another build, so this swap goes without the identity check (tested below).
        exchange(&dir.join(APP), &current).unwrap();
        assert_eq!(version_of(&current).as_deref(), Some("1.1.0"));
        assert_eq!(version_of(&dir.join(APP)).as_deref(), Some("1.0.0"), "they changed places");
    }

    #[test]
    fn a_failed_download_leaves_the_running_app_alone() {
        let folder = Folder::new("failed");
        let current = folder.app("installed", "1.0.0", BUNDLE_ID);
        let zip = folder.zip(&folder.app("new", "1.1.0", BUNDLE_ID));
        let dir = folder.0.join("update");
        let try_url = |url: String| code(download_to(&dir, &release("1.1.0", url), ANY_FLINT));

        assert_eq!(try_url("http://127.0.0.1:1/Flint.zip".into()), "download");
        assert_eq!(try_url(serve("404 Not Found", vec![], 0)), "download");
        assert_eq!(try_url(serve("200 OK", zip[..zip.len() / 2].to_vec(), zip.len())), "download", "cut short");
        assert_eq!(try_url(serve("200 OK", b"not a zip".to_vec(), 9)), "extract");

        assert!(!dir.exists(), "nothing waits");
        assert!(swap_waiting(&dir, &current, "1.0.0", |_| true).unwrap().is_none());
        assert_eq!(version_of(&current).as_deref(), Some("1.0.0"));
        assert!(verify(&current, ANY_FLINT).is_ok());
    }

    #[test]
    fn only_flint_by_the_same_signer_is_taken() {
        let folder = Folder::new("refused");
        let current = folder.app("installed", "1.0.0", BUNDLE_ID);
        let dir = folder.0.join("update");
        let take = |app: &Path, version: &str, requirement: &str| {
            let zip = folder.zip(app);
            let url = serve("200 OK", zip.clone(), zip.len());
            code(download_to(&dir, &release(version, url), requirement))
        };
        let new = folder.app("new", "1.1.0", BUNDLE_ID);
        assert_eq!(take(&folder.app("other", "1.1.0", "com.example.other"), "1.1.0", ANY_FLINT), "bundle_id");
        assert_eq!(take(&new, "1.1.0", &pinned_requirement(&current).unwrap()), "identity");
        assert_eq!(take(&new, "1.2.0", ANY_FLINT), "version");
        std::fs::write(new.join("Contents/Info.plist"), std::fs::read_to_string(new.join("Contents/Info.plist")).unwrap() + " ").unwrap();
        assert_eq!(take(&new, "1.1.0", ANY_FLINT), "signature");
        assert!(!dir.join(APP).exists());

        // One that got there another way is refused at the swap too, and the installed copy stays.
        folder.app("update", "1.1.0", BUNDLE_ID);
        assert_eq!(code(swap_waiting(&dir, &current, "1.0.0", |_| true)), "identity");
        assert_eq!(version_of(&current).as_deref(), Some("1.0.0"));
        assert!(!dir.exists(), "what can't be used does not wait on");
    }

    #[test]
    fn a_waiting_version_is_swapped_in_only_when_it_is_newer_and_allowed() {
        let folder = Folder::new("newer");
        let current = folder.app("installed", "1.2.0", BUNDLE_ID);
        let dir = folder.0.join("update");
        folder.app("update", "1.3.0", BUNDLE_ID);
        assert!(swap_waiting(&dir, &current, "1.1.0", |_| false).unwrap().is_none());
        assert!(dir.join(APP).exists(), "not allowed now: it keeps waiting");
        // Installed by hand while 1.1.0 was running: 1.2.0 is there now, and 1.1.5 must not replace it.
        std::fs::remove_dir_all(&dir).unwrap();
        folder.app("update", "1.1.5", BUNDLE_ID);
        assert!(swap_waiting(&dir, &current, "1.1.0", |_| true).unwrap().is_none());
        assert_eq!(version_of(&current).as_deref(), Some("1.2.0"));
        assert!(!dir.exists());
    }

    #[test]
    fn an_app_in_use_is_noticed() {
        let folder = Folder::new("in-use");
        let app = folder.app("installed", "1.0.0", BUNDLE_ID);
        let exe = app.join("Contents/MacOS/flint");
        std::fs::copy("/bin/sleep", &exe).unwrap();
        run("/usr/bin/codesign", &["--force", "-s", "-", path_str(&app)]).unwrap();
        assert!(!in_use_by_others(&app));
        let mut other = Command::new(&exe).arg("20").spawn().unwrap();
        let noticed = (0..50).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            in_use_by_others(&app)
        });
        other.kill().unwrap();
        other.wait().unwrap();
        assert!(noticed);
        assert!(!in_use_by_others(&app));
    }

    #[test]
    fn an_app_in_a_folder_of_someone_else_is_not_replaceable() {
        let folder = Folder::new("rights");
        assert!(replaceable(&folder.app("installed", "1.0.0", BUNDLE_ID)));
        assert!(!replaceable(Path::new("/System/Applications/Utilities/Terminal.app")));
    }
}
