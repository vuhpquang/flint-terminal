//! One terminal: a shell on a PTY, parsed by alacritty's terminal core.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::mpsc::Sender;

use crate::kitty;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::tty::Shell;
use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle};
use alacritty_terminal::event_loop::{EventLoop, Msg, Notifier};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::Config;
use alacritty_terminal::{Term, tty};

use crate::layout::PaneId;
use crate::pointer::Asked;
use crate::render::PaintCache;

/// Forwards terminal events to the UI thread, tagged with the pane id.
///
/// Output only wakes the UI when the pane is on screen; a background tab's output is picked up
/// the next time the UI runs. Anything else (bell, exit, title) always wakes it.
#[derive(Clone)]
pub struct Listener {
    pub id: PaneId,
    pub tx: Sender<(PaneId, Event)>,
    pub ctx: egui::Context,
    pub visible: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let visible = self.visible.load(std::sync::atomic::Ordering::Relaxed);
        let is_output = matches!(event, Event::Wakeup);
        let _ = self.tx.send((self.id, event));
        if is_output {
            // Output bursts are drawn at most every 16 ms (about 60 frames a second).
            if visible {
                self.ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
        } else {
            self.ctx.request_repaint();
        }
    }
}

/// Settings that apply when a pane starts.
#[derive(Clone, PartialEq)]
pub struct PaneOpts {
    pub scrollback: usize,
    pub cursor: CursorShape,
    /// `None` uses the login shell.
    pub shell: Option<String>,
}

#[derive(Clone, Copy)]
pub struct Dims {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for Dims {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

pub struct Pane {
    pub id: PaneId,
    pub term: Arc<FairMutex<Term<Listener>>>,
    /// Pictures and their placements, shared with the PTY reader (see `kitty`).
    pub images: Arc<Mutex<crate::kitty::Store>>,
    /// The mouse pointer the program asked for, shared with the PTY reader (see `pointer`).
    pub pointer: Arc<Asked>,
    notifier: Notifier,
    /// Shell process id, used to read its working directory.
    pub pid: u32,
    pub cols: usize,
    pub rows: usize,
    /// Last title the program set (OSC 0/2), if any.
    pub title: Option<String>,
    pub cwd: Option<PathBuf>,
    pub exited: bool,
    /// Name of the program running in the foreground, if it is not the shell.
    pub program: Option<String>,
    /// Raw fd of the PTY master, to ask which process group is in the foreground.
    /// The PTY master's fd, read by the foreground probe (-1 where there is none).
    pub master_fd: i32,
    /// Cached rows of the grid, see `render::PaintCache`.
    pub paint: PaintCache,
    /// Whether the pane is on screen (its tab is the active one); see `Listener`.
    pub visible: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// When the shell was started, and whether its first output has arrived (profiling).
    pub spawned: std::time::Instant,
    pub got_output: bool,
    /// Absolute lines (scrollback + screen row) where a command prompt started, see `PROMPT_MARK`.
    pub prompts: Vec<usize>,
    /// When Enter was last pressed in this pane: a prompt after a long run means "command done".
    pub last_enter: std::cell::Cell<Option<std::time::Instant>>,
}

impl Pane {
    pub fn spawn(
        id: PaneId,
        cwd: Option<&Path>,
        opts: &PaneOpts,
        cols: usize,
        rows: usize,
        tx: Sender<(PaneId, Event)>,
        ctx: egui::Context,
    ) -> io::Result<Pane> {
        let visible = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let listener = Listener { id, tx, ctx, visible: visible.clone() };
        let term = Term::new(
            Config {
                scrolling_history: opts.scrollback,
                default_cursor_style: CursorStyle { shape: opts.cursor, blinking: false },
                // Programs may ask for the kitty keyboard protocol (CSI > 1 u); see keys::kitty_bytes.
                kitty_keyboard: true,
                ..Config::default()
            },
            &Dims { cols, rows },
            listener.clone(),
        );
        let window_size = WindowSize {
            num_lines: rows as u16,
            num_cols: cols as u16,
            cell_width: 8,
            cell_height: 16,
        };
        let options = tty::Options {
            working_directory: cwd.map(Path::to_path_buf),
            shell: opts.shell.as_ref().map(|p| Shell::new(p.clone(), Vec::new())),
            drain_on_exit: true,
            // `alacritty` terminfo is not installed on most Macs, so programs would fall back;
            // xterm-256color is everywhere and covers what Flint draws.
            env: HashMap::from([
                ("TERM".to_string(), "xterm-256color".to_string()),
                ("COLORTERM".to_string(), "truecolor".to_string()),
                // Claude Code shows pictures only in terminals it knows (Ghostty and WezTerm are on its
                // list, Flint is not). Flint speaks the kitty graphics protocol, so it declares itself
                // as Ghostty, the same as Wisp does (Ghostty's termio sets TERM_PROGRAM=ghostty).
                ("TERM_PROGRAM".to_string(), "ghostty".to_string()),
                ("TERM_PROGRAM_VERSION".to_string(), env!("CARGO_PKG_VERSION").to_string()),
            ]),
            ..Default::default()
        };
        let pty = tty::new(&options, window_size, id)?;
        #[cfg(unix)]
        let pid = pty.child().id();
        #[cfg(windows)]
        let pid = pty.child_watcher().pid().map_or(0, |p| p.get());
        #[cfg(unix)]
        let master_fd = std::os::fd::AsRawFd::as_raw_fd(pty.file());
        #[cfg(not(unix))]
        let master_fd = -1;
        let term = Arc::new(FairMutex::new(term));
        let images = Arc::new(Mutex::new(kitty::Store::default()));
        let pointer = Arc::new(Asked::default());
        // Unix reads go through `kitty::Filter`, which takes picture sequences out of the stream.
        #[cfg(unix)]
        let io = kitty::GraphicsPty::new(pty, master_fd, images.clone(), pointer.clone())?;
        #[cfg(not(unix))]
        let io = pty;
        let event_loop = EventLoop::new(term.clone(), listener, io, true, false)?;
        let notifier = Notifier(event_loop.channel());
        let _ = event_loop.spawn();
        Ok(Pane {
            id,
            term,
            images,
            pointer,
            notifier,
            pid,
            cols,
            rows,
            title: None,
            cwd: cwd.map(Path::to_path_buf),
            exited: false,
            program: None,
            master_fd,
            paint: PaintCache::default(),
            visible,
            spawned: std::time::Instant::now(),
            got_output: false,
            prompts: Vec::new(),
            last_enter: std::cell::Cell::new(None),
        })
    }

    pub fn write(&self, bytes: &[u8]) {
        if !self.exited && !bytes.is_empty() {
            let _ = self.notifier.0.send(Msg::Input(std::borrow::Cow::Owned(bytes.to_vec())));
        }
    }

    /// Resize the grid and the PTY, if the size changed.
    pub fn resize(&mut self, cols: usize, rows: usize, cell: (f32, f32)) {
        if cols == self.cols && rows == self.rows {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        self.term.lock().resize(Dims { cols, rows });
        let _ = self.notifier.0.send(Msg::Resize(WindowSize {
            num_lines: rows as u16,
            num_cols: cols as u16,
            cell_width: cell.0 as u16,
            cell_height: cell.1 as u16,
        }));
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        // Stops the PTY loop; the shell gets SIGHUP.
        let _ = self.notifier.0.send(Msg::Shutdown);
    }
}
