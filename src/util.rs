//! Small helpers: time, working directory, git branch.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// UTC timestamp as `2026-12-26T07:00:00.000Z`, for usage events.
pub fn iso_now() -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let secs = ms.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60,
        ms.rem_euclid(1000)
    )
}

/// Whether a terminal-supplied text may be opened as a link: http or https only, with no
/// whitespace or control characters. Every caller of `open_url` goes through this check.
pub fn url_allowed(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Open a web link in the default browser. The text comes from the terminal, so it is checked by
/// `url_allowed` first (file:, custom schemes and anything with control characters are refused).
/// The URL is passed as one argument, never through a shell.
pub fn open_url(url: &str) {
    if !url_allowed(url) {
        return;
    }
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    // rundll32 opens the URL with the default browser; no shell (cmd.exe) reads the text.
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
}

/// Play the bell sound, without waiting for it. Linux uses the desktop's sound theme when it is there.
pub fn play_bell() {
    #[cfg(target_os = "macos")]
    let cmd: Option<(&str, &[&str])> = Some(("afplay", &["/System/Library/Sounds/Tink.aiff"]));
    #[cfg(target_os = "linux")]
    let cmd: Option<(&str, &[&str])> = Some(("canberra-gtk-play", &["-i", "bell"]));
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let cmd: Option<(&str, &[&str])> = None;
    if let Some((prog, args)) = cmd {
        let (prog, args) = (prog.to_string(), args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        // A thread waits for the player so no zombie process is left behind.
        std::thread::spawn(move || {
            let _ = std::process::Command::new(prog).args(args).status();
        });
    }
}

/// A system notification. Sent without waiting; nothing is shown when the system refuses it.
pub fn notify(title: &str, body: &str) {
    #[cfg(target_os = "macos")]
    {
        // AppleScript strings: escape the backslash and the double quote.
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!("display notification \"{}\" with title \"{}\"", esc(body), esc(title));
        std::thread::spawn(move || {
            let _ = std::process::Command::new("osascript").arg("-e").arg(script).status();
        });
    }
    #[cfg(target_os = "linux")]
    {
        let (title, body) = (title.to_string(), body.to_string());
        std::thread::spawn(move || {
            let _ = std::process::Command::new("notify-send").arg(title).arg(body).status();
        });
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let _ = (title, body);
}

// Secure keyboard entry on macOS: while on, other apps cannot read the keys typed in Flint.
// The system turns it off when Flint is not the frontmost app. Nothing elsewhere.
#[cfg(target_os = "macos")]
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn EnableSecureEventInput() -> i32;
    fn DisableSecureEventInput() -> i32;
}

/// Turn secure keyboard entry on or off (see above).
pub fn set_secure_input(on: bool) {
    #[cfg(target_os = "macos")]
    // SAFETY: both functions take no arguments and only change a process-wide input flag.
    unsafe {
        if on {
            EnableSecureEventInput();
        } else {
            DisableSecureEventInput();
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = on;
}

/// Open a file from a `file:line` link. `template` is the user's editor command (`{file}` and
/// `{line}` replaced, no shell); empty means the default text editor. The file path is checked
/// by the caller to be an existing file.
pub fn open_in_editor(path: &Path, line: Option<u32>, template: &str) {
    let file = path.to_string_lossy().to_string();
    if template.trim().is_empty() {
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open").arg("-t").arg(path).spawn();
        #[cfg(target_os = "linux")]
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
        return;
    }
    let line = line.unwrap_or(1).to_string();
    let mut words: Vec<String> = template.split_whitespace().map(|w| w.replace("{file}", &file).replace("{line}", &line)).collect();
    if !template.contains("{file}") {
        words.push(file);
    }
    if let Some((prog, args)) = words.split_first() {
        let _ = std::process::Command::new(prog).args(args).spawn();
    }
}

/// Show a file in Finder (macOS), or its folder elsewhere.
pub fn reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
    #[cfg(target_os = "linux")]
    if let Some(dir) = path.parent() {
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let _ = path;
}

/// Working directory of a process.
pub fn cwd_of(pid: u32) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
    }
    #[cfg(target_os = "macos")]
    {
        native::cwd(pid)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = pid;
        None
    }
}

/// Current git branch (or short commit) of the repository containing `dir`.
pub fn git_branch(dir: &Path) -> Option<String> {
    let mut cur = Some(dir);
    while let Some(d) = cur {
        let dot_git = d.join(".git");
        if dot_git.is_dir() {
            let head = std::fs::read_to_string(dot_git.join("HEAD")).ok()?;
            let head = head.trim();
            return Some(match head.strip_prefix("ref: refs/heads/") {
                Some(branch) => branch.to_string(),
                None => head.chars().take(7).collect(),
            });
        }
        cur = d.parent();
    }
    None
}

/// Last path component, with `~` for the home folder.
pub fn short_name(path: &Path) -> String {
    if let Some(home) = dirs::home_dir() {
        if path == home {
            return "~".into();
        }
    }
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "/".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_time_has_utc_shape() {
        let s = iso_now();
        assert_eq!(s.len(), 24, "{s}");
        assert!(s.ends_with('Z') && s.as_bytes()[10] == b'T', "{s}");
        assert!(s.starts_with("20"), "{s}");
    }

    #[test]
    fn git_branch_reads_head() {
        let dir = std::env::temp_dir().join(format!("flint-git-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/feat/x\n").unwrap();
        let sub = dir.join("a/b");
        std::fs::create_dir_all(&sub).unwrap();
        assert_eq!(git_branch(&sub).as_deref(), Some("feat/x"));
        std::fs::write(dir.join(".git/HEAD"), "3f2a9c1d00aa\n").unwrap();
        assert_eq!(git_branch(&dir).as_deref(), Some("3f2a9c1"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn short_name_uses_last_component() {
        assert_eq!(short_name(Path::new("/Users/x/Work/api")), "api");
        assert_eq!(short_name(Path::new("/")), "/");
    }
}

/// Name of the process group leader in the terminal's foreground, read straight from the
/// PTY master. `None` when the shell itself is in front or it cannot be read.
pub fn foreground_program(master_fd: i32, shell_pid: u32) -> Option<String> {
    #[cfg(unix)]
    {
        // SAFETY: tcgetpgrp only reads the terminal's foreground group; a stale fd just fails.
        let pgid = unsafe { libc::tcgetpgrp(master_fd) };
        if pgid <= 0 || pgid as u32 == shell_pid {
            return None;
        }
        process_name(pgid as u32)
    }
    #[cfg(not(unix))]
    {
        let _ = (master_fd, shell_pid);
        None
    }
}

/// Short name of a process (at most 16 characters on macOS).
#[cfg_attr(windows, allow(dead_code))]
pub fn process_name(pid: u32) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        native::name(pid)
    }
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string(format!("/proc/{pid}/comm")).ok().map(|s| s.trim().to_string())
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = pid;
        None
    }
}

/// The shell of a pane: the pane's process, or the child it forked when that process is `login`. `login` runs as
/// root, so its name can't be read; a shell set in Settings runs as the user and is the pane's process itself.
pub fn shell_of(pane_pid: u32) -> u32 {
    #[cfg(target_os = "macos")]
    {
        match native::name(pane_pid) {
            Some(name) if name != "login" => pane_pid,
            _ => native::first_child(pane_pid).unwrap_or(pane_pid),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        pane_pid
    }
}

#[cfg(target_os = "macos")]
mod native {
    use std::ffi::{CStr, c_int, c_void};
    use std::path::PathBuf;

    // libproc, from libSystem. No process is spawned: this is a kernel query.
    unsafe extern "C" {
        fn proc_listchildpids(ppid: c_int, buffer: *mut c_void, buffersize: c_int) -> c_int;
        fn proc_pidinfo(pid: c_int, flavor: c_int, arg: u64, buffer: *mut c_void, buffersize: c_int) -> c_int;
        fn proc_name(pid: c_int, buffer: *mut c_void, buffersize: u32) -> c_int;
    }

    const PROC_PIDVNODEPATHINFO: c_int = 9;
    /// `struct proc_vnodepathinfo`: two `vnode_info_path` (cwd, root), each 152 + 1024 bytes.
    const VNODE_PATH_INFO_LEN: usize = 2 * (152 + 1024);
    /// The current directory's path starts after its 152-byte `vnode_info`.
    const CWD_PATH_OFFSET: usize = 152;
    const MAXPATHLEN: usize = 1024;

    /// The first child process of `pid`: the shell, when `login` forks it instead of replacing itself.
    pub fn first_child(pid: u32) -> Option<u32> {
        let mut buf = [0 as c_int; 32];
        // SAFETY: the kernel writes at most the buffer's bytes of pids.
        let n = unsafe { proc_listchildpids(pid as c_int, buf.as_mut_ptr() as *mut c_void, (buf.len() * 4) as c_int) };
        if n <= 0 {
            return None;
        }
        buf.iter().find(|p| **p > 0).map(|p| *p as u32)
    }

    pub fn cwd(pid: u32) -> Option<PathBuf> {
        let mut buf = vec![0u8; VNODE_PATH_INFO_LEN];
        // SAFETY: the buffer is exactly the size of the struct the kernel fills.
        let n = unsafe {
            proc_pidinfo(
                pid as c_int,
                PROC_PIDVNODEPATHINFO,
                0,
                buf.as_mut_ptr() as *mut c_void,
                VNODE_PATH_INFO_LEN as c_int,
            )
        };
        if n <= 0 {
            return None;
        }
        let path = &buf[CWD_PATH_OFFSET..CWD_PATH_OFFSET + MAXPATHLEN];
        let s = CStr::from_bytes_until_nul(path).ok()?.to_str().ok()?;
        (!s.is_empty()).then(|| PathBuf::from(s))
    }

    pub fn name(pid: u32) -> Option<String> {
        let mut buf = [0u8; 64];
        // SAFETY: proc_name writes at most buffersize bytes, NUL-terminated.
        let n = unsafe { proc_name(pid as c_int, buf.as_mut_ptr() as *mut c_void, buf.len() as u32) };
        if n <= 0 {
            return None;
        }
        CStr::from_bytes_until_nul(&buf).ok()?.to_str().ok().map(str::to_string)
    }
}

#[cfg(test)]
mod cwd_tests {
    // A forked child is looked for through libproc, which only exists on macOS.
    #[cfg(target_os = "macos")]
    #[test]
    fn only_login_is_stepped_over_to_find_the_shell() {
        let mut child = std::process::Command::new("sleep").arg("5").spawn().unwrap();
        let me = std::process::id();
        // Our own children are found from our pid; the child is the first pid listed.
        let found = super::native::first_child(me);
        // This process is not `login`: what it runs is a program in the pane, not the pane's shell.
        let shell = super::shell_of(me);
        child.kill().ok();
        child.wait().ok();
        assert!(found.is_some_and(|pid| pid != me), "a child of this process should be found");
        assert_eq!(shell, me);
    }

    // cwd_of reads /proc or libproc; Windows has no such lookup yet.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn cwd_of_reads_this_process_directory() {
        let here = std::env::current_dir().unwrap();
        assert_eq!(super::cwd_of(std::process::id()).as_deref(), Some(here.as_path()));
    }
}

#[cfg(test)]
mod url_tests {
    use super::url_allowed;

    #[test]
    fn only_plain_web_links_are_allowed() {
        assert!(url_allowed("https://example.com/a?b=c"));
        assert!(url_allowed("http://localhost:8080"));
        assert!(!url_allowed("file:///etc/passwd"));
        assert!(!url_allowed("-psomething"));
        assert!(!url_allowed("javascript:alert(1)"));
        assert!(!url_allowed("https://example.com/\x07bell"));
        assert!(!url_allowed("https://example.com/ with space"));
        assert!(!url_allowed("https://example.com/\nnext"));
    }
}
