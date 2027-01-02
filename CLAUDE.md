# Flint Terminal — notes for Claude

A minimal, fast terminal app for macOS (first), Linux (Ubuntu) and Windows (x86_64 both). A vertical tab sidebar,
split panes, and a red dot for tabs that need attention. Built for running Claude Code and simple
shells. Repo `vuhpquang/flint-terminal` (public), branch `main` (= release branch). Bundle id
`com.vuhpquang.flint`. The hub is `software-team`; this repo is a submodule of it.

Asked for, not started: `docs/backlog.md`. The UI was settled on a Claude artifact (hub rule `design.md`).
Features deliberately left out of v0.1: workspaces, pinned tabs, tab search, SuperNode, Process
Monitor, Agent Monitor. Do not add them without the owner asking.

**English only** (owner, 2027-01-01): every text of the app, the installers, the scripts and the docs; no other languages and no language setting (`src/english.rs` fails on a Vietnamese letter).

## Stack
Rust 2024, `eframe`/`egui` 0.33 (UI, one GPU-backed window), `alacritty_terminal` 0.25 (VT parser and
grid, PTY loop), `ureq` (GitHub API, Pulse), `semver`, `serde_json`.

## Commands
- `cargo run` — run the debug build.
- `cargo test` — unit tests (layout, keys, time, git branch, updates, What's New, English only). On the Mac they also download,
  verify and swap small app bundles of their own, signed ad hoc.
- Pictures without a window over anyone's work: `FLINT_SNAPSHOT=out.png FLINT_CONFIG_DIR=<empty folder> FLINT_NO_TELEMETRY=1
  target/debug/flint` saves the window after 4 s and quits. Add `FLINT_SHOW_SETTINGS=1 FLINT_SETTINGS_PAGE=about`, `FLINT_SHOW_UPDATE=1`,
  `FLINT_SHOW_WHATS_NEW=1`, `FLINT_SHOW_QUIT=1`; light or dark is `{"theme":"dark"}` in that folder's `settings.json`.
  `FLINT_SNAPSHOT_AFTER=secs` waits longer. Debug builds also type and click: `FLINT_TEST_TYPE="3:ls\r|5:\e"`,
  `FLINT_TEST_CLICK="4:900,500"` and `FLINT_TEST_MOVE="3:900,500"` (several with `|`; a double click is two). `FLINT_TEST_SCALE=1` draws as on
  a screen without Retina: look at thin lines there too. A snapshot can't show the mouse pointer, so its name is printed to stderr.
  The What's New card: `{"last_version":"1.0.0"}` and no `whats-new` file.
- An update for real, without a release: two debug builds in signed bundles with different versions, and a local server that
  answers like GitHub's API (`FLINT_TEST_FEED=http://127.0.0.1:port`, debug builds only). Start the copy with `open -n -g --env …`
  (snapshot variables too, so that nothing shows), never the installed one, and always with its own `FLINT_CONFIG_DIR`.
- `scripts/bundle.sh X.Y.Z` — release build wrapped in `dist/Flint.app`, signed with the stable
  `Flint Self-Signed` identity (create it once: `~/.config/flint-signing/`, see Gotchas).
- Preview (owner's copy, nothing released): `DRY_RUN=1 INSTALL=1 scripts/release.sh X.Y.Z notes.md`.
- `scripts/third-party-notices.py` — rewrites `THIRD-PARTY-NOTICES.txt` (licences of the crates and the font; it ships in
  the app, the Linux and the Windows packages). Run it after a change in `Cargo.lock` and commit the result.
- Release (only when the owner asks): `scripts/release.sh X.Y.Z notes.md` (`PUBLISH=0` at the office),
  then `scripts/release-linux.sh vX.Y.Z` (builds the Linux tar.gz and .deb in Actions, attaches them).
- Windows: `scripts/release-windows.sh vX.Y.Z` builds `flint-X.Y.Z-windows-x86_64.zip` in Actions (`windows.yml`) and attaches it;
  `scripts/install-windows.ps1` is the user installer. Windows keys: Ctrl+Shift where the Mac says ⌘.

## Layout
- `src/main.rs` — window setup.
- `src/app.rs` — `FlintApp`: tabs, shortcuts, sidebar, settings window, update offer, usage events.
- `src/about.rs` — the About page and the update button it shares with Settings → Updates. Copyright years are here and in `scripts/Info.plist.in`.
- `src/menu.rs` — the Mac app menu (About, Check for Updates…, Settings…, Quit), changed from winit's default one.
- `src/widgets.rs` — Flint's own controls. `row` takes a title and at most one sentence behind an (i); `row_detail` has a second line, for data only.
- `src/pane.rs` — one terminal: shell on a PTY, events forwarded to the UI thread.
- `src/layout.rs` — split tree of a tab (pure, unit-tested).
- `src/render.rs` — paints the cell grid; text in runs of same-style cells, underlines and strikethrough as quads on whole pixels (`Lines`).
- `src/accents.rs` — puts a letter and its separate accents together (macOS file names), for drawing only (pure, unit-tested).
- `src/fonts.rs` — the terminal font in four styles (`Faces`): the bundled one, or the faces of the family chosen in Settings.
- `src/pointer.rs` — which mouse pointer a pane shows, and the one its program asked for with OSC 22 (pure, unit-tested).
- `src/kitty.rs` — pictures (kitty graphics protocol): `Filter` takes APC sequences out of the PTY stream (and reads OSC 22 on the way, leaving it in), `Store` holds images and placements, `draw` paints them.
- `src/keys.rs` — egui key → terminal bytes (pure, unit-tested).
- `src/theme.rs` — the two palettes (light, dark) and the ANSI colours.
- `src/settings.rs` — JSON settings in the config folder (`~/Library/Application Support/Flint`).
- `src/updater.rs` — GitHub Releases check; `download` verifies a release and leaves it in `update/` in the config folder,
  `put_in_place` swaps it in while Flint quits.
- `src/whats_new.rs` — whether What's New is due after an update (the `whats-new` file in the config folder).
- `src/telemetry.rs` — Pulse events, queued, sent at most once a minute.
- `src/util.rs` — time, a shell's working directory, git branch.

## Rules that keep it working
- The tab sidebar's red dot comes from the terminal Bell and from a process that ended while its tab
  was not in front. Nothing else.
- Update prompts: a background check respects "Remind Me Tomorrow" (24 h), "Skip This Version" and
  "Turn Off Automatic Checks". A manual "Check for Updates" always shows
  the newest release, even a skipped one.
- Installing (Mac only), by hand or by itself, never touches a running Flint: `on_exit` verifies the waiting version again and swaps
  it in with one rename (`renamex_np`). By itself: only with "Install updates automatically" on, from a background check, and the last
  window to quit does it. A version that can't be installed is remembered (`failed_version`) and offered the usual way.
- What's New by itself is a corner card, not a dialog: it takes no key and is hidden while a dialog is open. It is shown once per version;
  the first run records the version silently; without notes (offline, a build that is not out) the next start tries again.
- Usage data: `Settings.share_usage` gates every event. Never put a path, a command, a file name or
  terminal output in an event. The source `flint-terminal` must exist in `projects/pulse/src/sources.ts`
  and be deployed before a release ships, or every event gets a 400.
- The Mac goes first; Linux and Windows files may follow later (1.0.0 and 1.1.0 are Mac only). So a build offers only
  a release with its own platform's file, and the install scripts take the newest release that has one.
- The release asset is `Flint-X.Y.Z.zip` holding `Flint.app`, on a `vX.Y.Z` tag marked Latest.

## Gotchas
- On Linux and Windows, Command is Ctrl in egui: `keys.rs` and `handle_shortcuts` must not treat it as ⌘ there.
  Ctrl+C / Ctrl+X / Ctrl+V are Copy / Cut / Paste events (no key event), handled in the event loop.
- Linux users: `scripts/install-linux.sh` (curl) and the `.deb` (apt) take the public release assets.
  Linux never installs in place: the update window opens the release page.
- The app is signed with the self-signed `Flint Self-Signed` identity (not notarized). Updates install only
  over a copy with the same identity; an ad-hoc build can never update an installed copy. Create the identity
  once: `openssl req -x509` with `extendedKeyUsage=codeSigning` (see `~/.config/flint-signing/cert.cnf`), export
  a `.p12` with `-legacy` (macOS `security` rejects OpenSSL 3's default), `security import … -A -T /usr/bin/codesign`.
  The first launch of a new identity from `/Applications` needs right-click → Open.
- Shell working directories are read with `lsof` on macOS (`/proc/<pid>/cwd` on Linux) every 1.5 s.
  Fine for a few tabs; replace with libproc if it shows up in a profile.
- `Pane::drop` sends `Msg::Shutdown`, which closes the PTY and sends SIGHUP to the shell.
- Prompt jumps: the shell's prompt hook sets the title `flint:prompt` before each prompt (`PROMPT_MARK`, the
  snippet is in Settings → Terminal). Flint records the cursor line and never shows that title. Marks are absolute
  lines (scrollback + row); once the scrollback is full, a jump can land a line or two off.
- egui moves its keyboard focus with Tab, also when the terminal got that key, and then the shell gets nothing any more.
  `handle_text_input` stops that (`keep_focus_off_widgets`); a new floating control must not need the focus while the terminal has it.
- Code that reads the mouse from `ctx.input` and not from a `Response` sees clicks on dialogs too: check `covered` in `central_ui`.
- The pointer over a terminal is set in one place, in `central_ui`. What a program asked for is dropped when it ends, resets the terminal
  or gives the mouse back. Windows has no `Filter`, so no OSC 22. Claude Code sends OSC 22 only in answer to mouse moves (mode 1003).
- Rows are kept painted (`RowPaint`): what changes their look must be in `Key` or `row_signature`, or set `paint.invalidate`.
  They also point into egui's glyph texture, which is a new one after a change of theme or font: `TextureWatch` sees that.
- egui places no combining marks: text from outside (a folder, a branch, a title) goes through `shown` in `app.rs` before it is drawn. The grid,
  copy, search and links keep the characters as the program printed them.
- A style's letters must fill the same cell as the regular ones; `Faces::new` checks and falls back to the regular face.
- egui draws a rectangle under 2 px as a soft line, and a 1 px dot as nothing: thin lines go through `paint_bars`.
- The kitty protocol is on (`kitty_keyboard`): `keys::kitty_bytes` answers only while a program has asked for it.
- Windows without OpenGL 2 (a virtual machine, some remote desktops): Flint ends at once and says nothing, the error goes to stderr.
- `.cargo/config.toml` links the C runtime into `flint.exe`; without it a clean Windows misses VCRUNTIME140.dll.
- Don't kill processes by pattern (`pkill -f`, `killall`): stop the PID you started.

## Releasing
Before the tag, build the other two from `main`: `gh workflow run linux.yml -f tag=main` and the same with `windows.yml`. A tag
that doesn't build there needs a new version. Both also start the package on a clean machine, type a command into the window and quit
(`scripts/try-linux.sh`, `scripts/try-windows.ps1`; a picture of the window is in the run's artifacts), and `release-linux.sh` /
`release-windows.sh` attach nothing when that fails. Flint draws with OpenGL 2; a Windows runner has none, so the test brings Mesa's.
`scripts/release.sh X.Y.Z notes.md`: bumps `Cargo.toml`, runs the tests, bundles, zips, commits
`release: vX.Y.Z`, tags, pushes, creates the GitHub release, then deletes `dist/` and `target/` (not with
`PUBLISH=0`). Then bump the hub pointer
(`chore: bump flint-terminal submodule (Flint X.Y.Z)`). Then `./deploy.sh` in `projects/pulse` if the
Pulse source was added for this release.
