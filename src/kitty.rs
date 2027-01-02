//! Pictures in the terminal: the kitty graphics protocol, the way Claude Code and other tools show an
//! image. A program sends `ESC _ G <keys> ; <base64> ESC \` (APC). alacritty's parser drops APC, so
//! `Filter` takes those sequences out of the PTY stream before the parser sees them, decodes the
//! picture into `Store`, and leaves a marker title in their place. The UI places the picture when it
//! handles that title (`place_at_cursor`, called from `app.rs`), and `draw` paints it each frame.
//!
//! Supported: transmit (`a=t`), transmit and show (`a=T`), show a sent picture (`a=p`), delete
//! (`a=d`), query (`a=q`); PNG (`f=100`), raw RGB/RGBA (`f=24`/`f=32`) sent in one or more chunks
//! (`m=1`), direct transmission only. Compression and files are not supported.
//!
//! `Filter` also reads the pointer a program asks for (OSC 22, see `pointer`) and what ends it; those bytes stay
//! in the stream.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use alacritty_terminal::Term;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::vte::ansi::Color;
use egui::{Color32, ColorImage, Painter, Pos2, Rect, TextureHandle, TextureOptions, Vec2};

use crate::kitty_diacritics::DIACRITICS;
use crate::pane::{Listener, Pane};
#[cfg(unix)]
use crate::pointer::Asked;

/// The character a program prints for each cell of a Unicode placeholder picture (`U=1`).
pub const PLACEHOLDER: char = '\u{10EEEE}';

/// Title prefix of the marker that `Filter` leaves where a picture was sent. The rest is the request
/// number. Like the prompt mark, the UI reads it and never shows it.
pub const MARK: &str = "flint-img:";

/// Pictures kept in memory; the oldest goes first.
const MAX_IMAGES: usize = 32;
/// Placements kept on screen; the oldest goes first.
const MAX_PLACEMENTS: usize = 128;
/// Largest APC payload (base64 of one picture) accepted.
const MAX_PAYLOAD: usize = 64 * 1024 * 1024;
/// Decoded pictures kept per pane, in bytes (4 per pixel); the oldest goes first. kitty's own limit.
const MAX_STORE_BYTES: usize = 320 * 1024 * 1024;
/// Largest PNG decoded: a small file can unpack to gigabytes.
const MAX_DECODED_BYTES: u64 = 256 * 1024 * 1024;
const MAX_SIDE_PX: u32 = 16_384;
/// Largest side of a picture in cells, whatever the program asks for.
const MAX_CELLS: usize = 1000;

/// A picture on screen: its top-left cell in absolute lines (scrollback + row, as `Pane::prompts`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Placement {
    pub image: u32,
    pub abs_line: usize,
    pub col: usize,
    pub cols: usize,
    pub rows: usize,
}

/// A request to show an image at the cursor, waiting for the UI to read the cursor.
#[derive(Clone, Copy, Debug)]
struct Request {
    image: u32,
    cols: Option<u32>,
    rows: Option<u32>,
}

#[derive(Default)]
pub struct Store {
    images: HashMap<u32, Arc<ColorImage>>,
    order: VecDeque<u32>,
    /// Uploaded to the GPU on first draw, by the UI thread only.
    textures: HashMap<u32, TextureHandle>,
    requests: HashMap<u64, Request>,
    next_seq: u64,
    pub placements: Vec<Placement>,
    /// Unicode placeholder pictures (`U=1`): their size in cells, per (image id, placement id).
    /// None means "from the picture's own size".
    virtuals: HashMap<(u32, u32), (Option<u32>, Option<u32>)>,
}

impl Store {
    fn put(&mut self, id: u32, image: ColorImage) {
        if self.images.insert(id, Arc::new(image)).is_none() {
            self.order.push_back(id);
        }
        self.textures.remove(&id);
        // The newest picture always stays: one picture is never larger than the limit.
        while self.order.len() > MAX_IMAGES || (self.order.len() > 1 && self.bytes() > MAX_STORE_BYTES) {
            if let Some(old) = self.order.pop_front() {
                self.images.remove(&old);
                self.textures.remove(&old);
                self.placements.retain(|p| p.image != old);
                self.virtuals.retain(|(image, _), _| *image != old);
            }
        }
    }

    fn bytes(&self) -> usize {
        self.images.values().map(|img| img.pixels.len() * 4).sum()
    }

    /// Ask the UI to show image `image` at the cursor. Returns the marker title to send.
    fn request(&mut self, image: u32, cols: Option<u32>, rows: Option<u32>) -> String {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.requests.insert(seq, Request { image, cols, rows });
        format!("{MARK}{seq}")
    }
}

/// Places the request `seq` at the cursor (absolute line `abs_line`, column `col`). Returns the
/// size in cells, so the caller can move the cursor past the picture.
fn place(store: &mut Store, seq: u64, abs_line: usize, col: usize, cell: Vec2, ppp: f32) -> Option<(usize, usize)> {
    let req = store.requests.remove(&seq)?;
    let image = store.images.get(&req.image)?;
    let (cols, rows) = cells_for(req.cols, req.rows, image.size, cell, ppp);
    store.placements.push(Placement { image: req.image, abs_line, col, cols, rows });
    if store.placements.len() > MAX_PLACEMENTS {
        store.placements.remove(0);
    }
    Some((cols, rows))
}

/// Size in cells of a picture of `px` pixels. A missing width or height follows the picture's
/// aspect ratio. A cell is in points; the picture's size is in pixels. Never more than `MAX_CELLS`.
fn cells_for(cols: Option<u32>, rows: Option<u32>, px: [usize; 2], cell: Vec2, ppp: f32) -> (usize, usize) {
    let (w, h) = (px[0].max(1) as f32, px[1].max(1) as f32);
    let cols = cols.map(|c| c as usize).unwrap_or_else(|| ((w / ppp) / cell.x).ceil() as usize).clamp(1, MAX_CELLS);
    let rows = rows
        .map(|r| r as usize)
        .unwrap_or_else(|| ((cols as f32 * cell.x) * (h / w) / cell.y).ceil() as usize)
        .clamp(1, MAX_CELLS);
    (cols, rows)
}

/// Handles a marker title from the UI thread: places the picture at the cursor, then moves the
/// cursor below and to the right of it, as kitty does by default.
pub fn place_at_cursor(pane: &Pane, seq: u64, cell: Vec2, ppp: f32) {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::vte::ansi::Handler;
    let mut term = pane.term.lock();
    let (abs_line, col) = {
        let grid = term.grid();
        (grid.history_size() + grid.cursor.point.line.0.max(0) as usize, grid.cursor.point.column.0)
    };
    let placed = {
        let mut store = pane.images.lock().unwrap_or_else(|e| e.into_inner());
        place(&mut store, seq, abs_line, col, cell, ppp)
    };
    if let Some((cols, rows)) = placed {
        for _ in 1..rows {
            term.linefeed();
        }
        term.carriage_return();
        term.move_forward(col + cols);
    }
}

/// Paints the pictures that overlap the screen. `top` is the absolute line of screen row 0.
pub fn draw(painter: &Painter, store: &Mutex<Store>, top: usize, rows: usize, origin: Pos2, cell: Vec2) {
    let mut store = store.lock().unwrap_or_else(|e| e.into_inner());
    if store.placements.is_empty() {
        return;
    }
    let placements = store.placements.clone();
    for p in placements {
        let first = p.abs_line as i64 - top as i64;
        if first + p.rows as i64 <= 0 || first >= rows as i64 {
            continue;
        }
        let Some(tex) = texture(&mut store, painter, p.image) else { continue };
        let min = origin + Vec2::new(p.col as f32 * cell.x, first as f32 * cell.y);
        let rect = Rect::from_min_size(min, Vec2::new(p.cols as f32 * cell.x, p.rows as f32 * cell.y));
        painter.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    }
}

/// The GPU texture of an image, uploaded on first use (UI thread only).
fn texture(store: &mut Store, painter: &Painter, id: u32) -> Option<TextureHandle> {
    if let Some(t) = store.textures.get(&id) {
        return Some(t.clone());
    }
    let img = store.images.get(&id).cloned()?;
    // The renderer panics on a texture larger than the GPU takes, which would close every tab.
    let max_side = painter.ctx().input(|i| i.max_texture_side);
    if img.size.iter().any(|&side| side > max_side) {
        return None;
    }
    let tex = painter.ctx().load_texture(format!("flint-img-{id}"), (*img).clone(), TextureOptions::LINEAR);
    store.textures.insert(id, tex.clone());
    Some(tex)
}

/// Paints Unicode placeholder pictures: each placeholder cell shows its part of the picture. The
/// picture comes from the cell's foreground colour, the placement from its underline colour, the
/// row and column from the combining characters after the placeholder (kitty's rule).
pub fn draw_placeholders(painter: &Painter, term: &Term<Listener>, store: &Mutex<Store>, cols: usize, rows: usize, offset: usize, origin: Pos2, cell: Vec2) {
    let grid = term.grid();
    // (screen row, screen col, image, placement, picture row, picture col)
    let mut found: Vec<(usize, usize, u32, u32, usize, usize)> = Vec::new();
    let index_of = |ch: Option<&char>| ch.and_then(|ch| DIACRITICS.iter().position(|&d| d == *ch as u32));
    for r in 0..rows {
        let line = Line(r as i32 - offset as i32);
        // Omitted row/column numbers continue from the cell before (kitty's rule).
        let mut prev: Option<(usize, usize)> = None;
        for c in 0..cols {
            let cell_ref = &grid[Point::new(line, Column(c))];
            if cell_ref.c != PLACEHOLDER {
                prev = None;
                continue;
            }
            let zw = cell_ref.zerowidth().unwrap_or(&[]);
            let row_idx = index_of(zw.first()).or(prev.map(|(pr, _)| pr));
            let col_idx = index_of(zw.get(1)).or(prev.map(|(_, pc)| pc + 1));
            let (Some(ri), Some(ci)) = (row_idx, col_idx) else { continue };
            prev = Some((ri, ci));
            let mut image = color_id(cell_ref.fg);
            if let Some(high) = index_of(zw.get(2)) {
                image |= (high as u32) << 24;
            }
            let placement = cell_ref.underline_color().map(color_id).unwrap_or(0);
            if image != 0 {
                found.push((r, c, image, placement, ri, ci));
            }
        }
    }
    if found.is_empty() {
        return;
    }
    let ppp = painter.ctx().pixels_per_point();
    let mut store = store.lock().unwrap_or_else(|e| e.into_inner());
    for (r, c, image, placement, ri, ci) in found {
        // The placement id is optional in the cell's underline colour; without it, any placement of
        // this picture will do (a picture is normally placed once).
        let Some(&(vc, vr)) = store.virtuals.get(&(image, placement)).or_else(|| {
            store.virtuals.iter().find(|((i, _), _)| *i == image).map(|(_, v)| v)
        }) else {
            continue;
        };
        let Some(px) = store.images.get(&image).map(|i| i.size) else { continue };
        let (vc, vr) = cells_for(vc, vr, px, cell, ppp);
        if ci >= vc || ri >= vr {
            continue;
        }
        let Some(tex) = texture(&mut store, painter, image) else { continue };
        let min = origin + Vec2::new(c as f32 * cell.x, r as f32 * cell.y);
        let uv = Rect::from_min_max(
            Pos2::new(ci as f32 / vc as f32, ri as f32 / vr as f32),
            Pos2::new((ci + 1) as f32 / vc as f32, (ri + 1) as f32 / vr as f32),
        );
        painter.image(tex.id(), Rect::from_min_size(min, cell), uv, Color32::WHITE);
    }
}

/// The number a colour stands for in a placeholder: 24-bit RGB or a 256-colour index.
fn color_id(color: Color) -> u32 {
    match color {
        Color::Spec(rgb) => ((rgb.r as u32) << 16) | ((rgb.g as u32) << 8) | rgb.b as u32,
        Color::Indexed(i) => i as u32,
        Color::Named(_) => 0,
    }
}

// ---- Parsing (pure, unit-tested) ----

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Control {
    pub action: u8,
    pub format: u32,
    pub id: u32,
    pub placement: u32,
    pub width: u32,
    pub height: u32,
    pub cols: Option<u32>,
    pub rows: Option<u32>,
    pub more: bool,
    pub quiet: u32,
    pub delete: u8,
    pub medium: u8,
    /// `U=1`: a Unicode placeholder picture, placed by the characters the program prints.
    pub unicode: bool,
}

impl Control {
    /// Parses `a=T,f=100,i=7,m=1` (the part of an APC before `;`).
    pub fn parse(keys: &str) -> Control {
        let mut c = Control { action: b't', format: 32, medium: b'd', ..Control::default() };
        for kv in keys.split(',') {
            let Some((k, v)) = kv.split_once('=') else { continue };
            let num = || v.parse::<u32>().unwrap_or(0);
            match k {
                "a" => c.action = v.bytes().next().unwrap_or(b't'),
                "f" => c.format = num(),
                "t" => c.medium = v.bytes().next().unwrap_or(b'd'),
                "i" => c.id = num(),
                "p" => c.placement = num(),
                "s" => c.width = num(),
                "v" => c.height = num(),
                "c" => c.cols = Some(num()),
                "r" => c.rows = Some(num()),
                "m" => c.more = num() == 1,
                "q" => c.quiet = num(),
                "d" => c.delete = v.bytes().next().unwrap_or(b'a'),
                "U" => c.unicode = num() == 1,
                _ => {}
            }
        }
        c
    }
}

/// Standard base64 (with or without padding; whitespace skipped). None on a bad character.
pub fn base64_decode(input: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &b in input {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

/// Decodes a transmitted picture into RGBA pixels.
pub fn decode(ctrl: &Control, data: &[u8]) -> Result<ColorImage, &'static str> {
    match ctrl.format {
        100 => {
            // The size as RGBA, from the header: a grey picture takes four times its own size once converted.
            let (w, h) = image::ImageReader::with_format(std::io::Cursor::new(data), image::ImageFormat::Png)
                .into_dimensions()
                .map_err(|_| "EBADPNG")?;
            if u64::from(w) * u64::from(h) * 4 > MAX_DECODED_BYTES {
                return Err("EFBIG");
            }
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(MAX_SIDE_PX);
            limits.max_image_height = Some(MAX_SIDE_PX);
            limits.max_alloc = Some(MAX_DECODED_BYTES);
            let mut reader = image::ImageReader::with_format(std::io::Cursor::new(data), image::ImageFormat::Png);
            reader.limits(limits);
            let img = reader.decode().map_err(|_| "EBADPNG")?;
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            Ok(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
        }
        24 | 32 => {
            let (w, h) = (ctrl.width as usize, ctrl.height as usize);
            let bpp = if ctrl.format == 24 { 3 } else { 4 };
            let expected = w.checked_mul(h).and_then(|px| px.checked_mul(bpp));
            if w == 0 || h == 0 || expected != Some(data.len()) {
                return Err("EINVAL");
            }
            let rgba: Vec<u8> = if bpp == 4 {
                data.to_vec()
            } else {
                data.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect()
            };
            Ok(ColorImage::from_rgba_unmultiplied([w, h], &rgba))
        }
        _ => Err("EINVAL"),
    }
}

/// Where the filter is between bytes of the PTY stream.
#[cfg(unix)]
#[derive(Clone, Copy, PartialEq)]
enum Scan {
    Text,
    Esc,
    Apc,
    ApcEsc,
    /// Inside a CSI sequence (`ESC [`), kept until its final byte: only XTVERSION is taken out.
    Csi,
    /// Inside an OSC sequence (`ESC ]`) that may be OSC 22; any other one is `Text` after its first bytes.
    Osc,
}

/// Reads the PTY master and takes kitty APC sequences out of the stream. Everything else is passed on
/// unchanged, so the parser sees the same bytes it always did.
#[cfg(unix)]
pub struct Filter {
    fd: std::fs::File,
    /// The same PTY, for replies to a program (query, errors). Writing here is input to the program.
    reply: std::fs::File,
    store: Arc<Mutex<Store>>,
    scan: Scan,
    apc: Vec<u8>,
    /// Bytes ready for the parser, and how many of them were handed out.
    out: Vec<u8>,
    out_pos: usize,
    /// A transmission in progress (`m=1`): the first chunk's keys and the data so far.
    chunks: Option<(Control, Vec<u8>)>,
    raw: Vec<u8>,
    /// Parameters of the CSI sequence being read (see `Scan::Csi`).
    csi: Vec<u8>,
    /// Body of the OSC sequence being read (see `Scan::Osc`).
    osc: Vec<u8>,
    /// The pointer the program asked for, shared with the UI.
    pointer: Arc<Asked>,
    /// `FLINT_KITTY_LOG=<file>`: append each graphics command's keys (never its payload) and each reply.
    log: Option<std::path::PathBuf>,
}

#[cfg(unix)]
impl Filter {
    pub fn new(master_fd: std::os::fd::RawFd, store: Arc<Mutex<Store>>, pointer: Arc<Asked>) -> std::io::Result<Filter> {
        use std::os::fd::FromRawFd;
        // SAFETY: fcntl returns a new fd we own; it is wrapped once in each File below. F_DUPFD_CLOEXEC
        // keeps the PTY master out of the shell's children (they would otherwise inherit it).
        let dup = unsafe { libc::fcntl(master_fd, libc::F_DUPFD_CLOEXEC, 3) };
        if dup < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let fd = unsafe { std::fs::File::from_raw_fd(dup) };
        let reply = fd.try_clone()?;
        Ok(Filter {
            fd,
            reply,
            store,
            scan: Scan::Text,
            apc: Vec::new(),
            out: Vec::new(),
            out_pos: 0,
            chunks: None,
            raw: vec![0; 64 * 1024],
            csi: Vec::new(),
            osc: Vec::new(),
            pointer,
            log: std::env::var_os("FLINT_KITTY_LOG").map(Into::into),
        })
    }

    fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.scan = match self.scan {
                Scan::Text => {
                    if b == 0x1b {
                        Scan::Esc
                    } else {
                        self.out.push(b);
                        Scan::Text
                    }
                }
                Scan::Esc => {
                    if b == b'_' {
                        self.apc.clear();
                        Scan::Apc
                    } else if b == b'[' {
                        self.csi.clear();
                        Scan::Csi
                    } else if b == b']' {
                        self.osc.clear();
                        self.out.extend_from_slice(b"\x1b]");
                        Scan::Osc
                    } else {
                        // RIS, a full reset.
                        if b == b'c' {
                            self.pointer.set(None);
                        }
                        self.out.push(0x1b);
                        if b == 0x1b {
                            Scan::Esc
                        } else {
                            self.out.push(b);
                            Scan::Text
                        }
                    }
                }
                Scan::Csi => match b {
                    0x20..=0x3f => {
                        self.csi.push(b);
                        Scan::Csi
                    }
                    0x40..=0x7e => {
                        // XTVERSION (`CSI > 0 q` or `CSI > q`) asks which terminal this is.
                        if b == b'q' && (self.csi == b">" || self.csi == b">0") {
                            self.answer_version();
                        } else {
                            if gives_mouse_back(&self.csi, b) {
                                self.pointer.set(None);
                            }
                            self.out.extend_from_slice(b"\x1b[");
                            let params = std::mem::take(&mut self.csi);
                            self.out.extend_from_slice(&params);
                            self.out.push(b);
                        }
                        Scan::Text
                    }
                    _ => {
                        // Not a valid CSI: pass what was read on, then handle this byte as text.
                        self.out.extend_from_slice(b"\x1b[");
                        let params = std::mem::take(&mut self.csi);
                        self.out.extend_from_slice(&params);
                        self.scan = Scan::Text;
                        if b == 0x1b {
                            Scan::Esc
                        } else {
                            self.out.push(b);
                            Scan::Text
                        }
                    }
                },
                Scan::Osc => {
                    if b == 0x07 || b == 0x1b {
                        if let Some(icon) = crate::pointer::parse(&self.osc) {
                            self.pointer.set(icon);
                        }
                    }
                    if b == 0x1b {
                        Scan::Esc
                    } else {
                        self.out.push(b);
                        self.osc.push(b);
                        if b >= 0x20 && crate::pointer::may_be_request(&self.osc) { Scan::Osc } else { Scan::Text }
                    }
                }
                Scan::Apc => {
                    if b == 0x1b {
                        Scan::ApcEsc
                    } else {
                        if self.apc.len() <= MAX_PAYLOAD {
                            self.apc.push(b);
                        }
                        Scan::Apc
                    }
                }
                Scan::ApcEsc => {
                    if b == b'\\' {
                        let apc = std::mem::take(&mut self.apc);
                        self.command(&apc);
                        Scan::Text
                    } else {
                        if self.apc.len() <= MAX_PAYLOAD {
                            self.apc.push(0x1b);
                        }
                        if b == 0x1b {
                            Scan::ApcEsc
                        } else {
                            if self.apc.len() <= MAX_PAYLOAD {
                                self.apc.push(b);
                            }
                            Scan::Apc
                        }
                    }
                }
            };
        }
    }

    /// One complete APC body (after `ESC _`). Only `G` (graphics) is handled; others are dropped.
    fn command(&mut self, apc: &[u8]) {
        let Some(body) = apc.strip_prefix(b"G") else { return };
        let (keys, payload) = match body.iter().position(|&b| b == b';') {
            Some(i) => (&body[..i], &body[i + 1..]),
            None => (body, &[][..]),
        };
        self.log_line(&format!("cmd {}", String::from_utf8_lossy(keys)));
        let ctrl = Control::parse(&String::from_utf8_lossy(keys));
        if let Some((_, data)) = self.chunks.as_mut() {
            // Past the limit the rest is dropped; the cut picture then fails to decode.
            if data.len() + payload.len() <= MAX_PAYLOAD {
                data.extend_from_slice(payload);
            }
            if ctrl.more {
                return;
            }
            let (first, data) = self.chunks.take().unwrap_or((ctrl.clone(), Vec::new()));
            self.run(first, &data);
        } else if ctrl.more {
            self.chunks = Some((ctrl, payload.to_vec()));
        } else {
            self.run(ctrl, payload);
        }
    }

    fn run(&mut self, ctrl: Control, payload: &[u8]) {
        match ctrl.action {
            b'q' | b't' | b'T' => {
                let data = match ctrl.medium {
                    b'd' => base64_decode(payload).ok_or("EINVAL:bad base64"),
                    b'f' | b't' => read_file(payload, ctrl.medium == b't'),
                    _ => Err("EINVAL:unsupported medium"),
                };
                let data = match data {
                    Ok(data) => data,
                    Err(msg) => return self.answer(ctrl.id, ctrl.quiet, msg),
                };
                let img = match decode(&ctrl, &data) {
                    Ok(img) => img,
                    // A file's contents are not echoed back: a bad file looks the same as a denied one.
                    Err(_) if ctrl.medium != b'd' => return self.answer(ctrl.id, ctrl.quiet, FILE_DENIED),
                    Err(msg) => return self.answer(ctrl.id, ctrl.quiet, msg),
                };
                if ctrl.action == b'q' {
                    return self.answer(ctrl.id, ctrl.quiet, "OK");
                }
                let id = if ctrl.id == 0 { next_auto_id() } else { ctrl.id };
                self.store.lock().unwrap_or_else(|e| e.into_inner()).put(id, img);
                if ctrl.action == b'T' {
                    self.display(id, &ctrl);
                }
            }
            b'p' => {
                let known = self.store.lock().unwrap_or_else(|e| e.into_inner()).images.contains_key(&ctrl.id);
                if known {
                    self.display(ctrl.id, &ctrl);
                } else {
                    self.answer(ctrl.id, ctrl.quiet, "ENOENT:no such image");
                }
            }
            b'd' => {
                let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
                match ctrl.delete {
                    b'i' | b'I' => store.placements.retain(|p| p.image != ctrl.id),
                    b'a' | b'A' => store.placements.clear(),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// Show picture `id`: a placeholder picture waits for the program's characters; any other is
    /// placed at the cursor by the UI.
    fn display(&mut self, id: u32, ctrl: &Control) {
        if ctrl.unicode {
            self.store.lock().unwrap_or_else(|e| e.into_inner()).virtuals.insert((id, ctrl.placement), (ctrl.cols, ctrl.rows));
        } else {
            self.show(id, ctrl);
        }
    }

    /// Queue a marker title: the UI places the picture where the cursor is when it gets there.
    fn show(&mut self, id: u32, ctrl: &Control) {
        let marker = self.store.lock().unwrap_or_else(|e| e.into_inner()).request(id, ctrl.cols, ctrl.rows);
        self.out.extend_from_slice(format!("\x1b]2;{marker}\x07").as_bytes());
    }

    /// Answer XTVERSION with `DCS > | name ST`, the way Ghostty and kitty do.
    fn answer_version(&mut self) {
        use std::io::Write;
        self.log_line("xtversion query");
        // Same identity as TERM_PROGRAM (see pane.rs): Claude Code enables pictures for Ghostty by name.
        let _ = self.reply.write_all(format!("\x1bP>|ghostty {}\x1b\\", env!("CARGO_PKG_VERSION")).as_bytes());
    }

    /// Reply `ESC _ G i=<id>;<msg> ESC \` unless the program asked for quiet (q=1 errors, q=2 all).
    fn answer(&mut self, id: u32, quiet: u32, msg: &str) {
        use std::io::Write;
        let is_error = msg != "OK";
        self.log_line(&format!("reply i={id} q={quiet} {msg}"));
        if id == 0 || quiet == 2 || (quiet == 1 && is_error) {
            return;
        }
        let _ = self.reply.write_all(format!("\x1b_Gi={id};{msg}\x1b\\").as_bytes());
    }
}

/// Whether a CSI sequence ends mouse reports (`CSI ? 1000 l`, 1002, 1003) or resets the terminal (`CSI ! p`).
/// The pointer a program asked for goes with them.
#[cfg(unix)]
fn gives_mouse_back(params: &[u8], last: u8) -> bool {
    match last {
        b'l' => params.strip_prefix(b"?").is_some_and(|p| p.split(|&b| b == b';').any(|n| matches!(n, b"1000" | b"1002" | b"1003"))),
        b'p' => params == b"!",
        _ => false,
    }
}

/// The one error a program sees when a file cannot be used, so the reply does not reveal whether a
/// file exists, what it is, or how big it is.
#[cfg(unix)]
const FILE_DENIED: &str = "EINVAL:file not allowed";

/// Reads a picture a program wrote to a temporary file (`t=t`, or `t=f` in a temporary folder).
/// Terminal output is untrusted, so only files inside the temporary folders are read, only regular
/// files (no symlinks), and `t=t` removes the file only when its name is `tty-graphics-protocol`.
/// `payload` is the base64 of the path.
#[cfg(unix)]
fn read_file(payload: &[u8], remove: bool) -> Result<Vec<u8>, &'static str> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let path = String::from_utf8(base64_decode(payload).ok_or(FILE_DENIED)?).map_err(|_| FILE_DENIED)?;
    let real = std::fs::canonicalize(&path).map_err(|_| FILE_DENIED)?;
    let allowed_dirs = [std::env::temp_dir(), std::path::PathBuf::from("/tmp"), std::path::PathBuf::from("/dev/shm")];
    let inside = allowed_dirs
        .iter()
        .filter_map(|d| std::fs::canonicalize(d).ok())
        .any(|d| real.starts_with(&d));
    let named = real.file_name().is_some_and(|n| n.to_string_lossy().contains("tty-graphics-protocol"));
    if !inside || (remove && !named) {
        return Err(FILE_DENIED);
    }
    // Opened once, then checked and read through the same descriptor, so the file cannot be swapped for a
    // link or a pipe in between, or grow past the limit while it is read.
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&real)
        .map_err(|_| FILE_DENIED)?;
    let meta = file.metadata().map_err(|_| FILE_DENIED)?;
    if !meta.is_file() || meta.len() > MAX_PAYLOAD as u64 {
        return Err(FILE_DENIED);
    }
    let mut data = Vec::new();
    file.take(MAX_PAYLOAD as u64).read_to_end(&mut data).map_err(|_| FILE_DENIED)?;
    if remove {
        let _ = std::fs::remove_file(&real);
    }
    Ok(data)
}

#[cfg(unix)]
impl Filter {
    fn log_line(&self, line: &str) {
        use std::io::Write;
        if let Some(path) = &self.log {
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                let _ = writeln!(f, "{line}");
            }
        }
    }
}

#[cfg(unix)]
fn next_auto_id() -> u32 {
    // Images without an id get one from the top of the range, away from what programs pick.
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0xF000_0000);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(unix)]
impl std::io::Read for Filter {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            if self.out_pos < self.out.len() {
                let n = (self.out.len() - self.out_pos).min(buf.len());
                buf[..n].copy_from_slice(&self.out[self.out_pos..self.out_pos + n]);
                self.out_pos += n;
                if self.out_pos == self.out.len() {
                    self.out.clear();
                    self.out_pos = 0;
                }
                return Ok(n);
            }
            // Would-block and end-of-file pass straight through; the event loop handles both.
            let mut raw = std::mem::take(&mut self.raw);
            let got = self.fd.read(&mut raw);
            self.raw = raw;
            let n = got?;
            if n == 0 {
                return Ok(0);
            }
            let raw = std::mem::take(&mut self.raw);
            self.feed(&raw[..n]);
            self.raw = raw;
        }
    }
}

/// The PTY as alacritty's event loop sees it: the same device, read through `Filter`.
#[cfg(unix)]
pub struct GraphicsPty {
    pty: alacritty_terminal::tty::Pty,
    filter: Filter,
}

#[cfg(unix)]
impl GraphicsPty {
    pub fn new(
        pty: alacritty_terminal::tty::Pty,
        master_fd: std::os::fd::RawFd,
        store: Arc<Mutex<Store>>,
        pointer: Arc<Asked>,
    ) -> std::io::Result<GraphicsPty> {
        let filter = Filter::new(master_fd, store, pointer)?;
        Ok(GraphicsPty { pty, filter })
    }
}

#[cfg(unix)]
impl alacritty_terminal::tty::EventedReadWrite for GraphicsPty {
    type Reader = Filter;
    type Writer = std::fs::File;

    unsafe fn register(
        &mut self,
        poll: &Arc<polling::Poller>,
        interest: polling::Event,
        mode: polling::PollMode,
    ) -> std::io::Result<()> {
        unsafe { <alacritty_terminal::tty::Pty as alacritty_terminal::tty::EventedReadWrite>::register(&mut self.pty, poll, interest, mode) }
    }

    fn reregister(&mut self, poll: &Arc<polling::Poller>, interest: polling::Event, mode: polling::PollMode) -> std::io::Result<()> {
        <alacritty_terminal::tty::Pty as alacritty_terminal::tty::EventedReadWrite>::reregister(&mut self.pty, poll, interest, mode)
    }

    fn deregister(&mut self, poll: &Arc<polling::Poller>) -> std::io::Result<()> {
        <alacritty_terminal::tty::Pty as alacritty_terminal::tty::EventedReadWrite>::deregister(&mut self.pty, poll)
    }

    fn reader(&mut self) -> &mut Filter {
        &mut self.filter
    }

    fn writer(&mut self) -> &mut std::fs::File {
        <alacritty_terminal::tty::Pty as alacritty_terminal::tty::EventedReadWrite>::writer(&mut self.pty)
    }
}

#[cfg(unix)]
impl alacritty_terminal::tty::EventedPty for GraphicsPty {
    fn next_child_event(&mut self) -> Option<alacritty_terminal::tty::ChildEvent> {
        <alacritty_terminal::tty::Pty as alacritty_terminal::tty::EventedPty>::next_child_event(&mut self.pty)
    }
}

#[cfg(unix)]
impl alacritty_terminal::event::OnResize for GraphicsPty {
    fn on_resize(&mut self, window_size: alacritty_terminal::event::WindowSize) {
        <alacritty_terminal::tty::Pty as alacritty_terminal::event::OnResize>::on_resize(&mut self.pty, window_size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank(size: [usize; 2]) -> ColorImage {
        ColorImage::new(size, vec![Color32::BLACK; size[0] * size[1]])
    }

    #[test]
    fn control_keys_parse() {
        let c = Control::parse("a=T,f=100,i=7,m=1,c=10,r=4,q=2");
        assert_eq!(c.action, b'T');
        assert_eq!(c.format, 100);
        assert_eq!(c.id, 7);
        assert!(c.more);
        assert_eq!((c.cols, c.rows, c.quiet), (Some(10), Some(4), 2));
    }

    #[test]
    fn base64_round_trip() {
        assert_eq!(base64_decode(b"aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode(b"aGVsbG8").unwrap(), b"hello");
        assert_eq!(base64_decode(b"aGVs\nbG8=").unwrap(), b"hello");
        assert!(base64_decode(b"a$b").is_none());
    }

    #[test]
    fn raw_rgb_becomes_opaque_rgba() {
        let c = Control::parse("f=24,s=2,v=1");
        let img = decode(&c, &[255, 0, 0, 0, 255, 0]).unwrap();
        assert_eq!(img.size, [2, 1]);
        assert_eq!(img.pixels[0], Color32::from_rgb(255, 0, 0));
        assert_eq!(img.pixels[1], Color32::from_rgb(0, 255, 0));
        assert!(decode(&c, &[0, 0]).is_err());
    }

    #[test]
    fn placement_size_from_pixels_and_cells() {
        let mut store = Store::default();
        store.put(1, blank([400, 200]));
        let marker = store.request(1, None, None);
        assert_eq!(marker, "flint-img:0");
        // 400 px at 2x is 200 pt; a cell is 8 pt wide, so 25 columns; 200 px tall is 100 pt at 2x,
        // and 25 columns of 8 pt keep the 2:1 aspect: 25 * 8 * 0.5 / 16 = 6.25, so 7 rows.
        let placed = place(&mut store, 0, 10, 3, Vec2::new(8.0, 16.0), 2.0).unwrap();
        assert_eq!(placed, (25, 7));
        assert_eq!(store.placements[0], Placement { image: 1, abs_line: 10, col: 3, cols: 25, rows: 7 });
    }

    #[test]
    fn explicit_size_wins() {
        let mut store = Store::default();
        store.put(2, blank([10, 10]));
        store.request(2, Some(4), Some(2));
        assert_eq!(place(&mut store, 0, 0, 0, Vec2::new(8.0, 16.0), 1.0), Some((4, 2)));
    }

    #[test]
    fn a_huge_requested_size_is_capped() {
        // `place_at_cursor` feeds one line per row under the terminal lock: `r=4294967295` would hang Flint.
        let size = cells_for(Some(u32::MAX), Some(u32::MAX), [1, 1], Vec2::new(8.0, 16.0), 1.0);
        assert_eq!(size, (MAX_CELLS, MAX_CELLS));
        // A 1 px wide, very tall picture gets its rows from its shape: same cap.
        assert_eq!(cells_for(Some(1000), None, [1, 100_000], Vec2::new(8.0, 16.0), 1.0).1, MAX_CELLS);
    }

    #[test]
    fn raw_size_that_overflows_is_refused() {
        // 2^31 x 2^31 x 4 wraps to 0, the length of an empty payload.
        let c = Control::parse("f=32,s=2147483648,v=2147483648");
        assert!(decode(&c, &[]).is_err());
    }

    #[test]
    fn a_png_with_a_huge_side_is_refused() {
        let png = |w: u32, h: u32| {
            let mut out = std::io::Cursor::new(Vec::new());
            image::RgbaImage::new(w, h).write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        let c = Control::parse("f=100");
        assert_eq!(decode(&c, &png(3, 2)).unwrap().size, [3, 2]);
        assert!(decode(&c, &png(MAX_SIDE_PX + 1, 1)).is_err());
    }

    #[test]
    fn a_grey_png_is_measured_as_rgba() {
        // 67 MB of grey pixels, but 269 MB as RGBA: over the limit.
        let mut out = std::io::Cursor::new(Vec::new());
        image::GrayImage::new(8200, 8200).write_to(&mut out, image::ImageFormat::Png).unwrap();
        assert_eq!(decode(&Control::parse("f=100"), &out.into_inner()).err(), Some("EFBIG"));
    }

    #[test]
    fn old_pictures_go_when_the_store_is_too_big() {
        let mut store = Store::default();
        // Three pictures of 144 MB each: only two fit in 320 MB.
        for id in 1..=3 {
            store.put(id, blank([6000, 6000]));
        }
        assert_eq!(store.order, [2, 3]);
        assert!(store.bytes() <= MAX_STORE_BYTES);
    }

    #[cfg(unix)]
    #[test]
    fn only_real_files_in_temporary_folders_are_read() {
        let dir = std::env::temp_dir().join(format!("flint-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let encode = |p: &std::path::Path| base64_encode(p.to_str().unwrap().as_bytes()).into_bytes();
        let file = dir.join("tty-graphics-protocol-1");
        std::fs::write(&file, b"picture").unwrap();
        assert_eq!(read_file(&encode(&file), false).unwrap(), b"picture");
        // A link out of the temporary folder is refused; so is a folder.
        let link = dir.join("tty-graphics-protocol-2");
        std::os::unix::fs::symlink("/etc/hosts", &link).unwrap();
        assert!(read_file(&encode(&link), true).is_err());
        assert!(read_file(&encode(&dir), false).is_err());
        // `t=t` removes the file, but only one named for this protocol.
        let other = dir.join("notes.txt");
        std::fs::write(&other, b"keep").unwrap();
        assert!(read_file(&encode(&other), true).is_err());
        assert!(other.exists());
        read_file(&encode(&file), true).unwrap();
        assert!(!file.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn chunks_stop_growing_at_the_payload_limit() {
        let null = std::fs::File::open("/dev/null").unwrap();
        let store = Arc::new(Mutex::new(Store::default()));
        let mut filter = Filter::new(std::os::fd::AsRawFd::as_raw_fd(&null), store, Arc::default()).unwrap();
        let mut chunk = b"Gi=1,m=1;".to_vec();
        chunk.resize(chunk.len() + MAX_PAYLOAD / 2 + 1, b'A');
        for _ in 0..3 {
            filter.command(&chunk);
        }
        assert!(filter.chunks.as_ref().is_some_and(|(_, data)| data.len() <= MAX_PAYLOAD));
    }

    #[test]
    fn oldest_image_is_evicted_with_its_placements() {
        let mut store = Store::default();
        for id in 1..=(MAX_IMAGES as u32 + 1) {
            store.put(id, blank([1, 1]));
        }
        assert!(!store.images.contains_key(&1));
        assert!(store.images.contains_key(&(MAX_IMAGES as u32 + 1)));
    }

    #[cfg(unix)]
    #[test]
    fn xtversion_is_answered_and_removed_from_the_stream() {
        use std::io::{Read, Write};
        use std::os::fd::FromRawFd;
        let mut fds = [0i32; 2];
        assert_eq!(unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_STREAM, 0, fds.as_mut_ptr()) }, 0);
        // `mine` is Flint's side; `program` is the program's side: what it writes comes out of Flint,
        // and what Flint writes back (replies) arrives at `program`.
        let (mine, mut program) = unsafe { (std::fs::File::from_raw_fd(fds[0]), std::fs::File::from_raw_fd(fds[1])) };
        program.write_all(b"a\x1b[>0qb\x1b[1mc").unwrap();
        // End of the program's output (write side only), so the filter sees end-of-file.
        unsafe { libc::shutdown(fds[1], libc::SHUT_WR) };
        let store = Arc::new(Mutex::new(Store::default()));
        let mut filter = Filter::new(std::os::fd::AsRawFd::as_raw_fd(&mine), store, Arc::default()).unwrap();
        let mut out = Vec::new();
        let mut buf = [0u8; 64];
        loop {
            match filter.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => out.extend_from_slice(&buf[..n]),
            }
        }
        assert_eq!(String::from_utf8_lossy(&out), "ab\x1b[1mc");
        let expected = format!("\x1bP>|ghostty {}\x1b\\", env!("CARGO_PKG_VERSION"));
        let mut reply = vec![0u8; expected.len()];
        program.read_exact(&mut reply).unwrap();
        assert_eq!(String::from_utf8_lossy(&reply), expected);
    }

    #[cfg(unix)]
    #[test]
    fn filter_takes_pictures_out_of_the_stream() {
        use std::io::{Read, Write};
        use std::os::fd::FromRawFd;
        // A pipe stands in for the PTY master: write end = the program's output, read end = Flint.
        let mut fds = [0i32; 2];
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        let (rd, mut wr) = unsafe { (std::fs::File::from_raw_fd(fds[0]), std::fs::File::from_raw_fd(fds[1])) };
        let store = Arc::new(Mutex::new(Store::default()));
        let mut filter = Filter::new(std::os::fd::AsRawFd::as_raw_fd(&rd), store.clone(), Arc::default()).unwrap();
        // 1x1 raw RGBA pixel, sent as one picture that is shown at once (a=T), in the middle of text.
        let pixel = base64_encode(&[255, 0, 0, 255]);
        let seq = format!("before\x1b_Ga=T,f=32,s=1,v=1,i=9;{pixel}\x1b\\after");
        wr.write_all(seq.as_bytes()).unwrap();
        drop(wr);
        let mut out = Vec::new();
        filter.read_to_end(&mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text, "before\x1b]2;flint-img:0\x07after");
        let store = store.lock().unwrap();
        assert!(store.images.contains_key(&9));
        assert_eq!(store.requests.get(&0).map(|r| r.image), Some(9));
    }

    #[cfg(unix)]
    #[test]
    fn the_pointer_is_read_from_the_stream_and_left_in_it() {
        use egui::CursorIcon::{PointingHand, Text};
        let null = std::fs::File::open("/dev/null").unwrap();
        let pointer = Arc::new(Asked::default());
        let mut filter = Filter::new(std::os::fd::AsRawFd::as_raw_fd(&null), Arc::default(), pointer.clone()).unwrap();
        // Each step is one read of the PTY: a sequence may be cut anywhere.
        let steps: [(&[u8], Option<egui::CursorIcon>); 19] = [
            (b"button\x1b]22;poin", None),
            (b"ter\x07", Some(PointingHand)),
            (b"\x1b", Some(PointingHand)),
            (b"]2", Some(PointingHand)),
            (b"2;text\x1b", Some(Text)),
            (b"\\more", Some(Text)),
            (b"\x1b]2;a title\x07\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\", Some(Text)),
            (b"\x1b]22;default\x07", None),
            // The program gives the mouse back, with other modes in the same sequence; then not the mouse.
            (b"\x1b]22;pointer\x1b\\", Some(PointingHand)),
            (b"\x1b[?1006l\x1b[?25l\x1b[1003l\x1b[?1003h", Some(PointingHand)),
            (b"\x1b[?25;10", Some(PointingHand)),
            (b"03l", None),
            // A reset of the terminal, soft and full.
            (b"\x1b]22;pointer\x07\x1b[!p", None),
            (b"\x1b]22;pointer\x07", Some(PointingHand)),
            (b"\x1bc", None),
            // Cut off by another sequence or by a control character, and far too long.
            (b"\x1b]22;pointer\x1b[1m", Some(PointingHand)),
            (b"\x1b]22;te\x18xt\x07", Some(PointingHand)),
            (&[b'x'; 200], Some(PointingHand)),
            (b"\x1b]22;\x07", None),
        ];
        let mut sent = Vec::new();
        for (bytes, expected) in steps {
            filter.feed(bytes);
            sent.extend_from_slice(bytes);
            assert_eq!(pointer.get(), expected, "after {:?}", String::from_utf8_lossy(bytes));
        }
        assert_eq!(String::from_utf8_lossy(&filter.out), String::from_utf8_lossy(&sent));
    }

    fn base64_encode(bytes: &[u8]) -> String {
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
            let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }
}
