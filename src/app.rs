//! The window: tabs, panes, sidebar, settings, updates and usage data.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use alacritty_terminal::event::Event as TermEvent;
use alacritty_terminal::grid::{Dimensions as GridDimensions, Scroll};
use alacritty_terminal::index::Side;
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use egui::{
    Align, Color32, Event, FontId, Frame, Id, Key, KeyboardShortcut, Modifiers, Pos2, Rect, Stroke,
    RichText, Sense, Vec2, ViewportCommand,
};
use serde_json::json;

use crate::about::{self, UpdateLine};
use crate::keys::{key_bytes, kitty_bytes, meta_letter};
use crate::layout::{Layout, PaneId, neighbour};
use crate::pane::{Pane, PaneOpts};
use crate::fonts;
use crate::session::{Node, Session, TabState};
use crate::settings::CursorChoice;
use alacritty_terminal::index::{Column, Direction, Line, Point};
use alacritty_terminal::term::search::RegexSearch;
use crate::widgets;
use alacritty_terminal::vte::ansi::CursorShape;
use crate::profile::Profile;
use crate::render;
use crate::settings::Settings;
use crate::telemetry::Telemetry;
use crate::theme::{self, Palette, ThemeMode};
use crate::updater::{self, InstallError, Release};
use crate::whats_new::Seen;
use crate::util::{cwd_of, foreground_program, git_branch, now_secs, shell_of, short_name};

const PAD: f32 = 8.0;
const CARD_RADIUS: f32 = 10.0;
const TEXT_INSET: f32 = 10.0;
const DEFAULT_BENCH_CMD: &str = "perl -e '$|=1; $i=0; while(1){ printf(\"\\e[2K\\r* thinking step %d: reading files and editing code\\n\", $i++); select(undef,undef,undef,0.02) }'";
const TAB_ROW: f32 = 46.0;
const POLL_EVERY: Duration = Duration::from_millis(1500);
const UPDATE_FIRST: Duration = Duration::from_secs(10);
const UPDATE_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Clone, Copy)]
enum PaneAction {
    Copy,
    Zoom,
    Paste,
    SplitRight,
    SplitDown,
    Close,
    RenameTab,
    Clear,
    Export,
}

enum MenuAction {
    Rename,
    Broadcast,
    Split(bool),
    Close,
}

pub struct Tab {
    /// Set by renaming; `None` shows the folder name.
    pub custom_title: Option<String>,
    pub layout: Layout,
    pub focused: PaneId,
    /// The red dot: something happened here while another tab was in front.
    pub attention: bool,
    /// Typing goes to every pane of the tab (⌘⇧I).
    pub broadcast: bool,
    /// Only the focused pane is shown, full size (⌘⇧↵). The other panes keep running.
    pub zoomed: bool,
}

/// Per-pane facts read off the UI thread: working directory and git branch.
struct Probe {
    pane: PaneId,
    cwd: Option<PathBuf>,
    branch: Option<String>,
    program: Option<String>,
    /// `Asked::count` of the pane's pointer when this was looked up.
    pointer: u64,
}

enum UpdateMsg {
    Checked { manual: bool, result: Result<Option<Release>, String> },
    /// A release is verified and waits for Flint to quit, or is not.
    Downloaded { release: Release, result: Result<(), InstallError> },
    /// The running version's release notes, or `None` when it has no release. `asked`: for the What's New button;
    /// otherwise for the card that opens by itself.
    Notes { asked: bool, result: Result<Option<String>, String> },
}

/// A download on its way, and who wanted it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Download {
    /// The Install Update button: Flint quits and opens again when it is there.
    Asked,
    /// "Install updates automatically": it waits until Flint quits.
    ByItself,
}

/// What a check does with the newer version it found, besides showing it in Settings.
#[derive(Debug, PartialEq)]
enum Found {
    Offer,
    Install,
    Nothing,
}

/// What the checks of this session found.
enum Latest {
    Unknown,
    Current,
    Newer(Release),
}

/// The What's New dialog.
enum WhatsNew {
    Loading,
    Notes(String),
    Failed(String),
}

/// The What's New card that opens by itself after an update.
#[derive(Debug, PartialEq)]
enum News {
    /// Nothing to show: no update, shown already, or opened by hand.
    Done,
    Loading,
    Ready(String),
    Open(String),
}

/// The title a shell's prompt hook sets before each prompt (see the Settings → Terminal snippet).
/// Flint reads it as "a prompt starts here" and keeps it out of the tab title.
const PROMPT_MARK: &str = "flint:prompt";
/// A command that ran at least this long, when its tab is not in view, sends a notification.
const LONG_COMMAND: std::time::Duration = std::time::Duration::from_secs(10);
/// Prompts remembered per pane for ⌘↑ / ⌘↓.
const MAX_PROMPTS: usize = 1000;

/// The shell snippet that sets `PROMPT_MARK` before each prompt, for zsh and bash.
const PROMPT_SNIPPET: &str = "# zsh (~/.zshrc)\nflint_prompt() { printf '\\033]2;flint:prompt\\007' }\nautoload -Uz add-zsh-hook && add-zsh-hook precmd flint_prompt\n\n# bash (~/.bashrc)\nPROMPT_COMMAND='printf \"\\033]2;flint:prompt\\007\"'\"${PROMPT_COMMAND:+;$PROMPT_COMMAND}\"";

/// What the snippet is for, behind the (i) of its row.
const SNIPPET_INFO: &str = if cfg!(target_os = "macos") {
    "Add it to your shell's config, then jump between commands with ⌘↑ and ⌘↓ in new tabs"
} else {
    "Add it to your shell's config, then jump between commands with Ctrl+Shift+Up and Down in new tabs"
};

/// How many closed tabs ⌘⇧T can bring back in one session.
const CLOSED_TABS_KEPT: usize = 10;

/// A close the user has to confirm, because a program is running in it.
#[derive(Clone, Copy)]
enum CloseRequest {
    Pane(PaneId),
    Tab(usize),
}

pub struct FlintApp {
    settings: Settings,
    pal: Palette,
    panes: HashMap<PaneId, Pane>,
    tabs: Vec<Tab>,
    active: usize,
    next_id: PaneId,
    term_tx: Sender<(PaneId, TermEvent)>,
    term_rx: Receiver<(PaneId, TermEvent)>,
    probe_tx: Sender<Vec<Probe>>,
    probe_rx: Receiver<Vec<Probe>>,
    probe_busy: bool,
    last_probe: Instant,
    /// Pane rectangles of each tab, from the last frame (for focus moves).
    last_rects: HashMap<usize, Vec<(PaneId, Rect)>>,
    next_auto_check: Instant,
    branches: HashMap<PaneId, String>,
    sidebar: bool,
    settings_open: bool,
    offer: Option<Release>,
    update_tx: Sender<UpdateMsg>,
    update_rx: Receiver<UpdateMsg>,
    checking: bool,
    downloading: Option<Download>,
    /// The version that waits to be put in place when Flint quits.
    waiting: Option<String>,
    /// The user asked for the waiting version, so it goes in whatever the switch says.
    asked_install: bool,
    /// Open Flint again after quitting.
    reopen: bool,
    latest: Latest,
    whats_new: Option<WhatsNew>,
    /// What's New after an update: the notes wait here until they have been shown once, and the card until it is closed.
    news: News,
    seen: Seen,
    /// The app icon as About draws it, loaded the first time.
    app_icon: Option<egui::TextureHandle>,
    update_error: Option<String>,
    telemetry: Telemetry,
    profile: Profile,
    mouse_pane: Option<PaneId>,
    applied_dark: Option<bool>,
    /// Tab being renamed (double-click or the menu), its edit buffer, and whether to focus it.
    renaming: Option<usize>,
    settings_page: SettingsPage,
    /// Right-click menu of a tab: the tab and where it opened.
    tab_menu: Option<(usize, Pos2)>,
    /// Right-click menu of a terminal pane: the pane and where it opened.
    pane_menu: Option<(PaneId, Pos2)>,
    /// Panes of a restored session whose shell has not started yet: their folder (None: home).
    /// A tab's shells start the first time the tab is shown.
    pending: HashMap<PaneId, Option<PathBuf>>,
    /// A shell already started in the home folder, ready for the next tab (Cmd+T). Its options.
    warm: Option<(Pane, PaneOpts)>,
    /// Last session written to disk, so it is only rewritten when it changes.
    last_session_json: String,
    last_session_check: Instant,
    /// Window geometry as last written to the settings file, and the position still to place.
    geom_saved: Option<crate::settings::WindowGeometry>,
    geom_pending: Option<Pos2>,
    geom_placed: bool,
    /// Mouse button held down while the app in a pane asked for mouse reports.
    mouse_button: Option<u8>,
    /// The cell the last mouse report was about: a move inside it is not reported again.
    mouse_cell: Option<(PaneId, (usize, usize))>,
    /// The confirmation shown before the last tab (and so Flint) closes.
    quit_prompt: bool,
    /// Set once the user confirmed closing; the window close is then let through.
    quit_confirmed: bool,
    /// Find bar: the query, and whether its field should take focus this frame.
    find: Option<(String, bool)>,
    /// Text being composed by an input method (not yet committed).
    preedit: String,
    /// When each pane last rang the bell, for the flash.
    bell_flash: HashMap<PaneId, Instant>,
    /// Folders of the tabs closed this session, most recent last (⌘⇧T reopens the last one).
    closed_cwds: Vec<PathBuf>,
    /// When the bell last made a sound (at most one a second).
    last_bell: Option<Instant>,
    /// A close waiting for confirmation, and the programs that would stop.
    close_confirm: Option<(CloseRequest, String)>,
    /// A window opened with ⌘N: it starts with one tab and does not write the session file,
    /// so it never overwrites the tabs of the window that saved it.
    ephemeral: bool,
    /// Whether the app menu is Flint's own by now (macOS, see `menu::install`).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    menu_ready: bool,
    /// A press on a tab row (row, where it started), and whether it has become a drag.
    tab_press: Option<(usize, Pos2)>,
    tab_dragging: bool,
    /// Last key press or typed text: the cursor stays solid for a moment after typing.
    last_input: Instant,
    /// Installed fonts, loaded when a non-bundled font is in use or the picker opens.
    font_db: Option<fontdb::Database>,
    font_picker: bool,
    started_at: Instant,
    test_cleared: bool,
    test_newtab: bool,
    test_picture: bool,
    test_typed: usize,
    test_clicked: usize,
    test_moved: usize,
    test_dialogs: bool,
    rename_buf: String,
    rename_focus: bool,
    last_title: String,
}

impl FlintApp {
    pub fn new(cc: &eframe::CreationContext<'_>, process_start: Instant) -> Self {
        crate::profile::mark(process_start, "app_new");
        let mut settings = Settings::load();
        let (term_tx, term_rx) = mpsc::channel();
        let (probe_tx, probe_rx) = mpsc::channel();
        let (update_tx, update_rx) = mpsc::channel();
        let version = env!("CARGO_PKG_VERSION").to_string();
        // A window opened with ⌘N leaves What's New to the main one.
        let ephemeral = std::env::args().any(|a| a == "--new-window");
        let seen = Seen::new(&crate::settings::config_dir());
        let news_due = seen.is_due(&version, &settings.last_version) && !ephemeral;
        let mut telemetry = Telemetry::new(&settings.install_id);
        if !settings.last_version.is_empty() && settings.last_version != version {
            telemetry.record(
                settings.share_usage,
                "app_updated",
                json!({ "from": settings.last_version, "to": version }),
            );
        }
        telemetry.record(settings.share_usage, "app_launched", json!({}));
        settings.last_version = version;
        settings.save();

        let mut app = FlintApp {
            pal: Palette::new(false),
            settings,
            panes: HashMap::new(),
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            term_tx,
            term_rx,
            probe_tx,
            probe_rx,
            probe_busy: false,
            last_probe: Instant::now(),
            last_rects: HashMap::new(),
            next_auto_check: Instant::now() + UPDATE_FIRST,
            branches: HashMap::new(),
            sidebar: true,
            settings_open: false,
            offer: None,
            update_tx,
            update_rx,
            checking: false,
            downloading: None,
            waiting: None,
            asked_install: false,
            reopen: false,
            latest: Latest::Unknown,
            whats_new: None,
            news: News::Done,
            seen,
            app_icon: None,
            update_error: None,
            telemetry,
            profile: Profile::from_env(process_start),
            mouse_pane: None,
            applied_dark: None,
            renaming: None,
            // Testing aid (screenshots): FLINT_SETTINGS_PAGE=terminal|appearance|updates|privacy|about opens that page.
            settings_page: match std::env::var("FLINT_SETTINGS_PAGE").as_deref() {
                Ok("terminal") => SettingsPage::Terminal,
                Ok("appearance") => SettingsPage::Appearance,
                Ok("updates") => SettingsPage::Updates,
                Ok("privacy") => SettingsPage::Privacy,
                Ok("about") => SettingsPage::About,
                _ => SettingsPage::General,
            },
            tab_menu: None,
            pane_menu: None,
            pending: HashMap::new(),
            warm: None,
            last_session_json: String::new(),
            last_session_check: Instant::now(),
            geom_saved: None,
            geom_pending: None,
            geom_placed: false,
            mouse_button: None,
            mouse_cell: None,
            quit_prompt: false,
            quit_confirmed: false,
            find: None,
            preedit: String::new(),
            bell_flash: HashMap::new(),
            closed_cwds: Vec::new(),
            last_bell: None,
            close_confirm: None,
            ephemeral,
            menu_ready: false,
            tab_press: None,
            tab_dragging: false,
            last_input: Instant::now(),
            font_db: None,
            font_picker: false,
            started_at: Instant::now(),
            test_cleared: false,
            test_newtab: false,
            test_picture: false,
            test_typed: 0,
            test_clicked: 0,
            test_moved: 0,
            test_dialogs: false,
            rename_buf: String::new(),
            rename_focus: false,
            last_title: String::new(),
        };
        if !app.settings.font_family.is_empty() && app.settings.font_family != fonts::BUNDLED {
            app.font_db = Some(fonts::load_database());
        }
        install_fonts(&cc.egui_ctx, &app.settings.font_family, app.font_db.as_ref());
        crate::util::set_secure_input(app.settings.secure_input);
        crate::profile::mark(process_start, "fonts_installed");
        match (app.ephemeral, Session::load()) {
            (false, Some(session)) => app.restore(&cc.egui_ctx, session),
            _ => app.new_tab_in(&cc.egui_ctx, None),
        }
        crate::profile::mark(process_start, "panes_started");
        // Where the main window was. A ⌘N window starts a little lower and to the right, not on top.
        let offset = if app.ephemeral { 28.0 } else { 0.0 };
        app.geom_pending = app.settings.window.map(|g| Pos2::new(g.x + offset, g.y + offset));
        // Testing aid: open Settings at start (used for screenshots).
        app.settings_open = std::env::var_os("FLINT_SHOW_SETTINGS").is_some();
        app.quit_prompt = std::env::var_os("FLINT_SHOW_QUIT").is_some();
        app.font_picker = std::env::var_os("FLINT_SHOW_FONTS").is_some();
        if app.font_picker {
            app.font_db = Some(fonts::load_database());
        }
        if news_due {
            app.news = News::Loading;
            app.load_notes(&cc.egui_ctx, false);
        }
        app.bench_setup(&cc.egui_ctx);
        app
    }

    fn fresh_id(&mut self) -> PaneId {
        self.next_id += 1;
        self.next_id
    }

    fn pane_opts(&self) -> PaneOpts {
        PaneOpts {
            scrollback: self.settings.scrollback,
            cursor: match self.settings.cursor {
                CursorChoice::Block => CursorShape::Block,
                CursorChoice::Beam => CursorShape::Beam,
                CursorChoice::Underline => CursorShape::Underline,
            },
            shell: (!self.settings.shell.trim().is_empty()).then(|| self.settings.shell.trim().to_string()),
        }
    }

    /// Start a pane in `cwd` (home when None). A shell already started in the home folder is
    /// used when there is one; that makes a new tab in home appear with its prompt at once.
    fn spawn_pane(&mut self, ctx: &egui::Context, cwd: Option<PathBuf>) -> Option<PaneId> {
        let home = home_dir();
        let cwd = cwd.unwrap_or_else(|| home.clone());
        if cwd == home {
            if let Some((pane, warm_opts)) = self.warm.take() {
                if warm_opts == self.pane_opts() {
                    let id = pane.id;
                    self.panes.insert(id, pane);
                    return Some(id);
                }
            }
        }
        let id = self.fresh_id();
        if self.start_pane(ctx, id, &cwd) {
            Some(id)
        } else {
            None
        }
    }

    /// Start the shell of pane `id` in `cwd`. Returns false when no shell could start.
    fn start_pane(&mut self, ctx: &egui::Context, id: PaneId, cwd: &Path) -> bool {
        let opts = self.pane_opts();
        let started = Instant::now();
        let spawned = Pane::spawn(id, Some(cwd), &opts, 80, 24, self.term_tx.clone(), ctx.clone());
        crate::profile::duration("pane_spawn", started.elapsed());
        match spawned {
            Ok(pane) => {
                self.panes.insert(id, pane);
                true
            }
            Err(e) => {
                eprintln!("flint: could not start a shell: {e}");
                false
            }
        }
    }

    /// Keep one shell started in the home folder, so the next tab opens without waiting for it.
    /// It starts a second after launch, so the first window is not delayed.
    fn refill_warm(&mut self, ctx: &egui::Context) {
        if self.warm.is_some() || self.started_at.elapsed() < Duration::from_secs(1) {
            return;
        }
        let id = self.fresh_id();
        let home = home_dir();
        let opts = self.pane_opts();
        if let Ok(pane) = Pane::spawn(id, Some(&home), &opts, 80, 24, self.term_tx.clone(), ctx.clone()) {
            pane.visible.store(false, std::sync::atomic::Ordering::Relaxed);
            self.warm = Some((pane, opts));
        }
    }

    /// Start the shells of the active tab's panes that were restored but not started yet.
    fn start_pending(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let mut ids = Vec::new();
        tab.layout.panes(&mut ids);
        for id in ids {
            if let Some(dir) = self.pending.remove(&id) {
                let dir = dir.unwrap_or_else(home_dir);
                self.start_pane(ctx, id, &dir);
            }
        }
    }

    /// The folder of a pane, started or not.
    fn cwd_for(&self, id: PaneId) -> Option<PathBuf> {
        self.panes
            .get(&id)
            .and_then(|p| p.cwd.clone())
            .or_else(|| self.pending.get(&id).cloned().flatten())
    }

    /// The folder of the focused pane, read now (not at the last probe), so a new tab opens where
    /// the user just cd'ed to.
    fn focused_cwd(&self) -> Option<PathBuf> {
        let tab = self.tabs.get(self.active)?;
        let pane = self.panes.get(&tab.focused)?;
        cwd_of(shell_of(pane.pid)).or_else(|| pane.cwd.clone())
    }

    /// Recreate the tabs of a saved session. Their shells start when each tab is first shown.
    fn restore(&mut self, ctx: &egui::Context, session: Session) {
        for tab in session.tabs {
            let mut leaves = Vec::new();
            let layout = self.declare_layout(&tab.layout, &mut leaves);
            let Some(focused) = leaves.get(tab.focused).or(leaves.first()).copied() else { continue };
            self.tabs.push(Tab { custom_title: tab.title, layout, focused, attention: false, broadcast: false, zoomed: false });
        }
        if self.tabs.is_empty() {
            self.new_tab_in(ctx, None);
        } else {
            self.active = session.active.min(self.tabs.len() - 1);
        }
    }

    /// Give each pane of a saved layout an id and remember its folder; no shell is started yet.
    fn declare_layout(&mut self, node: &Node, leaves: &mut Vec<PaneId>) -> Layout {
        match node {
            Node::Pane { cwd } => {
                let dir = cwd.as_deref().map(PathBuf::from).filter(|p| p.is_dir());
                let id = self.fresh_id();
                self.pending.insert(id, dir);
                leaves.push(id);
                Layout::Leaf(id)
            }
            Node::Split { vertical, ratio, a, b } => {
                let a = self.declare_layout(a, leaves);
                let b = self.declare_layout(b, leaves);
                let ratio = if ratio.is_finite() { ratio.clamp(0.05, 0.95) } else { 0.5 };
                Layout::Split { vertical: *vertical, ratio, a: Box::new(a), b: Box::new(b) }
            }
        }
    }

    /// The current tabs as they would be restored.
    fn snapshot(&self) -> Session {
        let tabs = self
            .tabs
            .iter()
            .map(|t| {
                let mut leaves = Vec::new();
                t.layout.panes(&mut leaves);
                TabState {
                    title: t.custom_title.clone(),
                    layout: self.node_of(&t.layout),
                    focused: leaves.iter().position(|id| *id == t.focused).unwrap_or(0),
                }
            })
            .collect();
        Session { tabs, active: self.active }
    }

    fn node_of(&self, layout: &Layout) -> Node {
        match layout {
            Layout::Leaf(id) => Node::Pane {
                cwd: self.cwd_for(*id).map(|c| c.to_string_lossy().into_owned()),
            },
            Layout::Split { vertical, ratio, a, b } => Node::Split {
                vertical: *vertical,
                ratio: *ratio,
                a: Box::new(self.node_of(a)),
                b: Box::new(self.node_of(b)),
            },
        }
    }

    /// Send mouse events to the program in a pane that asked for them (Claude Code, vim, ...).
    /// Encoded as SGR when the program asked for SGR, otherwise as the classic X10 form.
    /// With something of Flint's over the pane there (`covered`), a press and the wheel are for that.
    fn mouse_report(&mut self, ctx: &egui::Context, id: PaneId, rect: Rect, origin: Pos2, cell: Vec2, covered: bool) {
        let events = ctx.input(|i| i.events.clone());
        let hover = ctx.input(|i| i.pointer.hover_pos()).filter(|_| !covered);
        let Some(pane) = self.panes.get(&id) else { return };
        let (sgr, drag, motion) = {
            let term = pane.term.lock();
            let mode = term.mode();
            (
                mode.contains(TermMode::SGR_MOUSE),
                mode.contains(TermMode::MOUSE_DRAG),
                mode.contains(TermMode::MOUSE_MOTION),
            )
        };
        let (cols, rows) = (pane.cols, pane.rows);
        let cell_at = |pos: Pos2| -> (usize, usize) {
            let col = ((pos.x - origin.x) / cell.x).floor().max(0.0) as usize;
            let row = ((pos.y - origin.y) / cell.y).floor().max(0.0) as usize;
            (col.min(cols - 1), row.min(rows - 1))
        };
        let mut out = Vec::new();
        for event in events {
            match event {
                Event::PointerButton { pos, button, pressed, .. } if rect.contains(pos) && (!covered || (!pressed && self.mouse_button.is_some())) => {
                    let code = match button {
                        egui::PointerButton::Primary => 0,
                        egui::PointerButton::Middle => 1,
                        egui::PointerButton::Secondary => 2,
                        _ => continue,
                    };
                    let (c, r) = cell_at(pos);
                    self.mouse_button = pressed.then_some(code);
                    self.mouse_cell = Some((id, (c, r)));
                    push_mouse(&mut out, sgr, code, c, r, pressed);
                }
                Event::PointerMoved(pos) if rect.contains(pos) => {
                    let Some(code) = move_code(self.mouse_button, drag, motion, covered) else { continue };
                    let (c, r) = cell_at(pos);
                    if self.mouse_cell.replace((id, (c, r))) != Some((id, (c, r))) {
                        push_mouse(&mut out, sgr, code, c, r, true);
                    }
                }
                Event::MouseWheel { delta, .. } => {
                    if let Some(pos) = hover.filter(|p| rect.contains(*p)) {
                        let (c, r) = cell_at(pos);
                        let lines = (delta.y / cell.y).abs().round().min(5.0) as usize;
                        let code = if delta.y > 0.0 { 64 } else { 65 };
                        for _ in 0..lines {
                            push_mouse(&mut out, sgr, code, c, r, true);
                        }
                    }
                }
                _ => {}
            }
        }
        if !out.is_empty() {
            if let Some(pane) = self.panes.get(&id) {
                pane.write(&out);
            }
        }
    }

    /// Write the session when it changed (checked every couple of seconds), and on quit.
    fn save_session(&mut self) {
        if self.ephemeral {
            return;
        }
        let session = self.snapshot();
        session.save_if_changed(&mut self.last_session_json);
    }

    fn new_tab_in(&mut self, ctx: &egui::Context, cwd: Option<PathBuf>) {
        if let Some(id) = self.spawn_pane(ctx, cwd) {
            self.tabs.push(Tab {
                custom_title: None,
                layout: Layout::Leaf(id),
                focused: id,
                attention: false,
                broadcast: false,
                zoomed: false,
            });
            self.active = self.tabs.len() - 1;
        }
    }

    /// Benchmark setup, only with `FLINT_BENCH=N`: N tabs (optionally split once each),
    /// every pane running a stream of output that imitates a busy agent session.
    fn bench_setup(&mut self, ctx: &egui::Context) {
        let Some(n) = std::env::var("FLINT_BENCH").ok().and_then(|v| v.parse::<usize>().ok()) else { return };
        let split = std::env::var_os("FLINT_BENCH_SPLIT").is_some();
        for _ in 1..n {
            self.new_tab_in(ctx, None);
            if split {
                self.split(ctx, true);
            }
        }
        let cmd = std::env::var("FLINT_BENCH_CMD").unwrap_or_else(|_| DEFAULT_BENCH_CMD.to_string());
        // FLINT_BENCH_ACTIVE=k: only k panes run the command; the rest stay idle at a prompt.
        let active = std::env::var("FLINT_BENCH_ACTIVE").ok().and_then(|v| v.parse::<usize>().ok());
        for pane in self.panes.values().take(active.unwrap_or(usize::MAX)) {
            pane.write(format!("{cmd}\r").as_bytes());
        }
    }

    /// The cursor is solid while typing, then blinks every half second.
    fn cursor_on(&self) -> bool {
        if !self.settings.cursor_blink {
            return true;
        }
        self.last_input.elapsed() < Duration::from_millis(800) || (self.started_at.elapsed().as_millis() / 530) % 2 == 0
    }

    fn feature(&mut self, name: &str) {
        self.telemetry
            .record(self.settings.share_usage, "feature_opened", json!({ "feature": name }));
    }

    fn new_tab(&mut self, ctx: &egui::Context) {
        let cwd = self.focused_cwd();
        let started = Instant::now();
        self.new_tab_in(ctx, cwd);
        crate::profile::duration("new_tab", started.elapsed());
        self.feature("new_tab");
    }

    fn split(&mut self, ctx: &egui::Context, vertical: bool) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.zoomed = false;
        }
        let Some(tab) = self.tabs.get(self.active) else { return };
        let target = tab.focused;
        let cwd = self.panes.get(&target).and_then(|p| p.cwd.clone());
        let Some(new) = self.spawn_pane(ctx, cwd) else { return };
        let tab = &mut self.tabs[self.active];
        if tab.layout.split(target, new, vertical) {
            tab.focused = new;
        } else {
            self.panes.remove(&new);
            return;
        }
        self.feature(if vertical { "split_right" } else { "split_down" });
    }

    /// Close the focused pane; closes the tab when it was the last pane.
    /// Put the window where it was. The position is only used if it is on the current screen
    /// (the screen size is known from the second frame on); otherwise the system places it.
    fn place_window(&mut self, ctx: &egui::Context) {
        if self.geom_placed {
            return;
        }
        let Some(screen) = ctx.input(|i| i.viewport().monitor_size) else { return };
        self.geom_placed = true;
        if let Some(p) = self.geom_pending.take() {
            let on_screen = p.x >= 0.0 && p.y >= 0.0 && p.x < screen.x - 80.0 && p.y < screen.y - 80.0;
            if on_screen {
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(p));
            }
        }
    }

    /// Write the main window's position and size to the settings file when they changed. A window
    /// opened with ⌘N does not write: it would move the main window's place. The file is read
    /// again first, so other settings are not overwritten with this window's copy.
    fn remember_window(&mut self, ctx: &egui::Context) {
        if self.ephemeral || !self.geom_placed || self.geom_pending.is_some() {
            return;
        }
        let (outer, inner, fullscreen) = ctx.input(|i| {
            let v = i.viewport();
            (v.outer_rect, v.inner_rect, v.fullscreen.unwrap_or(false))
        });
        // Full screen sizes are not the window's own: keep the last normal size.
        let (Some(outer), Some(inner), false) = (outer, inner, fullscreen) else { return };
        let g = crate::settings::WindowGeometry { x: outer.min.x, y: outer.min.y, w: inner.width(), h: inner.height() };
        if self.geom_saved == Some(g) {
            return;
        }
        self.geom_saved = Some(g);
        let mut saved = Settings::load();
        saved.window = Some(g);
        saved.save();
    }

    /// ⌘⇧↵: show the focused pane alone, or go back to the split. Needs at least two panes.
    fn toggle_zoom(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let mut ids = Vec::new();
        tab.layout.panes(&mut ids);
        if ids.len() > 1 {
            tab.zoomed = !tab.zoomed;
        }
    }

    /// ⌘W, the pane's ×, the pane menu: ask first when a program is running in the pane.
    fn ask_close_pane(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let target = tab.focused;
        match self.panes.get(&target).and_then(|p| p.program.clone()) {
            Some(program) => self.close_confirm = Some((CloseRequest::Pane(target), program)),
            None => self.close_pane(ctx),
        }
    }

    /// Closing a tab: ask first when a program is running in one of its panes.
    fn ask_close_tab(&mut self, index: usize, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(index) else { return };
        let mut ids = Vec::new();
        tab.layout.panes(&mut ids);
        let programs: Vec<String> = ids.iter().filter_map(|id| self.panes.get(id)?.program.clone()).collect();
        if programs.is_empty() {
            self.close_tab(index, ctx);
        } else {
            self.close_confirm = Some((CloseRequest::Tab(index), name_list(&programs)));
        }
    }

    /// The confirmation for a close with a running program: Esc or Cancel keeps everything running.
    fn close_confirm_ui(&mut self, ctx: &egui::Context) {
        let Some((request, programs)) = self.close_confirm.clone() else { return };
        let pal = self.pal;
        let title = match request {
            CloseRequest::Pane(_) => "Close this pane?",
            CloseRequest::Tab(_) => "Close this tab?",
        };
        // Enter is the primary button (Close), Esc and a click outside cancel.
        let mut confirm = ctx.input(|i| i.key_pressed(Key::Enter));
        let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape)) || widgets::dialog_backdrop(ctx, "close-backdrop");
        widgets::dialog(ctx, &pal, "close-dialog", 340.0, title, |ui| {
            widgets::dialog_text(ui, &pal, &format!("This will stop {programs}."));
            ui.add_space(16.0);
            let (secondary, primary) = widgets::dialog_actions(ui, &pal, "Cancel", "Close", true);
            cancel |= secondary;
            confirm |= primary;
        });
        if confirm {
            self.close_confirm = None;
            match request {
                CloseRequest::Pane(id) => {
                    let found = self.tabs.iter().position(|t| {
                        let mut ids = Vec::new();
                        t.layout.panes(&mut ids);
                        ids.contains(&id)
                    });
                    if let Some(i) = found {
                        self.active = i;
                        self.tabs[i].focused = id;
                        self.close_pane(ctx);
                    }
                }
                CloseRequest::Tab(i) => self.close_tab(i, ctx),
            }
        } else if cancel {
            self.close_confirm = None;
        }
    }

    fn close_pane(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let target = tab.focused;
        let layout = self.tabs[self.active].layout.clone();
        self.panes.remove(&target);
        self.pending.remove(&target);
        match layout.remove(target) {
            Some(rest) => {
                let mut ids = Vec::new();
                rest.panes(&mut ids);
                let tab = &mut self.tabs[self.active];
                tab.focused = ids[0];
                tab.layout = rest;
            }
            None => self.close_tab(self.active, ctx),
        }
    }

    fn close_tab(&mut self, index: usize, ctx: &egui::Context) {
        // The last tab closes Flint: ask first.
        if self.tabs.len() == 1 {
            self.quit_prompt = true;
            return;
        }
        // Remember where the tab was, so ⌘⇧T can open it again in the same folder.
        if let Some(cwd) = self.cwd_for(self.tabs[index].focused).filter(|p| p.is_dir()) {
            self.closed_cwds.push(cwd);
            if self.closed_cwds.len() > CLOSED_TABS_KEPT {
                self.closed_cwds.remove(0);
            }
        }
        let tab = self.tabs.remove(index);
        let mut ids = Vec::new();
        tab.layout.panes(&mut ids);
        for id in ids {
            self.panes.remove(&id);
            self.pending.remove(&id);
        }
        if self.tabs.is_empty() {
            self.quit_prompt = false;
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if self.active >= self.tabs.len() || index < self.active {
            self.active = self.active.saturating_sub(1);
        }
        self.tabs[self.active].attention = false;
    }

    fn select_tab(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.active = index;
            self.tabs[index].attention = false;
        }
    }

    fn drain_terminal_events(&mut self, ctx: &egui::Context) {
        while let Ok((id, event)) = self.term_rx.try_recv() {
            let tab_index = self.tabs.iter().position(|t| {
                let mut ids = Vec::new();
                t.layout.panes(&mut ids);
                ids.contains(&id)
            });
            match event {
                // A picture the PTY filter received (kitty graphics): place it at the cursor now.
                TermEvent::Title(t) if t.starts_with(crate::kitty::MARK) => {
                    let seq = t[crate::kitty::MARK.len()..].parse::<u64>().ok();
                    if let (Some(seq), Some(p)) = (seq, self.panes.get(&id)) {
                        let font = FontId::monospace(self.settings.font_size);
                        let cell = render::cell_size(ctx, &font);
                        crate::kitty::place_at_cursor(p, seq, cell, ctx.pixels_per_point());
                    }
                }
                // The shell's prompt hook sets this title before each prompt: remember the line, keep the title.
                TermEvent::Title(t) if t == PROMPT_MARK => {
                    let mut done_visible: Option<bool> = None;
                    if let Some(p) = self.panes.get_mut(&id) {
                        let at = {
                            let term = p.term.lock();
                            let grid = term.grid();
                            grid.history_size() + grid.cursor.point.line.0.max(0) as usize
                        };
                        if p.prompts.last() != Some(&at) {
                            p.prompts.push(at);
                            if p.prompts.len() > MAX_PROMPTS {
                                p.prompts.remove(0);
                            }
                        }
                        // A command that ran a while, in a pane the user is not looking at: say it is done.
                        if let Some(started) = p.last_enter.take() {
                            if started.elapsed() >= LONG_COMMAND {
                                done_visible = Some(p.visible.load(std::sync::atomic::Ordering::Relaxed));
                            }
                        }
                    }
                    if let Some(visible) = done_visible {
                        let looking = visible && ctx.input(|i| i.viewport().focused).unwrap_or(false);
                        if self.settings.notify_done && !looking {
                            let name = tab_index.map(|i| self.tab_label(i).0).unwrap_or_else(|| "Flint".to_string());
                            crate::util::notify("Command finished", &name);
                        }
                    }
                }
                TermEvent::Title(t) => {
                    if let Some(p) = self.panes.get_mut(&id) {
                        p.title = Some(t);
                    }
                }
                TermEvent::ResetTitle => {
                    if let Some(p) = self.panes.get_mut(&id) {
                        p.title = None;
                    }
                }
                TermEvent::PtyWrite(s) => {
                    if let Some(p) = self.panes.get(&id) {
                        p.write(s.as_bytes());
                    }
                }
                TermEvent::ClipboardStore(_, s) => ctx.copy_text(s),
                TermEvent::Wakeup => {
                    if let Some(p) = self.panes.get_mut(&id) {
                        if !p.got_output {
                            p.got_output = true;
                            self.profile.first_output(p.spawned);
                        }
                    }
                }
                TermEvent::Bell => {
                    self.bell_flash.insert(id, Instant::now());
                    self.mark_attention(tab_index);
                    if self.settings.bell_sound && self.last_bell.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
                        self.last_bell = Some(Instant::now());
                        crate::util::play_bell();
                    }
                }
                TermEvent::ChildExit(_) | TermEvent::Exit => {
                    if let Some(p) = self.panes.get_mut(&id) {
                        p.exited = true;
                        p.pointer.set(None);
                    }
                    self.mark_attention(tab_index);
                }
                _ => {}
            }
        }
    }

    fn mark_attention(&mut self, tab_index: Option<usize>) {
        if let Some(i) = tab_index {
            if i != self.active {
                self.tabs[i].attention = true;
            }
        }
    }

    fn poll_probes(&mut self, ctx: &egui::Context) {
        while let Ok(probes) = self.probe_rx.try_recv() {
            self.probe_busy = false;
            for p in probes {
                if let Some(pane) = self.panes.get_mut(&p.pane) {
                    // The program is gone and the shell is back. A program that is the pane's shell never shows
                    // up here; it has the mouse, so it keeps its pointer.
                    if p.program.is_none() && (pane.program.is_some() || !pane.term.lock().mode().intersects(TermMode::MOUSE_MODE)) {
                        pane.pointer.forget(p.pointer);
                    }
                    pane.cwd = p.cwd;
                    pane.program = p.program;
                }
                match p.branch {
                    Some(b) => {
                        self.branches.insert(p.pane, b);
                    }
                    None => {
                        self.branches.remove(&p.pane);
                    }
                }
            }
        }
        if !self.probe_busy && self.last_probe.elapsed() >= POLL_EVERY {
            self.last_probe = Instant::now();
            self.probe_busy = true;
            // (pane, shell pid, PTY master fd, pointer count): all read in the background, no process is spawned.
            let input: Vec<(PaneId, u32, i32, u64)> =
                self.panes.values().map(|p| (p.id, p.pid, p.master_fd, p.pointer.count())).collect();
            let tx = self.probe_tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let probes = input
                    .into_iter()
                    .map(|(pane, pid, fd, pointer)| {
                        // The shell is the login process's child; its folder changes with `cd`.
                        let shell = shell_of(pid);
                        let cwd = cwd_of(shell);
                        let branch = cwd.as_deref().and_then(git_branch);
                        let program = foreground_program(fd, shell);
                        Probe { pane, cwd, branch, program, pointer }
                    })
                    .collect();
                let _ = tx.send(probes);
                ctx.request_repaint();
            });
        }
        ctx.request_repaint_after(POLL_EVERY);
    }

    /// Tab title (the folder of the focused pane) and the line under it (branch · program).
    fn tab_label(&self, index: usize) -> (String, Option<String>) {
        let tab = &self.tabs[index];
        let pane = self.panes.get(&tab.focused);
        let title = tab
            .custom_title
            .clone()
            .or_else(|| self.cwd_for(tab.focused).as_deref().map(short_name))
            .or_else(|| pane.and_then(|p| p.title.clone()))
            .unwrap_or_else(|| "shell".into());
        let mut parts = Vec::new();
        if let Some(b) = self.branches.get(&tab.focused) {
            parts.push(b.clone());
        }
        if let Some(prog) = pane.and_then(|p| p.program.clone()) {
            parts.push(prog);
        }
        let sub = (!parts.is_empty()).then(|| parts.join(" · "));
        (title, sub)
    }

    // Updates

    fn start_check(&mut self, ctx: &egui::Context, manual: bool) {
        // While a version is being downloaded there is nothing else to find.
        if self.checking || self.downloading.is_some() {
            return;
        }
        self.checking = true;
        if manual {
            self.update_error = None;
        }
        let tx = self.update_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = updater::check_latest();
            let _ = tx.send(UpdateMsg::Checked { manual, result });
            ctx.request_repaint();
        });
    }

    fn poll_updates(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.update_rx.try_recv() {
            match msg {
                UpdateMsg::Checked { manual, result } => {
                    self.checking = false;
                    self.settings.last_checked = now_secs();
                    self.settings.save();
                    match result {
                        Ok(Some(rel)) => {
                            let waits = self.waiting.as_deref() == Some(rel.version.as_str());
                            match on_newer(&self.settings, manual, &rel.version, now_secs()) {
                                // Asked for already, but Flint did not quit for it: nothing to ask again.
                                Found::Offer if waits && self.asked_install && !manual => {}
                                Found::Offer => self.offer = Some(rel.clone()),
                                // One window does it, and not while the user has an offer open to decide on.
                                Found::Install if !self.ephemeral && !waits && self.offer.is_none() => {
                                    self.download(ctx, rel.clone(), Download::ByItself);
                                }
                                Found::Install | Found::Nothing => {}
                            }
                            self.latest = Latest::Newer(rel);
                        }
                        Ok(None) => self.latest = Latest::Current,
                        Err(e) => {
                            if manual {
                                self.update_error = Some(e);
                            }
                        }
                    }
                }
                UpdateMsg::Downloaded { release, result } => {
                    let asked = self.downloading.take() == Some(Download::Asked);
                    match result {
                        // Closed the offer while it was downloading: then not now.
                        Ok(()) if asked && self.offer.is_none() => {}
                        Ok(()) => {
                            self.waiting = Some(release.version);
                            if asked {
                                self.asked_install = true;
                                self.reopen = true;
                                self.offer = None;
                                // Asks first, as every way to quit does.
                                ctx.send_viewport_cmd(ViewportCommand::Close);
                            }
                        }
                        Err(e) => {
                            // Only the fixed code goes to usage data; the message stays on screen.
                            self.telemetry.record(self.settings.share_usage, "update_failed", json!({ "reason": e.code }));
                            if asked {
                                self.update_error = Some(e.message);
                            } else if e.code != "download" {
                                // Trying again would not help, so the user hears of the version the usual way. A download
                                // that was cut short says nothing: the next check tries again.
                                self.settings.failed_version = Some(release.version.clone());
                                self.settings.save();
                                self.offer = Some(release);
                            }
                        }
                    }
                }
                UpdateMsg::Notes { asked: true, result } => {
                    // Closed while it was loading: nothing to show any more.
                    if self.whats_new.is_some() {
                        self.whats_new = Some(match result {
                            Ok(Some(notes)) if !notes.trim().is_empty() => WhatsNew::Notes(notes),
                            Ok(_) => WhatsNew::Failed(format!("Flint {} has no release notes yet.", env!("CARGO_PKG_VERSION"))),
                            Err(e) => WhatsNew::Failed(e),
                        });
                    }
                }
                UpdateMsg::Notes { asked: false, result } => {
                    if self.news == News::Loading {
                        // Without notes (no connection, a build that is not out yet) the next start tries again.
                        self.news = match result {
                            Ok(Some(notes)) if !notes.trim().is_empty() => News::Ready(notes),
                            _ => News::Done,
                        };
                    }
                }
            }
        }
        // Automatic checks: 10 s after launch, then every 6 h, only while enabled.
        if self.settings.check_updates && !self.checking && self.downloading.is_none() && Instant::now() >= self.next_auto_check {
            self.next_auto_check = Instant::now() + UPDATE_EVERY;
            self.start_check(ctx, false);
        }
        ctx.request_repaint_after(UPDATE_FIRST);
    }

    /// Download and verify a release in the background. `updater::put_in_place` does the rest when Flint quits.
    fn download(&mut self, ctx: &egui::Context, release: Release, download: Download) {
        self.downloading = Some(download);
        if download == Download::Asked {
            self.update_error = None;
        }
        let tx = self.update_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = updater::download(&release);
            let _ = tx.send(UpdateMsg::Downloaded { release, result });
            ctx.request_repaint();
        });
    }

    /// The last thing before Flint ends: put a waiting version in place, for the next start.
    fn finish_update(&mut self) {
        // Another window may have changed the switch, or downloaded the version that waits.
        let mut saved = Settings::load();
        let asked = self.asked_install;
        match updater::put_in_place(self.reopen, |version| asked || saved.installs_by_itself(version)) {
            Ok(_) => {}
            Err(e) => {
                self.telemetry.record(self.settings.share_usage, "update_failed", json!({ "reason": e.code }));
                // The copy that is there stays, and the next check offers the version instead.
                if let Some(version) = self.waiting.take() {
                    saved.failed_version = Some(version);
                    saved.save();
                }
            }
        }
        if self.reopen {
            updater::reopen();
        }
    }

    /// What is known about updates, for About and Settings → Updates.
    fn update_line(&self) -> UpdateLine {
        let last = (self.settings.last_checked > 0).then(|| format!("Last checked {}", ago(self.settings.last_checked)));
        let busy = self.checking || self.downloading.is_some();
        let waiting = self.waiting.as_deref().filter(|v| self.asked_install || self.settings.installs_by_itself(v));
        let (text, checked) = if self.downloading == Some(Download::Asked) {
            ("Installing…".to_string(), None)
        } else if self.downloading.is_some() {
            ("Downloading…".to_string(), None)
        } else if self.checking {
            ("Checking for updates…".to_string(), None)
        } else if let Some(error) = &self.update_error {
            (error.clone(), None)
        } else {
            match &self.latest {
                Latest::Newer(rel) if waiting == Some(rel.version.as_str()) => (format!("Flint {} is ready for the next start", rel.version), last),
                Latest::Newer(rel) => (format!("Flint {} is available", rel.version), last),
                Latest::Current => ("Flint is up to date".to_string(), last),
                Latest::Unknown => (last.unwrap_or_else(|| "Not checked yet".to_string()), None),
            }
        };
        UpdateLine {
            text,
            failed: !busy && self.update_error.is_some(),
            checked,
            newer: matches!(self.latest, Latest::Newer(_)),
            busy,
        }
    }

    /// The button next to the update line: the offer when a newer version is known, else a check.
    fn update_clicked(&mut self, check_now: &mut bool) {
        match &self.latest {
            Latest::Newer(rel) => self.offer = Some(rel.clone()),
            _ => *check_now = true,
        }
    }

    /// Load the running version's release notes and show them.
    fn show_whats_new(&mut self, ctx: &egui::Context) {
        self.feature("whats_new");
        self.whats_new = Some(WhatsNew::Loading);
        // Opened by hand: then it does not open by itself any more.
        if self.news != News::Done {
            self.news = News::Done;
            self.seen.record(env!("CARGO_PKG_VERSION"));
        }
        self.load_notes(ctx, true);
    }

    fn load_notes(&self, ctx: &egui::Context, asked: bool) {
        let tx = self.update_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(UpdateMsg::Notes { asked, result: updater::release_notes(env!("CARGO_PKG_VERSION")) });
            ctx.request_repaint();
        });
    }

    /// An item of the Mac app menu.
    #[cfg(target_os = "macos")]
    fn menu_command(&mut self, command: crate::menu::Command, ctx: &egui::Context) {
        use crate::menu::Command;
        match command {
            Command::About => {
                self.settings_page = SettingsPage::About;
                self.settings_open = true;
            }
            Command::CheckForUpdates => {
                // The page says how it went; a newer version also opens its offer.
                self.settings_page = SettingsPage::Updates;
                self.settings_open = true;
                self.feature("check_updates");
                self.start_check(ctx, true);
            }
            Command::Settings => {
                self.settings_open = true;
                self.feature("settings");
            }
            Command::Quit => self.quit_prompt = true,
        }
    }

    // Input

    /// Mark the panes of the active tab as on screen, so only their output wakes the UI.
    fn sync_visibility(&self) {
        for (index, tab) in self.tabs.iter().enumerate() {
            let mut ids = Vec::new();
            tab.layout.panes(&mut ids);
            for id in ids {
                if let Some(pane) = self.panes.get(&id) {
                    pane.visible.store(index == self.active, std::sync::atomic::Ordering::Relaxed);
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // macOS: ⌘ and ⌘⇧/⌘⌥. Elsewhere ⌘ would be Ctrl, which the shell needs (Ctrl+C, Ctrl+D…),
        // so the app's shortcuts use Ctrl+Shift, Ctrl+Shift+Alt and Ctrl+Alt instead.
        #[cfg(target_os = "macos")]
        let (cmd, cmd_shift, cmd_alt) = (Modifiers::COMMAND, Modifiers::COMMAND | Modifiers::SHIFT, Modifiers::COMMAND | Modifiers::ALT);
        #[cfg(not(target_os = "macos"))]
        let (cmd, cmd_shift, cmd_alt) = (
            Modifiers::CTRL | Modifiers::SHIFT,
            Modifiers::CTRL | Modifiers::SHIFT | Modifiers::ALT,
            Modifiers::CTRL | Modifiers::ALT,
        );
        let ctrl = Modifiers::CTRL;
        let ctrl_shift = Modifiers::CTRL | Modifiers::SHIFT;
        let sc = |m, k| KeyboardShortcut::new(m, k);

        let consume = |ctx: &egui::Context, s: KeyboardShortcut| ctx.input_mut(|i| i.consume_shortcut(&s));

        if consume(ctx, sc(cmd, Key::T)) {
            self.new_tab(ctx);
        }
        if consume(ctx, sc(cmd, Key::W)) {
            self.ask_close_pane(ctx);
        }
        if consume(ctx, sc(cmd, Key::N)) {
            self.new_window();
        }
        if consume(ctx, sc(cmd, Key::ArrowUp)) {
            self.jump_prompt(true);
        }
        if consume(ctx, sc(cmd, Key::ArrowDown)) {
            self.jump_prompt(false);
        }
        if consume(ctx, sc(cmd_shift, Key::I)) {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.broadcast = !tab.broadcast;
            }
            self.feature("broadcast");
        }
        if consume(ctx, sc(cmd_shift, Key::Enter)) {
            self.toggle_zoom();
        }
        if consume(ctx, sc(cmd_shift, Key::S)) {
            self.export_scrollback();
        }
        if consume(ctx, sc(cmd_shift, Key::T)) {
            if let Some(cwd) = self.closed_cwds.pop() {
                self.new_tab_in(ctx, Some(cwd));
            }
        }
        // Shift first: egui lets a shortcut without Shift match a press that has Shift too,
        // so ⌘D would otherwise swallow ⌘⇧D.
        if consume(ctx, sc(cmd_shift, Key::D)) {
            self.split(ctx, false);
        }
        if consume(ctx, sc(cmd, Key::D)) {
            self.split(ctx, true);
        }
        if consume(ctx, sc(cmd, Key::Plus)) || consume(ctx, sc(cmd, Key::Equals)) {
            self.settings.font_size = (self.settings.font_size + 1.0).min(32.0);
            self.settings.save();
        }
        if consume(ctx, sc(cmd, Key::Minus)) {
            self.settings.font_size = (self.settings.font_size - 1.0).max(8.0);
            self.settings.save();
        }
        if consume(ctx, sc(cmd, Key::Num0)) {
            self.settings.font_size = 13.0;
            self.settings.save();
        }
        if consume(ctx, sc(cmd, Key::F)) {
            let query = self.find.take().map(|(q, _)| q).unwrap_or_default();
            self.find = Some((query, true));
        }
        if consume(ctx, sc(cmd, Key::A)) {
            self.select_all_focused();
        }
        if consume(ctx, sc(cmd, Key::Q)) {
            self.quit_prompt = true;
        }
        #[cfg(target_os = "macos")]
        let fullscreen_key = sc(Modifiers::COMMAND | Modifiers::CTRL, Key::F);
        #[cfg(not(target_os = "macos"))]
        let fullscreen_key = sc(Modifiers::NONE, Key::F11);
        if consume(ctx, fullscreen_key) {
            let full = ctx.input(|i| i.viewport().fullscreen).unwrap_or(false);
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
        }
        if consume(ctx, sc(cmd, Key::K)) {
            self.clear_focused();
        }
        if consume(ctx, sc(cmd, Key::E)) {
            self.sidebar = !self.sidebar;
            self.feature("sidebar");
        }
        if consume(ctx, sc(cmd, Key::Comma)) {
            self.settings_open = true;
            self.feature("settings");
        }
        if consume(ctx, sc(cmd, Key::J)) {
            let n = self.tabs.len();
            if let Some(i) = (1..=n).map(|k| (self.active + k) % n).find(|&i| self.tabs[i].attention) {
                self.select_tab(i);
            }
        }
        if consume(ctx, sc(ctrl, Key::Tab)) && !self.tabs.is_empty() {
            self.select_tab((self.active + 1) % self.tabs.len());
        }
        if consume(ctx, sc(ctrl_shift, Key::Tab)) && !self.tabs.is_empty() {
            let n = self.tabs.len();
            self.select_tab((self.active + n - 1) % n);
        }
        for (i, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9]
            .into_iter()
            .enumerate()
        {
            if consume(ctx, sc(cmd, key)) {
                self.select_tab(i);
            }
        }
        for (key, dx, dy) in [(Key::ArrowLeft, -1.0, 0.0), (Key::ArrowRight, 1.0, 0.0), (Key::ArrowUp, 0.0, -1.0), (Key::ArrowDown, 0.0, 1.0)] {
            if consume(ctx, sc(cmd_alt, key)) {
                self.move_focus(dx, dy);
            }
        }
    }

    /// ⌘N: a second copy of Flint with one new tab. It is a separate process, so each window
    /// has its own terminals; settings are read when it starts.
    fn new_window(&mut self) {
        if let Ok(exe) = std::env::current_exe() {
            // Not waited for: the child lives on its own, and Flint does not have to stay open for it.
            let _ = std::process::Command::new(exe).arg("--new-window").spawn();
        }
    }

    /// ⌘↑ / ⌘↓: scroll the focused pane to the previous / next command prompt. Down past the
    /// last prompt goes to the bottom.
    fn jump_prompt(&mut self, up: bool) {
        self.feature("prompt_jump");
        let Some(tab) = self.tabs.get(self.active) else { return };
        let Some(pane) = self.panes.get(&tab.focused) else { return };
        let mut term = pane.term.lock();
        let history = term.grid().history_size() as i64;
        let offset = term.grid().display_offset() as i64;
        if let Some(target) = prompt_offset(up, &pane.prompts, history, offset) {
            term.scroll_display(Scroll::Delta((target - offset) as i32));
        }
    }

    /// Save the focused pane's scrollback and screen to a text file in Downloads, then show it.
    fn export_scrollback(&mut self) {
        self.feature("export_scrollback");
        let Some(tab) = self.tabs.get(self.active) else { return };
        let Some(pane) = self.panes.get(&tab.focused) else { return };
        let text = {
            let term = pane.term.lock();
            let grid = term.grid();
            let mut lines: Vec<String> = (-(grid.history_size() as i32)..pane.rows as i32)
                .map(|line| {
                    let row: String = (0..pane.cols).map(|c| grid[Line(line)][Column(c)].c).collect();
                    row.trim_end().to_string()
                })
                .collect();
            while lines.last().is_some_and(|l| l.is_empty()) {
                lines.pop();
            }
            lines.join("\n")
        };
        let dir = dirs::download_dir().unwrap_or_else(home_dir);
        let path = dir.join(format!("Flint-{}.txt", crate::util::now_secs()));
        if std::fs::write(&path, text + "\n").is_ok() {
            crate::util::reveal(&path);
        }
    }

    fn move_focus(&mut self, dx: f32, dy: f32) {
        // Layout rects are recomputed while painting; reuse the last frame's answer.
        let Some(tab) = self.tabs.get(self.active) else { return };
        if tab.zoomed {
            return; // only one pane is on screen
        }
        let rects = self.last_rects.get(&self.active).cloned().unwrap_or_default();
        if let Some(next) = neighbour(&rects, tab.focused, dx, dy) {
            self.tabs[self.active].focused = next;
        }
    }

    fn handle_text_input(&mut self, ctx: &egui::Context) {
        let popup = self.confirm_open() || self.font_picker;
        if !popup && self.find.is_none() && self.renaming.is_none() {
            release_focus(ctx);
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        if !popup {
            keep_focus_off_widgets(ctx);
        }
        let events = ctx.input(|i| i.events.clone());
        let Some(tab) = self.tabs.get(self.active) else { return };
        let focused = tab.focused;
        // Broadcast: every pane of the tab gets what is typed; otherwise only the focused pane.
        let targets: Vec<PaneId> = if tab.broadcast {
            let mut ids = Vec::new();
            tab.layout.panes(&mut ids);
            ids
        } else {
            vec![focused]
        };
        let sinks: Vec<&Pane> = targets.iter().filter_map(|id| self.panes.get(id)).collect();
        let Some(pane) = self.panes.get(&focused) else { return };
        let app_cursor = pane.term.lock().mode().contains(TermMode::APP_CURSOR);
        let kitty = pane.term.lock().mode().contains(TermMode::DISAMBIGUATE_ESC_CODES);
        // Typing goes to the bottom of the output, as in every terminal.
        if events.iter().any(|e| matches!(e, Event::Key { pressed: true, .. } | Event::Text(_))) {
            for p in &sinks {
                p.term.lock().scroll_display(Scroll::Bottom);
            }
            self.last_input = Instant::now();
        }
        // With Option as Meta, Option+letter arrives as a key press (ESC + letter) and also as the
        // composed character in a text event; the text event is dropped in that frame.
        // While a confirmation is open, keys belong to it (Enter confirms, Esc cancels), not to the shell.
        let events = if self.confirm_open() { Vec::new() } else { events };
        let option_meta = self.settings.option_as_meta;
        let meta_frame = option_meta
            && events.iter().any(|e| matches!(e, Event::Key { key, pressed: true, modifiers, .. } if meta_letter(*key, *modifiers).is_some()));
        for event in events {
            match event {
                Event::Key { key, pressed: true, modifiers, .. } => {
                    if key == Key::Enter {
                        pane.last_enter.set(Some(Instant::now()));
                    }
                    if option_meta {
                        if let Some(bytes) = meta_letter(key, modifiers) {
                            write_all(&sinks, &bytes);
                            continue;
                        }
                    }
                    // A program that asked for the kitty protocol gets Shift+Enter and friends unambiguously.
                    if kitty {
                        if let Some(bytes) = kitty_bytes(key, modifiers) {
                            write_all(&sinks, &bytes);
                            continue;
                        }
                    }
                    if let Some(bytes) = key_bytes(key, modifiers, app_cursor) {
                        write_all(&sinks, &bytes);
                    }
                }
                Event::Text(_) if meta_frame => {}
                Event::Text(text) => write_all(&sinks, text.as_bytes()),
                // Input methods (Telex, Unikey, …) deliver the finished text as a commit.
                Event::Ime(egui::ImeEvent::Commit(text)) => {
                    self.preedit.clear();
                    write_all(&sinks, text.as_bytes());
                }
                Event::Ime(egui::ImeEvent::Preedit(text)) => self.preedit = text,
                Event::Paste(text) => {
                    for p in &sinks {
                        write_paste(p, &text);
                    }
                }
                // Elsewhere Ctrl+C is the interrupt key and Ctrl+Shift+C copies; Ctrl+X is a shell key too.
                Event::Copy if cfg!(target_os = "macos") || ctx.input(|i| i.modifiers.shift) => {
                    let text = pane.term.lock().selection_to_string();
                    if let Some(text) = text {
                        ctx.copy_text(text);
                    }
                }
                Event::Copy => write_all(&sinks, b"\x03"),
                Event::Cut if !cfg!(target_os = "macos") => write_all(&sinks, b"\x18"),
                _ => {}
            }
        }
    }

    // Painting

    fn sidebar_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = self.pal;
        let cmd_held = ui.input(|i| i.modifiers.command);
        let mut select = None;
        let mut close = None;
        let mut rename = None;
        let mut row_rects = Vec::new();
        ui.add_space(6.0);
        for i in 0..self.tabs.len() {
            let (title, sub) = self.tab_label(i);
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), TAB_ROW), Sense::click());
            row_rects.push(rect);
            // A press on this row starts a possible drag; the pointer is tracked below.
            if resp.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
                if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                    self.tab_press = Some((i, p));
                    self.tab_dragging = false;
                }
            }
            let hovered = resp.hovered();
            let active = i == self.active;
            let attention = self.tabs[i].attention;
            // The close mark's hit area is 22 pt, on the row, so a click lands on it.
            let x_rect = Rect::from_center_size(Pos2::new(rect.right() - 20.0, rect.center().y), Vec2::splat(22.0));

            let body = rect.shrink2(Vec2::new(6.0, 1.0));
            if active {
                ui.painter().rect_filled(body, 8.0, pal.selected);
            } else if hovered {
                ui.painter().rect_filled(body, 8.0, pal.hover);
            }
            let x = rect.left() + 16.0;
            if self.renaming == Some(i) {
                let edit_rect = Rect::from_min_max(Pos2::new(x - 4.0, rect.top() + 6.0), Pos2::new(rect.right() - 10.0, rect.top() + 26.0));
                let edit = ui.put(
                    edit_rect,
                    egui::TextEdit::singleline(&mut self.rename_buf).font(FontId::proportional(13.0)),
                );
                if self.rename_focus {
                    edit.request_focus();
                    self.rename_focus = false;
                }
                if ui.input(|inp| inp.key_pressed(Key::Escape)) {
                    self.renaming = None;
                } else if edit.lost_focus() {
                    self.commit_rename();
                }
            } else {
                ui.painter().text(Pos2::new(x, rect.top() + 10.0), egui::Align2::LEFT_TOP, &title, FontId::proportional(13.0), pal.text);
            }
            if let Some(sub) = &sub {
                ui.painter().text(Pos2::new(x, rect.top() + 28.0), egui::Align2::LEFT_TOP, sub, FontId::monospace(11.0), pal.muted);
            }

            // Right edge: the number while ⌘ is held (orange when this tab needs you), else the
            // close mark on hover. The red dot sits just left of whichever is shown.
            let slot = rect.right() - 14.0;
            let showing = if cmd_held && i < 9 {
                let color = if attention { pal.accent } else { pal.muted };
                ui.painter().text(Pos2::new(slot, rect.center().y), egui::Align2::RIGHT_CENTER, (i + 1).to_string(), FontId::monospace(12.0), color);
                true
            } else if hovered {
                let over = ui.input(|inp| inp.pointer.hover_pos()).is_some_and(|p| x_rect.contains(p));
                ui.painter().text(
                    x_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "×",
                    FontId::proportional(15.0),
                    if over { pal.text } else { pal.muted },
                );
                true
            } else {
                false
            };
            if attention {
                let dot_x = if showing { slot - 26.0 } else { slot - 4.0 };
                ui.painter().circle_filled(Pos2::new(dot_x, rect.center().y), 4.0, pal.attention);
            }

            // Clicks: the mark closes, the rest of the row selects. Middle click closes.
            if resp.clicked() && !self.tab_dragging {
                let on_mark = hovered && resp.interact_pointer_pos().is_some_and(|p| x_rect.contains(p));
                if on_mark {
                    close = Some(i);
                } else {
                    select = Some(i);
                }
            }
            if resp.clicked_by(egui::PointerButton::Middle) {
                close = Some(i);
            }
            if resp.double_clicked() {
                rename = Some(i);
            }
            if resp.secondary_clicked() {
                if let Some(p) = resp.interact_pointer_pos() {
                    self.tab_menu = Some((i, p));
                }
            }
        }
        // Dragging a tab: once the pointer has moved a few points from the press, it follows the
        // pointer, and a line shows where it will land. Releasing moves the tab there.
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let down = ui.input(|i| i.pointer.primary_down());
        if let Some((from, start)) = self.tab_press {
            if down {
                if pointer.is_some_and(|p| (p.y - start.y).abs() > 6.0) {
                    self.tab_dragging = true;
                }
                if self.tab_dragging {
                    if let Some(to) = pointer.and_then(|p| row_rects.iter().position(|r| p.y >= r.top() && p.y < r.bottom())) {
                        let r = row_rects[to];
                        let y = if to < from || (to == from) { r.top() } else { r.bottom() };
                        ui.painter().rect_filled(Rect::from_min_size(Pos2::new(r.left() + 8.0, y - 1.0), Vec2::new(r.width() - 16.0, 2.0)), 1.0, pal.accent);
                    }
                    ui.ctx().request_repaint();
                }
            } else {
                if self.tab_dragging {
                    if let Some(to) = pointer.and_then(|p| row_rects.iter().position(|r| p.y >= r.top() && p.y < r.bottom())) {
                        if to != from {
                            self.move_tab(from, to);
                        }
                    }
                }
                self.tab_press = None;
                // The release that ends a drag must not also select a tab (see the click above).
                self.tab_dragging = false;
            }
        }
        if let Some(i) = select {
            self.select_tab(i);
        }
        if let Some(i) = rename {
            self.start_rename(i);
        }
        if let Some(i) = close {
            self.ask_close_tab(i, ctx);
        }
    }

    /// Move a tab to a new position, keeping the active tab active.
    fn move_tab(&mut self, from: usize, to: usize) {
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = if self.active == from {
            to
        } else if from < self.active && self.active <= to {
            self.active - 1
        } else if to <= self.active && self.active < from {
            self.active + 1
        } else {
            self.active
        };
    }

    fn start_rename(&mut self, index: usize) {
        self.renaming = Some(index);
        self.rename_buf = self.tab_label(index).0;
        self.rename_focus = true;
    }

    fn commit_rename(&mut self) {
        if let Some(i) = self.renaming.take() {
            let name = self.rename_buf.trim();
            self.tabs[i].custom_title = (!name.is_empty()).then(|| name.to_string());
        }
    }

    /// ⌘A: select the whole scrollback and screen of the focused pane.
    fn select_all_focused(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let Some(pane) = self.panes.get(&tab.focused) else { return };
        let mut term = pane.term.lock();
        let top = term.grid().topmost_line();
        let bottom = term.grid().bottommost_line();
        let last = Column(pane.cols.saturating_sub(1));
        let mut sel = Selection::new(SelectionType::Simple, Point::new(top, Column(0)), Side::Left);
        sel.update(Point::new(bottom, last), Side::Right);
        term.selection = Some(sel);
        drop(term);
        self.panes.get_mut(&tab.focused).map(|p| p.paint.invalidate = true);
    }

    /// ⌘K: clear the scrollback and the screen; the shell redraws its prompt at the top.
    fn clear_focused(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let Some(pane) = self.panes.get_mut(&tab.focused) else { return };
        {
            // Move the visible lines into history, then drop all history: the screen is empty.
            let mut term = pane.term.lock();
            let grid = term.grid_mut();
            grid.clear_viewport::<alacritty_terminal::vte::ansi::Color>();
            grid.clear_history();
            // The cursor goes to the top-left, where the prompt is redrawn.
            grid.cursor.point = Point::new(Line(0), Column(0));
        }
        pane.paint.invalidate = true;
        // Ctrl+L: the shell redraws its prompt at the top of the empty screen.
        pane.write(b"\x0c");
    }

    fn central_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cell: Vec2, font: &FontId) {
        let pal = self.pal;
        let tab_index = self.active;
        let full = ui.available_rect_before_wrap();
        let area = full.shrink(PAD);
        let tab_layout = self.tabs[tab_index].layout.clone();
        let focused = self.tabs[tab_index].focused;

        let mut rects = Vec::new();
        tab_layout.rects(area, &mut rects);
        let zoomed = self.tabs[tab_index].zoomed;
        if zoomed {
            rects.retain(|(id, _)| *id == focused);
            for (_, r) in rects.iter_mut() {
                *r = area;
            }
        }
        self.last_rects.insert(tab_index, rects.clone());
        let mut pane_to_close: Option<PaneId> = None;

        // A dialog, a menu or the What's New card is under the pointer: the mouse is not the terminal's.
        let under_pointer = ctx.input(|i| i.pointer.latest_pos()).and_then(|p| ctx.layer_id_at(p));
        let covered = under_pointer.is_some_and(|layer| layer.order != egui::Order::Background);

        let painter = ui.painter_at(full);
        painter.rect_filled(full, 0.0, pal.bg);

        for (id, rect) in &rects {
            let is_focused = *id == focused;
            if zoomed && is_focused {
                painter.text(rect.right_top() + Vec2::new(-10.0, 8.0), egui::Align2::RIGHT_TOP, "Zoomed · ⌘⇧↵", FontId::proportional(11.0), pal.muted);
            }
            let card_bg = if is_focused { pal.pane_active } else { pal.pane_inactive };
            painter.rect_filled(*rect, CARD_RADIUS, card_bg);
            // A lone pane has no neighbour to tell apart, so it gets no outline.
            if rects.len() > 1 {
                if is_focused {
                    render::focus_ring(&painter, *rect, CARD_RADIUS, &pal);
                } else {
                    painter.rect_stroke(rect.shrink(0.5), CARD_RADIUS, Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);
                }
            }

            let text_rect = rect.shrink(TEXT_INSET);
            let (cols, rows) = render::grid_fit(text_rect, cell);
            let show_cursor = is_focused && self.cursor_on();
            if let Some(pane) = self.panes.get_mut(id) {
                pane.resize(cols, rows, (cell.x, cell.y));
                let look = render::Look { pal: &pal, font, cell, paper: card_bg };
                render::draw_pane(&painter, pane, text_rect.min, &look, show_cursor);
                if pane.exited {
                    painter.text(
                        rect.left_bottom() + Vec2::new(14.0, -12.0),
                        egui::Align2::LEFT_BOTTOM,
                        if cfg!(target_os = "macos") { "Process ended · ⌘W closes the pane" } else { "Process ended · Ctrl+Shift+W closes the pane" },
                        FontId::proportional(12.0),
                        pal.muted,
                    );
                }
            }

            // The bell flashes the pane's outline briefly.
            if let Some(at) = self.bell_flash.get(id).copied() {
                if at.elapsed() < Duration::from_millis(250) {
                    painter.rect_stroke(rect.shrink(1.0), CARD_RADIUS, Stroke::new(2.0_f32, pal.accent), egui::StrokeKind::Inside);
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
            }
            // Text being composed by an input method is shown at the cursor, underlined.
            if is_focused && !self.preedit.is_empty() {
                if let Some(pane) = self.panes.get(id) {
                    let term = pane.term.lock();
                    let cursor = term.renderable_content().cursor.point;
                    let row = cursor.line.0 + term.grid().display_offset() as i32;
                    drop(term);
                    if row >= 0 {
                        let pos = text_rect.min + Vec2::new(cursor.column.0 as f32 * cell.x, row as f32 * cell.y);
                        let galley = painter.layout_no_wrap(self.preedit.clone(), font.clone(), pal.text);
                        let width = galley.size().x;
                        painter.galley(pos, galley, pal.text);
                        painter.rect_filled(Rect::from_min_size(Pos2::new(pos.x, pos.y + cell.y - 2.0), Vec2::new(width, 1.0)), 0.0, pal.text);
                    }
                }
            }
            let resp = ui.interact(*rect, Id::new(("pane", *id)), Sense::click_and_drag());
            if resp.clicked() || resp.drag_started() || resp.secondary_clicked() {
                self.tabs[tab_index].focused = *id;
            }
            if resp.secondary_clicked() {
                if let Some(p) = resp.interact_pointer_pos() {
                    self.pane_menu = Some((*id, p));
                }
            }
            // With several panes, a × appears at the top right of the pane under the pointer.
            let mut over_close = false;
            if rects.len() > 1 {
                let mark = Rect::from_center_size(Pos2::new(rect.right() - 16.0, rect.top() + 16.0), Vec2::splat(20.0));
                let hover = ui.input(|i| i.pointer.hover_pos()).filter(|_| !covered);
                if hover.is_some_and(|p| rect.contains(p)) {
                    over_close = hover.is_some_and(|p| mark.contains(p));
                    painter.text(mark.center(), egui::Align2::CENTER_CENTER, "×", FontId::proportional(15.0), if over_close { pal.text } else { pal.muted });
                    if ui.input(|i| i.pointer.primary_clicked()) && over_close {
                        pane_to_close = Some(*id);
                    }
                }
            }
            // Links (web addresses, OSC 8 links, file paths) are underlined under the pointer with
            // the hand cursor; ⌘-click opens them.
            let hover_link = ui.input(|i| i.pointer.hover_pos()).filter(|_| resp.hovered()).and_then(|pos| {
                let pane = self.panes.get(id)?;
                let term = pane.term.lock();
                let offset = term.grid().display_offset();
                let point = render::grid_point(pos, text_rect.min, cell, pane.cols, pane.rows, offset);
                link_at(&term, point, pane.cwd.as_deref()).map(|link| (link, offset))
            });
            let over_link = hover_link.is_some();
            if let Some((link, offset)) = hover_link {
                let row = link.line.0 + offset as i32;
                if row >= 0 {
                    // Where an underline of the text itself is, so a link that has one doesn't get two.
                    let lines = render::Lines::new(&painter, font, cell);
                    let y = text_rect.min.y + row as f32 * cell.y + lines.under;
                    let x0 = text_rect.min.x + link.start as f32 * cell.x;
                    let x1 = text_rect.min.x + link.end as f32 * cell.x;
                    painter.rect_filled(Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x1, y + lines.thick)), 0.0, pal.accent);
                }
                if resp.clicked() && ctx.input(|i| i.modifiers.command) {
                    match link.action {
                        LinkAction::Url(url) => crate::util::open_url(&url),
                        LinkAction::File { path, line } => {
                            self.feature("open_file");
                            crate::util::open_in_editor(&path, line, &self.settings.editor);
                        }
                    }
                }
            }
            // A program that asked for mouse reports gets the mouse; Shift keeps selection for us.
            let shift = ctx.input(|i| i.modifiers.shift);
            let mouse_mode = self.panes.get(id).is_some_and(|p| !p.exited && p.term.lock().mode().intersects(TermMode::MOUSE_MODE));
            // The pointer: a selection being dragged keeps it outside the pane too.
            if (resp.hovered() || resp.dragged()) && !covered && !over_close {
                let asked = self.panes.get(id).and_then(|p| p.pointer.get());
                ctx.set_cursor_icon(crate::pointer::over_text(over_link, mouse_mode, shift, asked));
            }
            if mouse_mode && !shift {
                self.mouse_report(ctx, *id, *rect, text_rect.min, cell, covered);
                continue;
            }
            let pointer = resp.interact_pointer_pos();
            let Some(pane) = self.panes.get_mut(id) else { continue };
            if resp.drag_started() {
                if let Some(pos) = pointer {
                    let mut term = pane.term.lock();
                    let offset = term.grid().display_offset();
                    let point = render::grid_point(pos, text_rect.min, cell, pane.cols, pane.rows, offset);
                    term.selection = Some(Selection::new(SelectionType::Simple, point, Side::Left));
                    self.mouse_pane = Some(*id);
                }
                pane.paint.invalidate = true;
            } else if resp.dragged() && self.mouse_pane == Some(*id) {
                if let Some(pos) = pointer {
                    let mut term = pane.term.lock();
                    let offset = term.grid().display_offset();
                    let point = render::grid_point(pos, text_rect.min, cell, pane.cols, pane.rows, offset);
                    if let Some(sel) = term.selection.as_mut() {
                        sel.update(point, Side::Right);
                    }
                }
                pane.paint.invalidate = true;
            }
            if resp.drag_stopped() && self.settings.copy_on_select {
                let text = pane.term.lock().selection_to_string();
                if let Some(text) = text.filter(|t| !t.is_empty()) {
                    ctx.copy_text(text);
                }
            }
            if resp.clicked() {
                pane.term.lock().selection = None;
                pane.paint.invalidate = true;
            }
            // Middle click pastes the clipboard (a setting; off by default).
            if self.settings.middle_click_paste && resp.clicked_by(egui::PointerButton::Middle) {
                if let Some(text) = arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok().filter(|t| !t.is_empty()) {
                    write_paste(pane, &text);
                }
            }
            // Double click selects a word, triple click a whole line (copied when copy-on-select is on).
            if resp.double_clicked() || resp.triple_clicked() {
                if let Some(pos) = pointer {
                    let mut term = pane.term.lock();
                    let offset = term.grid().display_offset();
                    let point = render::grid_point(pos, text_rect.min, cell, pane.cols, pane.rows, offset);
                    let kind = if resp.triple_clicked() { SelectionType::Lines } else { SelectionType::Semantic };
                    term.selection = Some(Selection::new(kind, point, Side::Left));
                    let text = term.selection_to_string();
                    drop(term);
                    if self.settings.copy_on_select {
                        if let Some(text) = text.filter(|t| !t.is_empty()) {
                            ctx.copy_text(text);
                        }
                    }
                    pane.paint.invalidate = true;
                }
            }
            if resp.hovered() {
                let delta = ctx.input(|i| i.raw_scroll_delta.y);
                let lines = (delta / cell.y).round() as i32;
                if lines != 0 {
                    let mode = *pane.term.lock().mode();
                    // A full-screen program (less, vim) with no mouse mode: the wheel presses the arrow keys,
                    // as Terminal.app does, because the screen has no scrollback of its own.
                    if mode.contains(TermMode::ALT_SCREEN) {
                        pane.write(&wheel_arrows(lines, mode.contains(TermMode::APP_CURSOR)));
                    } else {
                        pane.term.lock().scroll_display(Scroll::Delta(lines));
                    }
                }
            }
        }
        if !ctx.input(|i| i.pointer.primary_down()) {
            self.mouse_pane = None;
        }
        // Dividers between panes: drag the gap to move the edge. The drag changes the split's
        // ratio in the layout; the next frame paints the new sizes.
        if rects.len() > 1 {
            for divider in tab_layout.dividers(area) {
                let resp = ui.interact(divider.gap, Id::new(("divider", tab_index, divider.index)), Sense::drag());
                let active = resp.hovered() || resp.dragged();
                if active {
                    let icon = if divider.vertical { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical };
                    ctx.set_cursor_icon(icon);
                    let line = if divider.vertical {
                        Rect::from_center_size(divider.gap.center(), Vec2::new(2.0, divider.gap.height() - 12.0))
                    } else {
                        Rect::from_center_size(divider.gap.center(), Vec2::new(divider.gap.width() - 12.0, 2.0))
                    };
                    painter.rect_filled(line, 1.0, pal.accent);
                }
                if resp.dragged() {
                    let d = resp.drag_delta();
                    let delta = if divider.vertical { d.x } else { d.y };
                    self.tabs[tab_index].layout.resize_split(divider.index, divider.area, delta);
                }
            }
        }

        if let Some(id) = pane_to_close {
            self.tabs[tab_index].focused = id;
            self.ask_close_pane(ctx);
        }
        ui.allocate_rect(full, Sense::hover());
    }

    fn settings_ui(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let pal = self.pal;
        let size = Vec2::new(780.0, 540.0);
        let mut changed = false;
        let mut font_changed = false;
        let mut check_now = false;
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));

        // Dim everything behind the panel; a click on the dimming closes it.
        egui::Area::new(Id::new("settings-backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(Pos2::ZERO)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(ctx.content_rect().size(), Sense::click());
                ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(110));
                if resp.clicked() {
                    close = true;
                }
            });

        egui::Area::new(Id::new("settings-panel"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(pal.bg)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(14.0)
                    .show(ui, |ui| {
                        ui.set_min_size(size);
                        ui.set_max_size(size);
                        ui.horizontal_top(|ui| {
                            // Navigation column
                            ui.allocate_ui_with_layout(Vec2::new(176.0, size.y), egui::Layout::top_down(Align::LEFT), |ui| {
                                ui.add_space(18.0);
                                ui.horizontal(|ui| {
                                    ui.add_space(14.0);
                                    ui.label(RichText::new("SETTINGS").size(11.0).color(pal.muted));
                                });
                                ui.add_space(8.0);
                                for page in SettingsPage::ALL {
                                    ui.horizontal(|ui| {
                                        ui.add_space(8.0);
                                        ui.vertical(|ui| {
                                            ui.set_width(160.0);
                                            if widgets::nav_item(ui, &pal, page.title(), self.settings_page == page).clicked() {
                                                self.settings_page = page;
                                            }
                                        });
                                    });
                                }
                            });
                            // Content column
                            ui.vertical(|ui| {
                                ui.set_width(size.x - 176.0);
                                ui.add_space(18.0);
                                ui.horizontal(|ui| {
                                    ui.add_space(20.0);
                                    ui.label(RichText::new(self.settings_page.title()).size(20.0).color(pal.text).strong());
                                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                        ui.add_space(16.0);
                                        if widgets::button(ui, &pal, "Close", true).clicked() {
                                            close = true;
                                        }
                                    });
                                });
                                ui.add_space(12.0);
                                egui::ScrollArea::vertical().max_height(size.y - 80.0).show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.add_space(20.0);
                                        ui.vertical(|ui| {
                                            ui.set_width(size.x - 176.0 - 40.0);
                                            self.settings_page_body(ui, &pal, ctx, &mut changed, &mut font_changed, &mut check_now);
                                        });
                                    });
                                });
                            });
                        });
                    });
            });

        if close {
            self.settings_open = false;
        }
        if font_changed {
            if self.font_db.is_none() && self.settings.font_family != fonts::BUNDLED && !self.settings.font_family.is_empty() {
                self.font_db = Some(fonts::load_database());
            }
            install_fonts(ctx, &self.settings.font_family, self.font_db.as_ref());
            changed = true;
        }
        if changed {
            self.settings.save();
        }
        if check_now {
            self.feature("check_updates");
            self.start_check(ctx, true);
        }
    }

    /// The rows of the current Settings page.
    fn settings_page_body(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        ctx: &egui::Context,
        changed: &mut bool,
        font_changed: &mut bool,
        check_now: &mut bool,
    ) {
        match self.settings_page {
            SettingsPage::General => {
                section_label(ui, pal, "FONT");
                let current = if self.settings.font_family.is_empty() {
                    fonts::BUNDLED.to_string()
                } else {
                    self.settings.font_family.clone()
                };
                widgets::card(ui, pal, |ui| {
                    widgets::row(ui, pal, "Font", None, |ui| {
                        if widgets::button(ui, pal, &format!("{current}  ▾"), true).clicked() {
                            self.font_picker = !self.font_picker;
                            if self.font_picker && self.font_db.is_none() {
                                self.font_db = Some(fonts::load_database());
                            }
                        }
                    });
                    widgets::divider(ui, pal);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new("~/Work/api  main  ⚡ Hello, Flint")
                                .font(FontId::monospace(self.settings.font_size))
                                .color(pal.text),
                        );
                    });
                    ui.add_space(10.0);
                    widgets::divider(ui, pal);
                    widgets::row(ui, pal, "Font size", None, |ui| {
                        // Right to left: "+" sits at the far edge, then the value, then "−".
                        if widgets::button(ui, pal, "+", self.settings.font_size < 20.0).clicked() {
                            self.settings.font_size = (self.settings.font_size + 1.0).min(20.0);
                            *changed = true;
                        }
                        ui.label(RichText::new(format!("{:.0} pt", self.settings.font_size)).size(13.0).color(pal.text));
                        if widgets::button(ui, pal, "−", self.settings.font_size > 10.0).clicked() {
                            self.settings.font_size = (self.settings.font_size - 1.0).max(10.0);
                            *changed = true;
                        }
                    });
                });
                if self.font_picker {
                    let mut families = vec![fonts::BUNDLED.to_string()];
                    if let Some(db) = &self.font_db {
                        families.extend(fonts::monospace_families(db).into_iter().filter(|f| f != fonts::BUNDLED));
                    }
                    ui.add_space(8.0);
                    widgets::card(ui, pal, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(340.0)
                            .min_scrolled_height(340.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                            for name in &families {
                                if widgets::list_item(ui, pal, name, *name == current).clicked() {
                                    self.settings.font_family = name.clone();
                                    *font_changed = true;
                                    *changed = true;
                                }
                            }
                        });
                    });
                }
            }
            SettingsPage::Appearance => {
                section_label(ui, pal, "APPEARANCE");
                widgets::card(ui, pal, |ui| {
                    widgets::row(ui, pal, "Theme", None, |ui| {
                        *changed |= widgets::segmented(
                            ui,
                            pal,
                            &mut self.settings.theme,
                            &[(ThemeMode::System, "System"), (ThemeMode::Light, "Light"), (ThemeMode::Dark, "Dark")],
                        );
                    });
                });
                section_label(ui, pal, "TERMINAL COLORS");
                widgets::card(ui, pal, |ui| {
                    let custom = self.settings.term_colors.is_some();
                    widgets::row(ui, pal, "Custom colors", Some("The same colors are used in light and dark"), |ui| {
                        if widgets::toggle(ui, pal, &mut { custom }).clicked() {
                            *changed = true;
                            self.settings.term_colors = if custom {
                                None
                            } else {
                                Some(crate::settings::TermColorSettings {
                                    fg: theme::hex_of(pal.term_fg()),
                                    bg: theme::hex_of(pal.term_bg()),
                                    ansi: pal.ansi.iter().map(|c| theme::hex_of(*c)).collect(),
                                })
                            };
                        }
                    });
                    if let Some(colors) = self.settings.term_colors.as_mut() {
                        widgets::divider(ui, pal);
                        widgets::row(ui, pal, "Text and background", None, |ui| {
                            // Right to left: the background is the last one, at the far edge.
                            *changed |= hex_button(ui, &mut colors.bg);
                            *changed |= hex_button(ui, &mut colors.fg);
                        });
                        widgets::divider(ui, pal);
                        // The eight normal colors, and the eight bright ones under them.
                        widgets::row_grid(ui, pal, "ANSI colors", colors.ansi.len(), 8, |ui, i| *changed |= hex_button(ui, &mut colors.ansi[i]));
                        widgets::divider(ui, pal);
                        widgets::row(ui, pal, "Default colors", None, |ui| {
                            if widgets::button(ui, pal, "Restore", true).clicked() {
                                self.settings.term_colors = None;
                                *changed = true;
                            }
                        });
                    }
                });
                self.pal = Palette::new(self.pal.dark).with_custom(self.settings.term_colors.as_ref());
            }
            SettingsPage::Terminal => {
                section_label(ui, pal, "TERMINAL");
                widgets::card(ui, pal, |ui| {
                    widgets::row(ui, pal, "Scrollback", Some("Applies to new tabs"), |ui| {
                        *changed |= ui
                            .add(egui::DragValue::new(&mut self.settings.scrollback).range(1000..=20000).speed(100).suffix(" lines"))
                            .changed();
                    });
                    widgets::divider(ui, pal);
                    widgets::row(ui, pal, "Cursor", None, |ui| {
                        *changed |= widgets::segmented(
                            ui,
                            pal,
                            &mut self.settings.cursor,
                            &[(CursorChoice::Block, "Block"), (CursorChoice::Beam, "Bar"), (CursorChoice::Underline, "Underline")],
                        );
                    });
                    widgets::divider(ui, pal);
                    widgets::row(ui, pal, "Copy on select", None, |ui| {
                        *changed |= widgets::toggle(ui, pal, &mut self.settings.copy_on_select).clicked();
                    });
                    widgets::divider(ui, pal);
                    widgets::row(ui, pal, "Blinking cursor", None, |ui| {
                        *changed |= widgets::toggle(ui, pal, &mut self.settings.cursor_blink).clicked();
                    });
                    widgets::divider(ui, pal);
                    widgets::row(ui, pal, "Option as Meta", Some("Option+B and Option+F move by word in the shell"), |ui| {
                        *changed |= widgets::toggle(ui, pal, &mut self.settings.option_as_meta).clicked();
                    });
                    widgets::divider(ui, pal);
                    widgets::row(ui, pal, "Paste with middle click", None, |ui| {
                        *changed |= widgets::toggle(ui, pal, &mut self.settings.middle_click_paste).clicked();
                    });
                    widgets::divider(ui, pal);
                    widgets::row(ui, pal, "Bell sound", None, |ui| {
                        *changed |= widgets::toggle(ui, pal, &mut self.settings.bell_sound).clicked();
                    });
                    widgets::divider(ui, pal);
                    widgets::row(ui, pal, "Open files with", Some("Runs for file:line links; leave it empty for the default text editor"), |ui| {
                        *changed |= ui
                            .add(egui::TextEdit::singleline(&mut self.settings.editor).desired_width(200.0).background_color(pal.track).hint_text(RichText::new("code -g {file}:{line}").color(pal.muted)))
                            .changed();
                    });
                    // Only macOS has it, so the row is only there.
                    if cfg!(target_os = "macos") {
                        widgets::divider(ui, pal);
                        widgets::row(ui, pal, "Secure keyboard entry", Some("Other apps can't read what you type in Flint"), |ui| {
                            if widgets::toggle(ui, pal, &mut self.settings.secure_input).clicked() {
                                *changed = true;
                                crate::util::set_secure_input(self.settings.secure_input);
                            }
                        });
                    }
                    widgets::divider(ui, pal);
                    widgets::row(ui, pal, "Notify when a long command finishes", Some("After 10 seconds or more, while you are elsewhere; needs the shell snippet below"), |ui| {
                        *changed |= widgets::toggle(ui, pal, &mut self.settings.notify_done).clicked();
                    });
                    widgets::divider(ui, pal);
                    widgets::row(ui, pal, "Shell", None, |ui| {
                        *changed |= ui
                            .add(egui::TextEdit::singleline(&mut self.settings.shell).desired_width(200.0).background_color(pal.track).hint_text(RichText::new("Login shell").color(pal.muted)))
                            .changed();
                    });
                });
                section_label(ui, pal, "JUMP BETWEEN COMMANDS");
                widgets::card(ui, pal, |ui| {
                    widgets::row(ui, pal, "Shell snippet", Some(SNIPPET_INFO), |ui| {
                        if widgets::button(ui, pal, "Copy", true).clicked() {
                            ui.ctx().copy_text(PROMPT_SNIPPET.to_string());
                        }
                    });
                    widgets::divider(ui, pal);
                    egui::Frame::new().inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(PROMPT_SNIPPET).monospace()).wrap());
                    });
                });
            }
            SettingsPage::Updates => {
                section_label(ui, pal, "UPDATES");
                let update = self.update_line();
                let (mut clicked, mut auto_install_changed) = (false, false);
                widgets::card(ui, pal, |ui| {
                    widgets::row(ui, pal, "Check for updates automatically", None, |ui| {
                        *changed |= widgets::toggle(ui, pal, &mut self.settings.check_updates).clicked();
                    });
                    widgets::divider(ui, pal);
                    // Only where Flint can replace itself. It needs the checks: without them the row is greyed out.
                    if updater::CAN_INSTALL {
                        ui.add_enabled_ui(self.settings.check_updates, |ui| {
                            widgets::row(ui, pal, "Install updates automatically", None, |ui| {
                                if widgets::toggle(ui, pal, &mut self.settings.auto_install).clicked() {
                                    *changed = true;
                                    auto_install_changed = true;
                                }
                            });
                        });
                        widgets::divider(ui, pal);
                    }
                    let color = if update.failed { pal.attention } else { pal.text };
                    widgets::row_detail(ui, pal, RichText::new(&update.text).color(color), update.checked.as_deref(), |ui| {
                        clicked = about::update_button(ui, pal, &update);
                    });
                });
                if auto_install_changed && self.settings.auto_install {
                    self.feature("auto_install");
                    // Wanted now: a reminder set before does not hold it back, and a version known already goes first.
                    self.settings.snoozed_until = 0;
                    self.settings.failed_version = None;
                    self.next_auto_check = Instant::now();
                }
                if clicked {
                    self.update_clicked(check_now);
                }
            }
            SettingsPage::Privacy => {
                section_label(ui, pal, "PRIVACY");
                widgets::card(ui, pal, |ui| {
                    // What is shared is written out: the user agrees to it here.
                    widgets::row_detail(
                        ui,
                        pal,
                        RichText::new("Share anonymous usage data").color(pal.text),
                        Some("Launches, updates and the features you use. Never commands, folders or terminal output."),
                        |ui| {
                            *changed |= widgets::toggle(ui, pal, &mut self.settings.share_usage).clicked();
                        },
                    );
                });
            }
            SettingsPage::About => {
                let icon = self.app_icon.get_or_insert_with(|| load_icon(ctx)).clone();
                match about::page(ui, pal, &icon, &self.update_line()) {
                    Some(about::Action::Update) => self.update_clicked(check_now),
                    Some(about::Action::WhatsNew) => self.show_whats_new(ctx),
                    Some(about::Action::Open(url)) => crate::util::open_url(url),
                    None => {}
                }
            }
        }
    }

    /// Files dropped on the window are typed into the focused terminal as their paths.
    fn dropped_files(&mut self, ctx: &egui::Context) {
        let paths: Vec<String> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect::<Vec<PathBuf>>())
            .into_iter()
            .filter_map(|p| shell_quote(&p.to_string_lossy()))
            .collect();
        if paths.is_empty() {
            return;
        }
        let Some(tab) = self.tabs.get(self.active) else { return };
        if let Some(pane) = self.panes.get(&tab.focused) {
            let text = format!("{} ", paths.join(" "));
            // Inside a bracketed paste the shell does not run what it reads.
            if pane.term.lock().mode().contains(TermMode::BRACKETED_PASTE) {
                pane.write(format!("\x1b[200~{text}\x1b[201~").as_bytes());
            } else {
                pane.write(text.as_bytes());
            }
        }
    }

    /// The find bar (⌘F): searches the focused pane's scrollback. Enter goes forward, ⇧Enter back.
    fn find_bar_ui(&mut self, ctx: &egui::Context) {
        let Some((query, focus)) = self.find.clone() else { return };
        let pal = self.pal;
        let mut query = query;
        let mut focus = focus;
        let mut step: Option<bool> = None;
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut changed = false;
        egui::Area::new(Id::new("find-bar"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_TOP, Vec2::new(-16.0, 56.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(pal.card)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let edit = ui.add(egui::TextEdit::singleline(&mut query).desired_width(200.0).hint_text(RichText::new("Find in terminal").color(pal.muted)));
                            if focus {
                                edit.request_focus();
                                focus = false;
                            }
                            if edit.changed() {
                                changed = true;
                            }
                            if edit.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                step = Some(!ui.input(|i| i.modifiers.shift));
                            }
                            if widgets::button(ui, &pal, "↓", true).clicked() {
                                step = Some(true);
                            }
                            if widgets::button(ui, &pal, "↑", true).clicked() {
                                step = Some(false);
                            }
                            if widgets::button(ui, &pal, "×", true).clicked() {
                                close = true;
                            }
                        });
                    });
            });
        if close {
            self.find = None;
            return;
        }
        if changed {
            self.find_step(&query, None);
        } else if let Some(forward) = step {
            self.find_step(&query, Some(forward));
        }
        self.find = Some((query, focus));
    }

    /// Select the next (or previous) match of `query` in the focused pane. `None` searches from the
    /// top when the query changed.
    fn find_step(&mut self, query: &str, forward: Option<bool>) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let Some(pane) = self.panes.get(&tab.focused) else { return };
        if query.is_empty() {
            pane.term.lock().selection = None;
            return;
        }
        let Ok(mut regex) = RegexSearch::new(query) else { return };
        let mut term = pane.term.lock();
        let forward = forward.unwrap_or(true);
        let top = term.grid().topmost_line();
        let bottom = term.grid().bottommost_line();
        let current = term.selection.as_ref().and_then(|s| s.to_range(&term));
        let found = if forward {
            let origin = current.as_ref().map(|r| r.end).unwrap_or(Point::new(top, Column(0)));
            term.search_next(&mut regex, origin, Direction::Right, Side::Left, None)
                .or_else(|| term.search_next(&mut regex, Point::new(top, Column(0)), Direction::Right, Side::Left, None))
        } else {
            let origin = current.as_ref().map(|r| r.start).unwrap_or(Point::new(bottom, Column(pane.cols.saturating_sub(1))));
            term.search_next(&mut regex, origin, Direction::Left, Side::Right, None).or_else(|| {
                term.search_next(&mut regex, Point::new(bottom, Column(pane.cols.saturating_sub(1))), Direction::Left, Side::Right, None)
            })
        };
        if let Some(m) = found {
            let mut sel = Selection::new(SelectionType::Simple, *m.start(), Side::Left);
            sel.update(*m.end(), Side::Right);
            term.selection = Some(sel);
            term.scroll_to_point(*m.start());
        }
        drop(term);
        if let Some(p) = self.panes.get_mut(&tab.focused) {
            p.paint.invalidate = true;
        }
    }

    /// A popup is on screen (a confirmation, the update offer, a menu, Settings): keys belong to it,
    /// not to the shell behind it.
    fn confirm_open(&self) -> bool {
        self.quit_prompt
            || self.close_confirm.is_some()
            || self.offer.is_some()
            || self.whats_new.is_some()
            || self.pane_menu.is_some()
            || self.tab_menu.is_some()
            || self.settings_open
    }

    /// The confirmation before Flint quits: ⌘Q, the window's close button, or closing the last tab.
    fn quit_dialog_ui(&mut self, ctx: &egui::Context) {
        if !self.quit_prompt {
            return;
        }
        let pal = self.pal;
        // Enter is the primary button (Quit), Esc and a click outside cancel. Settings behind it stays open.
        let (mut confirm, esc) = dialog_keys(ctx);
        let mut cancel = esc || widgets::dialog_backdrop(ctx, "quit-backdrop");
        widgets::dialog(ctx, &pal, "quit-dialog", 340.0, "Quit Flint?", |ui| {
            // A ⌘N window does not save its tabs, so it does not promise them.
            let text = if self.ephemeral {
                "Programs still running in this window will stop."
            } else {
                "Programs still running will stop. Your tabs come back the next time you open Flint."
            };
            widgets::dialog_text(ui, &pal, text);
            ui.add_space(16.0);
            let (secondary, primary) = widgets::dialog_actions(ui, &pal, "Cancel", "Quit", true);
            cancel |= secondary;
            confirm |= primary;
        });
        if confirm {
            self.quit_prompt = false;
            self.quit_confirmed = true;
            self.save_session();
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if cancel {
            self.quit_prompt = false;
            // An update that waits is used at the next start, but quitting later does not open Flint again.
            self.reopen = false;
        }
    }

    /// The terminal's right-click menu: copy, paste, split, close, rename, clear.
    fn pane_menu_ui(&mut self, ctx: &egui::Context) {
        let Some((id, pos)) = self.pane_menu else { return };
        if !self.panes.contains_key(&id) {
            self.pane_menu = None;
            return;
        }
        let pal = self.pal;
        let mut action = None;
        let area = egui::Area::new(Id::new("pane-menu"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(pal.card)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::symmetric(4, 6))
                    .show(ui, |ui| {
                        ui.set_width(230.0);
                        for (label, key, act) in [
                            ("Copy", "⌘C", PaneAction::Copy),
                            ("Paste", "⌘V", PaneAction::Paste),
                        ] {
                            if widgets::menu_item_key(ui, &pal, label, key).clicked() {
                                action = Some(act);
                            }
                        }
                        widgets::divider(ui, &pal);
                        for (label, key, act) in [
                            ("Split Right", "⌘D", PaneAction::SplitRight),
                            ("Split Down", "⌘⇧D", PaneAction::SplitDown),
                            ("Close Pane", "⌘W", PaneAction::Close),
                        ] {
                            if widgets::menu_item_key(ui, &pal, label, key).clicked() {
                                action = Some(act);
                            }
                        }
                        widgets::divider(ui, &pal);
                        for (label, key, act) in [
                            ("Rename Tab", "", PaneAction::RenameTab),
                            ("Clear", "⌘K", PaneAction::Clear),
                            ("Save Scrollback…", "⌘⇧S", PaneAction::Export),
                            ("Zoom Pane", "⌘⇧↵", PaneAction::Zoom),
                        ] {
                            if widgets::menu_item_key(ui, &pal, label, key).clicked() {
                                action = Some(act);
                            }
                        }
                    });
            });
        let outside = ctx.input(|i| i.pointer.any_pressed())
            && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| !area.response.rect.contains(p));
        if action.is_some() || outside || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.pane_menu = None;
        }
        let Some(action) = action else { return };
        let Some(index) = self.tabs.iter().position(|t| {
            let mut ids = Vec::new();
            t.layout.panes(&mut ids);
            ids.contains(&id)
        }) else {
            return;
        };
        self.select_tab(index);
        self.tabs[index].focused = id;
        match action {
            PaneAction::Copy => {
                let text = self.panes.get(&id).and_then(|p| p.term.lock().selection_to_string());
                if let Some(text) = text {
                    ctx.copy_text(text);
                }
            }
            PaneAction::Paste => {
                let text = arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok();
                if let (Some(text), Some(pane)) = (text, self.panes.get(&id)) {
                    let bracketed = pane.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
                    if bracketed {
                        pane.write(format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "")).as_bytes());
                    } else {
                        pane.write(text.as_bytes());
                    }
                }
            }
            PaneAction::SplitRight => self.split(ctx, true),
            PaneAction::SplitDown => self.split(ctx, false),
            PaneAction::Close => self.ask_close_pane(ctx),
            PaneAction::Zoom => self.toggle_zoom(),
            PaneAction::RenameTab => self.start_rename(index),
            PaneAction::Clear => self.clear_focused(),
            PaneAction::Export => self.export_scrollback(),
        }
    }

    /// The tab's right-click menu: our own popup, closed by a click outside or Esc.
    fn tab_menu_ui(&mut self, ctx: &egui::Context) {
        let Some((index, pos)) = self.tab_menu else { return };
        if index >= self.tabs.len() {
            self.tab_menu = None;
            return;
        }
        let pal = self.pal;
        let mut action = None;
        let area = egui::Area::new(Id::new("tab-menu"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(pal.card)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::symmetric(4, 6))
                    .show(ui, |ui| {
                        ui.set_width(180.0);
                        if widgets::menu_item(ui, &pal, "Rename Tab", false).clicked() {
                            action = Some(MenuAction::Rename);
                        }
                        if widgets::menu_item(ui, &pal, "Split Right", false).clicked() {
                            action = Some(MenuAction::Split(true));
                        }
                        if widgets::menu_item(ui, &pal, "Split Down", false).clicked() {
                            action = Some(MenuAction::Split(false));
                        }
                        let broadcasting = self.tabs[index].broadcast;
                        let broadcast_label = if broadcasting { "Stop Typing in All Panes" } else { "Type in All Panes" };
                        if widgets::menu_item(ui, &pal, broadcast_label, false).clicked() {
                            action = Some(MenuAction::Broadcast);
                        }
                        ui.add_space(4.0);
                        if widgets::menu_item(ui, &pal, "Close Tab", true).clicked() {
                            action = Some(MenuAction::Close);
                        }
                    });
            });
        let outside = ctx.input(|i| i.pointer.any_pressed())
            && ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| !area.response.rect.contains(p));
        if action.is_some() || outside || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.tab_menu = None;
        }
        match action {
            Some(MenuAction::Rename) => self.start_rename(index),
            Some(MenuAction::Split(vertical)) => {
                self.select_tab(index);
                self.split(ctx, vertical);
            }
            Some(MenuAction::Broadcast) => {
                self.tabs[index].broadcast = !self.tabs[index].broadcast;
                self.feature("broadcast");
            }
            Some(MenuAction::Close) => self.ask_close_tab(index, ctx),
            None => {}
        }
    }

    fn update_offer_ui(&mut self, ctx: &egui::Context) {
        let Some(rel) = self.offer.clone() else { return };
        let pal = self.pal;
        let installing = self.downloading.is_some();
        let error = self.update_error.clone();
        // Enter is the button: it installs (or opens the release page). Esc and a click outside remind tomorrow.
        // The keys are used up here, so Settings behind the dialog does not act on them too.
        let (enter, esc) = dialog_keys(ctx);
        let mut accepted = enter;
        let mut remind = esc || widgets::dialog_backdrop(ctx, "update-backdrop");
        let mut skip_version = false;
        let mut skip_all = false;
        let title = format!("Flint {} is available", rel.version);
        widgets::dialog(ctx, &pal, "update-dialog", 380.0, &title, |ui| {
            widgets::dialog_text(ui, &pal, &format!("You have {}.", env!("CARGO_PKG_VERSION")));
            if !rel.notes.trim().is_empty() {
                ui.add_space(8.0);
                widgets::notes(ui, &pal, &rel.notes, 160.0);
            }
            if let Some(err) = &error {
                ui.add_space(6.0);
                ui.label(RichText::new(err).color(pal.attention).size(12.0));
            }
            ui.add_space(16.0);
            let primary = if !updater::CAN_INSTALL {
                "Open Release Page"
            } else if installing {
                "Installing…"
            } else {
                "Install Update"
            };
            let (secondary, clicked) = widgets::dialog_actions(ui, &pal, "Remind Me Tomorrow", primary, !installing);
            remind |= secondary;
            accepted |= clicked;
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let link = |text: &str| egui::Button::new(RichText::new(text).size(12.0).color(pal.muted)).frame(false);
                skip_version = ui.add(link("Skip This Version")).clicked();
                ui.add_space(12.0);
                skip_all = ui.add(link("Turn Off Automatic Checks")).clicked();
            });
        });
        let accept = accepted.then(|| accept_update(installing, updater::CAN_INSTALL)).flatten();
        if let Some(accept) = accept {
            match accept {
                Accept::Install => self.download(ctx, rel, Download::Asked),
                Accept::OpenPage => crate::util::open_url(&updater::release_page(&rel.version)),
            }
        } else if remind {
            self.settings.snoozed_until = now_secs() + 86_400;
            self.offer = None;
            self.settings.save();
        } else if skip_version {
            self.settings.skipped_version = Some(rel.version.clone());
            self.asked_install = false;
            self.offer = None;
            self.settings.save();
        } else if skip_all {
            self.settings.check_updates = false;
            self.offer = None;
            self.settings.save();
        }
    }

    /// What's New: the release notes of the running version. Enter, Esc and a click outside close it.
    fn whats_new_ui(&mut self, ctx: &egui::Context) {
        let Some(state) = &self.whats_new else { return };
        let pal = self.pal;
        let (enter, esc) = dialog_keys(ctx);
        let mut close = enter || esc || widgets::dialog_backdrop(ctx, "whats-new-backdrop");
        let title = format!("What's New in Flint {}", env!("CARGO_PKG_VERSION"));
        widgets::dialog(ctx, &pal, "whats-new-dialog", 420.0, &title, |ui| {
            match state {
                WhatsNew::Loading => widgets::dialog_text(ui, &pal, "Loading…"),
                WhatsNew::Failed(text) => widgets::dialog_text(ui, &pal, text),
                WhatsNew::Notes(notes) => widgets::notes(ui, &pal, notes, 300.0),
            }
            ui.add_space(16.0);
            widgets::button_row(ui, |ui| {
                close |= widgets::primary_button(ui, &pal, "Close", true).clicked();
            });
        });
        if close {
            self.whats_new = None;
        }
    }

    /// What's New after an update, once per version. Flint may be restoring a session and someone may be typing, so this
    /// is a card in the corner and not a dialog: it takes no key, dims nothing, and waits while a dialog is open.
    fn news_ui(&mut self, ctx: &egui::Context) {
        if self.confirm_open() || self.font_picker {
            return;
        }
        if let News::Ready(notes) = &self.news {
            self.news = News::Open(notes.clone());
            // Shown once is enough: a restart does not bring it back, closed or not.
            self.seen.record(env!("CARGO_PKG_VERSION"));
        }
        let News::Open(notes) = &self.news else { return };
        let pal = self.pal;
        let mut close = false;
        let title = format!("What's New in Flint {}", env!("CARGO_PKG_VERSION"));
        widgets::corner_card(ctx, &pal, "news-card", &title, |ui, height| {
            widgets::notes(ui, &pal, notes, height);
            ui.add_space(12.0);
            widgets::button_row(ui, |ui| close = widgets::button(ui, &pal, "Close", true).clicked());
        });
        if close {
            self.news = News::Done;
        }
    }

    /// Testing aid: FLINT_SHOW_WHATS_NEW and FLINT_SHOW_UPDATE open their dialog after a second, over what is there.
    fn test_dialogs(&mut self, ctx: &egui::Context) {
        if self.test_dialogs || self.started_at.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.test_dialogs = true;
        if std::env::var_os("FLINT_SHOW_WHATS_NEW").is_some() {
            self.show_whats_new(ctx);
        }
        // An offer with made-up notes; its file does not exist, so nothing can be installed from it.
        if std::env::var_os("FLINT_SHOW_UPDATE").is_some() {
            let rel = Release {
                version: "9.9.9".into(),
                notes: "## What's new\n- A longer note, to see how a bullet wraps when it does not fit on one line of the dialog.\n- A short one.\n\n## Fixes\n- Another short one.".into(),
                asset_url: String::new(),
            };
            self.offer = Some(rel.clone());
            self.latest = Latest::Newer(rel);
        }
    }

    /// Testing aid: FLINT_TEST_TYPE="3:ls\r" types that after 3 s, as if on the keyboard; FLINT_TEST_CLICK="3:100,200"
    /// clicks there and FLINT_TEST_MOVE="3:100,200" only moves the mouse there. Several go one after the other, separated
    /// by "|". Debug builds only.
    fn test_input(&mut self, raw: &mut egui::RawInput) {
        let at = self.started_at.elapsed().as_secs_f64();
        let due = |name: &str, done: usize| {
            let all = std::env::var(name).ok()?;
            let (secs, what) = all.split('|').nth(done)?.split_once(':')?;
            (at > secs.parse().ok()?).then(|| what.to_string())
        };
        if let Some(text) = due("FLINT_TEST_TYPE", self.test_typed) {
            self.test_typed += 1;
            for c in text.replace("\\r", "\r").replace("\\t", "\t").replace("\\e", "\x1b").chars() {
                let key = match c {
                    '\r' => Key::Enter,
                    '\t' => Key::Tab,
                    '\x1b' => Key::Escape,
                    _ => {
                        raw.events.push(Event::Text(c.to_string()));
                        continue;
                    }
                };
                for pressed in [true, false] {
                    raw.events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
                }
            }
        }
        let place = |p: String| p.split_once(',').and_then(|(x, y)| Some(Pos2::new(x.parse().ok()?, y.parse().ok()?)));
        if let Some(pos) = due("FLINT_TEST_MOVE", self.test_moved).and_then(place) {
            self.test_moved += 1;
            raw.events.push(Event::PointerMoved(pos));
        }
        if let Some(pos) = due("FLINT_TEST_CLICK", self.test_clicked).and_then(place) {
            self.test_clicked += 1;
            raw.events.push(Event::PointerMoved(pos));
            for pressed in [true, false] {
                raw.events.push(Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            }
        }
    }

    /// Testing aid: FLINT_SNAPSHOT=file.png saves what the window shows after 4 s (FLINT_SNAPSHOT_AFTER=secs) and quits
    /// (`main.rs` keeps that window off screen and Flint in the background). The mouse pointer isn't in the picture:
    /// its name goes to stderr.
    fn take_picture(&mut self, ctx: &egui::Context) {
        let Some(path) = std::env::var_os("FLINT_SNAPSHOT") else { return };
        let after = std::env::var("FLINT_SNAPSHOT_AFTER").ok().and_then(|v| v.parse().ok()).unwrap_or(4.0);
        let shot = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(shot) = shot {
            let rgba: Vec<u8> = shot.pixels.iter().flat_map(|c| c.to_array()).collect();
            let (w, h) = (shot.size[0] as u32, shot.size[1] as u32);
            if let Err(e) = image::save_buffer(&path, &rgba, w, h, image::ExtendedColorType::Rgba8) {
                eprintln!("flint: could not save the picture: {e}");
            }
            self.quit_confirmed = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if !self.test_picture && self.started_at.elapsed().as_secs_f64() > after {
            self.test_picture = true;
            eprintln!("flint: the pointer is {:?}", ctx.output(|o| o.cursor_icon));
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));
        }
    }
}

/// What a check that found a newer version leads to. A check the user asked for always offers it. A background check
/// respects "Remind Me Tomorrow", "Skip This Version" and the two switches of Settings → Updates.
fn on_newer(settings: &Settings, manual: bool, version: &str, now: i64) -> Found {
    if manual {
        Found::Offer
    } else if !settings.check_updates || now < settings.snoozed_until || settings.skipped_version.as_deref() == Some(version) {
        Found::Nothing
    } else if settings.installs_by_itself(version) {
        Found::Install
    } else {
        Found::Offer
    }
}

/// What the update window's main button does, by mouse or by Enter.
#[derive(Debug, PartialEq)]
enum Accept {
    Install,
    OpenPage,
}

/// Nothing while an update is being installed. Only the Mac app can install one; elsewhere the release page opens.
fn accept_update(installing: bool, can_install: bool) -> Option<Accept> {
    match (installing, can_install) {
        (true, _) => None,
        (false, true) => Some(Accept::Install),
        (false, false) => Some(Accept::OpenPage),
    }
}

/// Whether Enter and Esc were pressed, for a dialog over Settings. Takes both keys out of this frame.
/// A held Enter counts once: the update window stays open, and would open the release page with every repeat.
fn dialog_keys(ctx: &egui::Context) -> (bool, bool) {
    ctx.input_mut(|i| {
        let held = i.events.iter().any(|e| matches!(e, egui::Event::Key { key: Key::Enter, repeat: true, .. }));
        (i.consume_key(Modifiers::NONE, Key::Enter) && !held, i.consume_key(Modifiers::NONE, Key::Escape))
    })
}

/// Take the keyboard back from a button or a row that still has it, from a dialog that is closed now.
fn release_focus(ctx: &egui::Context) {
    if let Some(id) = ctx.memory(|m| m.focused()) {
        ctx.memory_mut(|m| m.surrender_focus(id));
    }
}

/// The keys of this frame are the terminal's. egui would also take Tab to focus the next button, a tab row say, and
/// from then on the keyboard would belong to that.
fn keep_focus_off_widgets(ctx: &egui::Context) {
    ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
}

/// The app icon as a texture. Mipmaps keep it smooth at About's size, well under its 256 pixels.
fn load_icon(ctx: &egui::Context) -> egui::TextureHandle {
    let options = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
    ctx.load_texture("app-icon", egui::ColorImage::from_rgba_unmultiplied([256, 256], crate::ICON_RGBA), options)
}

/// Names in a sentence: "vim", "vim and node", "vim, node and make". A name that repeats counts once.
fn name_list(names: &[String]) -> String {
    let mut unique: Vec<&str> = Vec::new();
    for name in names {
        if !unique.contains(&name.as_str()) {
            unique.push(name);
        }
    }
    match unique.split_last() {
        Some((last, [])) => last.to_string(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

fn ago(ts: i64) -> String {
    let d = (now_secs() - ts).max(0);
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86_399 => format!("{} h ago", d / 3600),
        86_400..=172_799 => "yesterday".into(),
        _ => format!("{} days ago", d / 86_400),
    }
}

impl eframe::App for FlintApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let frame_start = Instant::now();
        self.place_window(ctx);
        let system_dark = ctx.system_theme() != Some(egui::Theme::Light);
        let dark = self.settings.theme.is_dark(system_dark);
        self.pal = Palette::new(dark).with_custom(self.settings.term_colors.as_ref());
        let pal = self.pal;
        if self.applied_dark != Some(dark) {
            self.applied_dark = Some(dark);
            ctx.set_visuals(themed_visuals(dark, &pal));
        }

        let font = FontId::monospace(self.settings.font_size);
        let cell = render::cell_size(ctx, &font);

        self.sync_visibility();
        self.start_pending(ctx);
        self.refill_warm(ctx);
        self.drain_terminal_events(ctx);
        self.poll_probes(ctx);
        self.poll_updates(ctx);
        self.handle_shortcuts(ctx);
        // Testing aid: FLINT_TEST_NEWTAB=secs opens one tab after that many seconds.
        if let Some(secs) = std::env::var("FLINT_TEST_NEWTAB").ok().and_then(|v| v.parse::<f64>().ok()) {
            if self.started_at.elapsed().as_secs_f64() > secs && !self.test_newtab {
                self.test_newtab = true;
                self.new_tab(ctx);
            }
        }
        // Testing aid: FLINT_TEST_CLEAR=secs presses Cmd+K once after that many seconds.
        if let Some(secs) = std::env::var("FLINT_TEST_CLEAR").ok().and_then(|v| v.parse::<f64>().ok()) {
            if self.started_at.elapsed().as_secs_f64() > secs && !self.test_cleared {
                self.test_cleared = true;
                self.clear_focused();
            }
        }
        self.handle_text_input(ctx);

        if self.sidebar && !self.tabs.is_empty() {
            let panel = egui::SidePanel::left("tabs")
                .default_width(self.settings.sidebar_width)
                .width_range(160.0..=360.0)
                .resizable(true)
                .frame(Frame::NONE.fill(pal.sidebar).inner_margin(egui::Margin::symmetric(4, 8)))
                .show(ctx, |ui| {
                    self.sidebar_ui(ui, ctx);
                });
            // Remember the width once the drag ends.
            let width = panel.response.rect.width();
            if (width - self.settings.sidebar_width).abs() > 0.5 && !ctx.input(|i| i.pointer.primary_down()) {
                self.settings.sidebar_width = width;
                self.settings.save();
            }
            // A hairline between the sidebar and the terminal.
            let r = ctx.available_rect();
            let x = panel.response.rect.right();
            ctx.layer_painter(egui::LayerId::background())
                .rect_filled(Rect::from_min_max(Pos2::new(x, r.top()), Pos2::new(x + 1.0, r.bottom())), 0.0, pal.border);
        }

        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(pal.bg))
            .show(ctx, |ui| {
                if self.tabs.is_empty() {
                    return;
                }
                self.central_ui(ui, ctx, cell, &font);
            });

        // Closing the window (red button, or Quit with ⌘Q) asks first.
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit_confirmed {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.quit_prompt = true;
        }
        #[cfg(target_os = "macos")]
        {
            if !self.menu_ready {
                self.menu_ready = crate::menu::install(ctx);
            }
            if let Some(command) = crate::menu::take() {
                self.menu_command(command, ctx);
            }
        }
        self.dropped_files(ctx);
        // The cursor blinks; wake up for the next phase.
        ctx.request_repaint_after(Duration::from_millis(530));
        self.find_bar_ui(ctx);
        self.tab_menu_ui(ctx);
        self.quit_dialog_ui(ctx);
        self.close_confirm_ui(ctx);
        self.pane_menu_ui(ctx);
        // Before Settings: a key for these dialogs must not reach it, and the press that opens one from
        // Settings must not answer it in the same frame.
        self.update_offer_ui(ctx);
        self.whats_new_ui(ctx);
        self.settings_ui(ctx);
        self.news_ui(ctx);
        self.test_dialogs(ctx);
        self.take_picture(ctx);

        // The window title only changes when the tab does, not every frame.
        if !self.tabs.is_empty() {
            let (title, _) = self.tab_label(self.active);
            let full = format!("{title} — Flint");
            if full != self.last_title {
                ctx.send_viewport_cmd(ViewportCommand::Title(full.clone()));
                self.last_title = full;
            }
        }

        if self.last_session_check.elapsed() >= Duration::from_secs(2) {
            self.last_session_check = Instant::now();
            self.save_session();
            self.remember_window(ctx);
        }
        self.telemetry.maybe_flush(false);
        if self.profile.enabled() {
            let (tabs, panes) = (self.tabs.len(), self.panes.len());
            self.profile.frame(frame_start.elapsed(), tabs, panes);
        }
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if cfg!(debug_assertions) {
            self.test_input(raw);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crate::util::set_secure_input(false);
        self.save_session();
        self.finish_update();
        self.telemetry.maybe_flush(true);
    }
}

/// egui's own widgets follow the palette, so menus and dialogs match the window.
fn themed_visuals(dark: bool, pal: &Palette) -> egui::Visuals {
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = pal.bg;
    v.window_fill = pal.bg;
    v.override_text_color = Some(pal.text);
    v.selection.bg_fill = pal.selection;
    v.widgets.hovered.bg_fill = pal.hover;
    v.widgets.active.bg_fill = pal.selected;
    v
}

/// The terminal font: the chosen family first (if one is picked and installed), then the bundled
/// JetBrains Mono Nerd Font Mono, so every Nerd icon still renders one cell wide. The bundled font
/// is also the interface's fallback.
fn install_fonts(ctx: &egui::Context, family: &str, db: Option<&fontdb::Database>) {
    let mut fonts_def = egui::FontDefinitions::default();
    let bundled = "jetbrains-nerd-mono";
    fonts_def.font_data.insert(
        bundled.into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/JetBrainsMonoNerdFontMono-Regular.ttf"))),
    );
    let mut mono: Vec<String> = Vec::new();
    let chosen = (!family.is_empty() && family != fonts::BUNDLED)
        .then(|| db.and_then(|db| fonts::family_bytes(db, family)))
        .flatten();
    if let Some(bytes) = chosen {
        fonts_def.font_data.insert("user-font".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
        mono.push("user-font".into());
    }
    mono.push(bundled.into());
    // Glyphs the bundled font lacks (U+2387 ⎇, the branch sign Claude Code prints) come from a system
    // font when it is there; without one they show as boxes. The file is Apple's, read, not shipped.
    let symbols = "symbols-fallback";
    if let Ok(bytes) = std::fs::read("/System/Library/Fonts/Apple Symbols.ttf") {
        fonts_def.font_data.insert(symbols.into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
        mono.push(symbols.into());
        fonts_def.families.entry(egui::FontFamily::Proportional).or_default().push(symbols.into());
    }
    fonts_def.families.entry(egui::FontFamily::Monospace).or_default().splice(0..0, mono);
    fonts_def.families.entry(egui::FontFamily::Proportional).or_default().push(bundled.into());
    ctx.set_fonts(fonts_def);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsPage {
    General,
    Appearance,
    Terminal,
    Updates,
    Privacy,
    About,
}

impl SettingsPage {
    const ALL: [SettingsPage; 6] = [
        SettingsPage::General,
        SettingsPage::Appearance,
        SettingsPage::Terminal,
        SettingsPage::Updates,
        SettingsPage::Privacy,
        SettingsPage::About,
    ];

    fn title(self) -> &'static str {
        match self {
            SettingsPage::General => "General",
            SettingsPage::Appearance => "Appearance",
            SettingsPage::Terminal => "Terminal",
            SettingsPage::Updates => "Updates",
            SettingsPage::Privacy => "Privacy",
            SettingsPage::About => "About",
        }
    }
}

/// Small caps label above a card.
fn section_label(ui: &mut egui::Ui, pal: &Palette, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).size(11.0).color(pal.muted));
    ui.add_space(6.0);
}

/// The code of a mouse move, when the program asked for it: with a button held (modes 1002 and 1003) it is a drag,
/// without one (only 1003) a hover. Claude Code lights up what is under the pointer from hovers, and answers them
/// with the pointer it wants (`pointer`). Over something of Flint's (`covered`) there is no hover.
fn move_code(held: Option<u8>, drag: bool, motion: bool, covered: bool) -> Option<u8> {
    match held {
        Some(button) => (drag || motion).then_some(32 + button),
        None => (motion && !covered).then_some(35),
    }
}

/// One mouse report. SGR: `CSI < code ; col ; row M|m`. X10: `CSI M` with bytes offset by 32
/// (release is code 3). Coordinates are 0-based here and 1-based on the wire.
fn push_mouse(out: &mut Vec<u8>, sgr: bool, code: u8, col: usize, row: usize, pressed: bool) {
    if sgr {
        let end = if pressed { 'M' } else { 'm' };
        out.extend_from_slice(format!("\x1b[<{code};{};{}{end}", col + 1, row + 1).as_bytes());
    } else {
        let code = if pressed { code } else { 3 };
        // X10 can only address 223 columns and rows; beyond that, the report is dropped.
        if col < 222 && row < 222 {
            out.extend_from_slice(&[0x1b, b'[', b'M', 32 + code, 32 + col as u8 + 1, 32 + row as u8 + 1]);
        }
    }
}

/// A word of a terminal row that is a web link, when the cell at `point` lies inside one.
/// Arrow keys for a wheel turn in a full-screen program: `lines` > 0 is up. Application cursor mode
/// uses the SS3 form the program asked for.
fn wheel_arrows(lines: i32, app_cursor: bool) -> Vec<u8> {
    let key: &[u8] = match (lines > 0, app_cursor) {
        (true, true) => b"\x1bOA",
        (true, false) => b"\x1b[A",
        (false, true) => b"\x1bOB",
        (false, false) => b"\x1b[B",
    };
    key.repeat(lines.unsigned_abs() as usize)
}

/// A colour button for a `#rrggbb` setting. True when the colour changed.
fn hex_button(ui: &mut egui::Ui, hex: &mut String) -> bool {
    let c = theme::parse_hex(hex).unwrap_or(Color32::BLACK);
    let mut rgb = [c.r(), c.g(), c.b()];
    let changed = ui.color_edit_button_srgb(&mut rgb).changed();
    if changed {
        *hex = theme::hex_of(Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
    }
    changed
}

/// Bytes to every pane in `sinks` (one pane, or all of a broadcasting tab).
fn write_all(sinks: &[&Pane], bytes: &[u8]) {
    for p in sinks {
        p.write(bytes);
    }
}

/// Send pasted text to the shell. With bracketed paste on, the shell gets it between the markers.
fn write_paste(pane: &Pane, text: &str) {
    let bracketed = pane.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
    if bracketed {
        // An ESC in the pasted text could end the paste early; drop them.
        let clean = text.replace('\x1b', "");
        pane.write(format!("\x1b[200~{clean}\x1b[201~").as_bytes());
    } else {
        pane.write(text.as_bytes());
    }
}

/// The display offset that puts the previous (`up`) or next prompt at the top of the view. `marks`
/// are absolute lines (see `PROMPT_MARK`), `history` the scrollback length, `offset` the current
/// display offset. Going down past the last prompt gives the bottom; going up past the first gives `None`.
fn prompt_offset(up: bool, marks: &[usize], history: i64, offset: i64) -> Option<i64> {
    let top = history - offset; // absolute line at the top of the view
    let clamp = |m: usize| (history - m as i64).clamp(0, history);
    if up {
        marks.iter().rev().find(|&&m| (m as i64) < top).map(|&m| clamp(m))
    } else {
        Some(marks.iter().find(|&&m| (m as i64) > top).map_or(0, |&m| clamp(m)))
    }
}

/// What a link does when clicked.
enum LinkAction {
    Url(String),
    /// An existing file, with the line after `:` when there is one.
    File { path: PathBuf, line: Option<u32> },
}

/// A link under a grid point: its line and the columns `start..end` it covers.
struct Link {
    line: Line,
    start: usize,
    end: usize,
    action: LinkAction,
}

/// The link at `point`: an OSC 8 link the program declared, else a web address or `path:line`
/// typed in the text. Paths are resolved against `cwd` and must be existing files.
fn link_at(term: &alacritty_terminal::Term<crate::pane::Listener>, point: Point, cwd: Option<&Path>) -> Option<Link> {
    let grid = term.grid();
    let cols = grid.columns();
    let at = point.column.0.min(cols.saturating_sub(1));
    if let Some(declared) = grid[Point::new(point.line, Column(at))].hyperlink() {
        let uri = declared.uri().to_string();
        let same = |c: usize| grid[Point::new(point.line, Column(c))].hyperlink().is_some_and(|h| h.uri() == uri);
        let start = (0..at).rev().take_while(|&c| same(c)).last().unwrap_or(at);
        let end = (at + 1..cols).take_while(|&c| same(c)).last().map_or(at + 1, |c| c + 1);
        return Some(Link { line: point.line, start, end, action: LinkAction::Url(uri) });
    }
    let (start, end, word) = word_span(term, point)?;
    if word.starts_with("https://") || word.starts_with("http://") {
        return Some(Link { line: point.line, start, end, action: LinkAction::Url(word) });
    }
    let (path, line) = file_link(&word, cwd)?;
    Some(Link { line: point.line, start, end, action: LinkAction::File { path, line } })
}

/// The word under `point` (no spaces), its columns `start..end`, and the word without the
/// punctuation that goes around links.
fn word_span(term: &alacritty_terminal::Term<crate::pane::Listener>, point: Point) -> Option<(usize, usize, String)> {
    let grid = term.grid();
    let cols = grid.columns();
    let row: Vec<char> = (0..cols).map(|c| grid[Point::new(point.line, Column(c))].c).collect();
    let at = point.column.0.min(cols.saturating_sub(1));
    if row.get(at).is_none_or(|c| c.is_whitespace()) {
        return None;
    }
    let start = (0..at).rev().find(|&c| row[c].is_whitespace()).map_or(0, |c| c + 1);
    let end = (at..cols).find(|&c| row[c].is_whitespace()).unwrap_or(cols);
    let word: String = row[start..end].iter().collect();
    let trimmed = word.trim_start_matches(|c: char| "\"'`([{<".contains(c));
    let lead = word.chars().count() - trimmed.chars().count();
    let trimmed = trimmed.trim_end_matches(|c: char| "\"'`)]}>,;:.".contains(c));
    let len = trimmed.chars().count();
    (len > 0).then(|| (start + lead, start + lead + len, trimmed.to_string()))
}

/// `path` or `path:line[:col]` as an existing file. Only words that look like a path count.
fn file_link(word: &str, cwd: Option<&Path>) -> Option<(PathBuf, Option<u32>)> {
    let mut parts = word.splitn(2, ':');
    let path_part = parts.next()?;
    let line = parts.next().and_then(|rest| rest.split(':').next()).and_then(|n| n.parse::<u32>().ok());
    if path_part.starts_with('-') || !(path_part.contains('.') || path_part.contains('/')) {
        return None;
    }
    let path = Path::new(path_part);
    let full = if path.is_absolute() { path.to_path_buf() } else { cwd?.join(path) };
    let full = full.canonicalize().ok()?;
    full.is_file().then_some((full, line))
}

/// A path as one shell word: plain, or in single quotes. `None` when the path cannot be quoted safely.
#[cfg(unix)]
fn shell_quote(path: &str) -> Option<String> {
    // A newline or other control character would run or split the command: such a path is not typed.
    if path.chars().any(char::is_control) {
        return None;
    }
    if path.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+:@%".contains(c)) {
        Some(path.to_string())
    } else {
        Some(format!("'{}'", path.replace('\'', "'\\''")))
    }
}

/// On Windows the shell is PowerShell by default. It reads several Unicode quote marks as single
/// quotes and expands `$` and backticks in double quotes, so a path with any of those is not typed
/// at all rather than escaped.
#[cfg(windows)]
fn shell_quote(path: &str) -> Option<String> {
    // cmd.exe metacharacters too, in case the shell is cmd: such a path is not typed either.
    if path.chars().any(|c| char::is_control(c) || "'\"`$&|<>^%!()\u{2018}\u{2019}\u{201a}\u{201b}".contains(c)) {
        return None;
    }
    if path.chars().all(|c| c.is_ascii_alphanumeric() || "\\/._-+:@%".contains(c)) {
        Some(path.to_string())
    } else {
        Some(format!("'{path}'"))
    }
}

/// The home folder, the default folder of a new tab.
fn home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

#[cfg(test)]
mod prompt_tests {
    use super::prompt_offset;

    #[test]
    fn prompts_are_reached_from_the_view() {
        let marks = [10, 50, 90];
        // At the bottom (view top = 100): up goes to the prompt at 90, which sits at the top.
        assert_eq!(prompt_offset(true, &marks, 100, 0), Some(10));
        // Scrolled up to the prompt at 10 (view top = 10): nothing above it.
        assert_eq!(prompt_offset(true, &marks, 100, 90), None);
        // From the view top 40, up lands on the prompt at 10; down lands on the prompt at 50.
        assert_eq!(prompt_offset(true, &marks, 100, 60), Some(90));
        assert_eq!(prompt_offset(false, &marks, 100, 60), Some(50));
        // Down past the last prompt goes to the bottom; no prompts at all: down is the bottom too.
        assert_eq!(prompt_offset(false, &marks, 100, 10), Some(0));
        assert_eq!(prompt_offset(false, &[], 100, 40), Some(0));
        assert_eq!(prompt_offset(true, &[], 100, 0), None);
    }
}

#[cfg(test)]
mod mouse_tests {
    use super::{move_code, push_mouse};

    #[test]
    fn moves_are_reported_as_the_program_asked() {
        // Mode 1003: every move, also with no button held; not what happens over a dialog of Flint's.
        assert_eq!(move_code(None, false, true, false), Some(35));
        assert_eq!(move_code(None, false, true, true), None);
        // Mode 1002: only with a button held, and until it is let go. Mode 1000: clicks only.
        assert_eq!(move_code(None, true, false, false), None);
        assert_eq!(move_code(Some(0), true, false, false), Some(32));
        assert_eq!(move_code(Some(2), false, true, true), Some(34));
        assert_eq!(move_code(Some(0), false, false, false), None);
    }

    #[test]
    fn a_hover_on_the_wire() {
        let mut out = Vec::new();
        push_mouse(&mut out, true, 35, 9, 4, true);
        assert_eq!(out, b"\x1b[<35;10;5M");
        out.clear();
        push_mouse(&mut out, false, 35, 9, 4, true);
        assert_eq!(out, [0x1b, b'[', b'M', 67, 42, 37]);
    }
}

#[cfg(test)]
mod wheel_tests {
    use super::wheel_arrows;

    #[test]
    fn wheel_turns_become_arrow_presses() {
        assert_eq!(wheel_arrows(2, false), b"\x1b[A\x1b[A");
        assert_eq!(wheel_arrows(-1, false), b"\x1b[B");
        assert_eq!(wheel_arrows(1, true), b"\x1bOA");
        assert_eq!(wheel_arrows(-3, true), b"\x1bOB\x1bOB\x1bOB");
        assert!(wheel_arrows(0, false).is_empty());
    }
}

#[cfg(test)]
mod link_tests {
    use super::file_link;

    #[test]
    fn file_links_resolve_only_to_existing_files() {
        let dir = std::env::temp_dir().join(format!("flint-link-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.rs");
        std::fs::write(&file, "fn main() {}\n").unwrap();
        let (found, line) = file_link("main.rs:42:7", Some(&dir)).unwrap();
        assert_eq!(found, file.canonicalize().unwrap());
        assert_eq!(line, Some(42));
        assert_eq!(file_link("main.rs", Some(&dir)).unwrap().1, None);
        assert!(file_link("missing.rs:3", Some(&dir)).is_none(), "not an existing file");
        assert!(file_link("localhost:8080", Some(&dir)).is_none(), "no dot or slash: not a path");
        assert!(file_link("-rf.rs", Some(&dir)).is_none(), "never an option");
        assert!(file_link("main.rs:1", None).is_none(), "relative needs a folder");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod update_window_tests {
    use super::{Accept, accept_update, dialog_keys};
    use egui::{Event, Key, Modifiers, RawInput};

    #[test]
    fn the_button_and_enter_install_only_where_the_app_can() {
        assert_eq!(accept_update(false, true), Some(Accept::Install));
        assert_eq!(accept_update(false, false), Some(Accept::OpenPage));
        assert_eq!(accept_update(true, true), None);
        assert_eq!(accept_update(true, false), None);
    }

    #[test]
    fn a_held_enter_counts_once() {
        let ctx = egui::Context::default();
        let enter = |pressed| Event::Key { key: Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
        let frame = |events: Vec<Event>| {
            let mut keys = (false, false);
            let _ = ctx.run(RawInput { events, ..Default::default() }, |ctx| keys = dialog_keys(ctx));
            keys
        };
        assert_eq!(frame(vec![enter(true)]), (true, false));
        assert_eq!(frame(vec![enter(true)]), (false, false));
        assert_eq!(frame(vec![enter(false)]), (false, false));
        assert_eq!(frame(vec![enter(true)]), (true, false));
    }
}

#[cfg(test)]
mod keyboard_tests {
    use super::{keep_focus_off_widgets, release_focus};
    use egui::{Event, Key, Modifiers, RawInput, Sense, Vec2};

    #[test]
    fn tab_in_the_terminal_leaves_the_keyboard_there() {
        let ctx = egui::Context::default();
        let tab_key = Event::Key { key: Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        let frame = |events: Vec<Event>, before: &dyn Fn(&egui::Context)| {
            let _ = ctx.run(RawInput { events, ..Default::default() }, |ctx| {
                before(ctx);
                egui::CentralPanel::default().show(ctx, |ui| ui.allocate_exact_size(Vec2::splat(20.0), Sense::click()));
            });
            ctx.wants_keyboard_input()
        };
        frame(vec![], &|_| {});
        assert!(!frame(vec![tab_key.clone()], &keep_focus_off_widgets));
        // In a dialog Tab does go from button to button; closing it gives the keyboard back.
        assert!(frame(vec![tab_key], &|_| {}));
        assert!(!frame(vec![], &release_focus));
    }
}

#[cfg(test)]
mod update_tests {
    use super::{Found, on_newer};
    use crate::settings::Settings;
    use crate::updater::CAN_INSTALL;

    const NOW: i64 = 1_000_000;

    #[test]
    fn a_background_check_offers_installs_or_keeps_quiet() {
        let found = |s: &Settings| on_newer(s, false, "1.3.0", NOW);
        let base = Settings::default();
        assert_eq!(found(&base), Found::Offer);

        let on = Settings { auto_install: true, ..base.clone() };
        assert_eq!(found(&on), if CAN_INSTALL { Found::Install } else { Found::Offer });
        // What failed once is offered, the next version is tried again.
        assert_eq!(found(&Settings { failed_version: Some("1.3.0".into()), ..on.clone() }), Found::Offer);
        assert_eq!(found(&Settings { failed_version: Some("1.2.9".into()), ..on.clone() }), found(&on));

        for s in [base, on] {
            assert_eq!(found(&Settings { check_updates: false, ..s.clone() }), Found::Nothing);
            assert_eq!(found(&Settings { snoozed_until: NOW + 60, ..s.clone() }), Found::Nothing);
            assert_eq!(found(&Settings { skipped_version: Some("1.3.0".into()), ..s.clone() }), Found::Nothing);
        }
    }

    #[test]
    fn a_check_by_hand_always_offers() {
        let s = Settings {
            auto_install: true,
            check_updates: false,
            snoozed_until: NOW + 60,
            skipped_version: Some("1.3.0".into()),
            ..Settings::default()
        };
        assert_eq!(on_newer(&s, true, "1.3.0", NOW), Found::Offer);
    }
}

#[cfg(test)]
mod text_tests {
    use super::{ago, name_list};
    use crate::util::now_secs;

    #[test]
    fn running_programs_read_as_a_sentence() {
        let list = |names: &[&str]| name_list(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>());
        assert_eq!(list(&["vim"]), "vim");
        assert_eq!(list(&["vim", "node"]), "vim and node");
        assert_eq!(list(&["vim", "node", "vim", "make"]), "vim, node and make");
        assert_eq!(list(&[]), "");
    }

    #[test]
    fn times_ago_are_in_words() {
        let now = now_secs();
        assert_eq!(ago(now), "just now");
        assert_eq!(ago(now - 5 * 60), "5 min ago");
        assert_eq!(ago(now - 3 * 3600), "3 h ago");
        assert_eq!(ago(now - 86_400), "yesterday");
        assert_eq!(ago(now - 3 * 86_400), "3 days ago");
    }
}
