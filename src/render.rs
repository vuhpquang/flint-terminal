//! Painting a terminal grid.
//!
//! Each row is laid out once and kept in a `PaintCache`. Only rows that alacritty reports as
//! damaged are laid out again, so an idle pane costs a few draw calls, and a busy one costs
//! the rows that changed.

use std::sync::Arc;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::selection::SelectionRange;
use alacritty_terminal::term::TermDamage;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};
use alacritty_terminal::Term;
use egui::{Color32, FontId, Galley, Painter, Pos2, Rect, Stroke, Vec2};

use crate::pane::{Listener, Pane};
use crate::theme::Palette;

/// Cell size in points for a monospace font of this size.
pub fn cell_size(ctx: &egui::Context, font: &FontId) -> Vec2 {
    ctx.fonts_mut(|f| {
        let w = f.glyph_width(font, 'M');
        let h = f.row_height(font);
        Vec2::new(w.max(1.0), h.max(1.0))
    })
}

/// Grid size (cols, rows) that fits a rectangle.
pub fn grid_fit(rect: Rect, cell: Vec2) -> (usize, usize) {
    let cols = (rect.width() / cell.x).floor().max(2.0) as usize;
    let rows = (rect.height() / cell.y).floor().max(1.0) as usize;
    (cols, rows)
}

/// What a cached row depends on besides its own cells. A change here rebuilds every row.
#[derive(PartialEq, Clone, Copy)]
struct Key {
    cols: usize,
    rows: usize,
    offset: usize,
    dark: bool,
    font_px: u32,
    cell: (u32, u32),
}

#[derive(Default, Clone)]
struct RowPaint {
    /// Backgrounds, relative to the pane's text origin.
    bgs: Vec<(Rect, Color32)>,
    /// Text runs, relative to the pane's text origin.
    texts: Vec<(Pos2, Arc<Galley>)>,
    /// Powerline shapes drawn as geometry, so they fill their cell exactly.
    shapes: Vec<(Vec<Pos2>, Color32)>,
}

/// Powerline separators (U+E0B0…E0B7) drawn as shapes, filling the cell edge to edge.
/// Returns the outline, relative to the cell's top-left, in cell units (width `w`, height `h`).
fn powerline_shape(c: char, w: f32, h: f32) -> Option<Vec<Pos2>> {
    let semicircle = |flat_on_left: bool| -> Vec<Pos2> {
        // Half ellipse, flat side on the cell's left (or right), bulging the other way.
        let (cx, rx) = if flat_on_left { (0.0, w) } else { (w, w) };
        let steps = 24;
        let mut pts = Vec::with_capacity(steps + 2);
        for k in 0..=steps {
            let t = std::f32::consts::PI * (k as f32 / steps as f32 - 0.5);
            let x = cx + if flat_on_left { rx * t.cos() } else { -rx * t.cos() };
            pts.push(Pos2::new(x, h / 2.0 + (h / 2.0) * t.sin()));
        }
        pts
    };
    Some(match c {
        '\u{e0b0}' => vec![Pos2::new(0.0, 0.0), Pos2::new(w, h / 2.0), Pos2::new(0.0, h)],
        '\u{e0b2}' => vec![Pos2::new(w, 0.0), Pos2::new(0.0, h / 2.0), Pos2::new(w, h)],
        '\u{e0b4}' => semicircle(true),
        '\u{e0b6}' => semicircle(false),
        _ => return None,
    })
}

#[derive(Default)]
pub struct PaintCache {
    key: Option<Key>,
    rows: Vec<RowPaint>,
    /// Hash of each row's cells as it was last laid out; an unchanged row is not laid out again.
    sigs: Vec<u64>,
    dirty: Vec<bool>,
    /// Set when something changed that alacritty does not report as damage (a selection drag).
    pub invalidate: bool,
}

/// Paint one pane's text grid. `origin` is the top-left of the text area.
/// `show_cursor` is false for panes that are not focused, and during the off phase of the blink.
pub fn draw_pane(painter: &Painter, pane: &mut Pane, origin: Pos2, pal: &Palette, font: &FontId, cell: Vec2, show_cursor: bool) {
    let (cols, rows) = (pane.cols, pane.rows);
    let mut term = pane.term.lock();
    let offset = term.grid().display_offset();
    let key = Key {
        cols,
        rows,
        offset,
        dark: pal.dark,
        font_px: font.size.to_bits(),
        cell: (cell.x.to_bits(), cell.y.to_bits()),
    };

    let cache = &mut pane.paint;
    if cache.key != Some(key) || cache.invalidate || cache.rows.len() != rows {
        cache.key = Some(key);
        cache.invalidate = false;
        cache.rows = vec![RowPaint::default(); rows];
        cache.sigs = vec![u64::MAX; rows];
        cache.dirty = vec![true; rows];
    }
    let damaged: Vec<usize> = match term.damage() {
        TermDamage::Full => (0..rows).collect(),
        TermDamage::Partial(lines) => lines.map(|d| d.line).collect(),
    };
    term.reset_damage();
    for r in damaged {
        if r < rows {
            cache.dirty[r] = true;
        }
    }

    let selection = term.selection.as_ref().and_then(|s| s.to_range(&term));
    for r in 0..rows {
        if cache.dirty[r] {
            cache.dirty[r] = false;
            let sig = row_signature(&term, r, offset, cols, pal, selection.as_ref());
            if sig != cache.sigs[r] {
                cache.sigs[r] = sig;
                cache.rows[r] = build_row(painter, &term, r, offset, cols, pal, font, cell, selection.as_ref());
            }
        }
    }

    // The cursor is drawn every frame: it moves without damaging the row it leaves.
    let cursor = term.renderable_content().cursor;
    // Absolute line of screen row 0, the same convention as `Pane::prompts`.
    let top = term.grid().history_size() - offset;
    // A picture may be larger than the pane: it must not cover the pane next to it.
    let pane_rect = egui::Rect::from_min_size(origin, Vec2::new(cols as f32 * cell.x, rows as f32 * cell.y));
    let pictures = painter.with_clip_rect(painter.clip_rect().intersect(pane_rect));
    crate::kitty::draw_placeholders(&pictures, &term, &pane.images, cols, rows, offset, origin, cell);
    drop(term);

    for row in &cache.rows {
        for (rect, color) in &row.bgs {
            painter.rect_filled(rect.translate(origin.to_vec2()), 0.0, *color);
        }
        for (pos, galley) in &row.texts {
            painter.galley(origin + pos.to_vec2(), galley.clone(), pal.text);
        }
        for (pts, color) in &row.shapes {
            painter.add(egui::Shape::convex_polygon(pts.iter().map(|p| *p + origin.to_vec2()).collect(), *color, Stroke::NONE));
        }
    }
    // Pictures sent with the kitty graphics protocol cover the text under them.
    crate::kitty::draw(&pictures, &pane.images, top, rows, origin, cell);

    if show_cursor && cursor.shape != CursorShape::Hidden {
        let row = cursor.point.line.0 + offset as i32;
        if row >= 0 && (row as usize) < rows {
            let r = cell_rect(origin, row as usize, cursor.point.column.0, 1, cell);
            match cursor.shape {
                CursorShape::Beam => painter.rect_filled(
                    Rect::from_min_size(r.min, Vec2::new(2.0, r.height())),
                    0.0,
                    pal.accent,
                ),
                CursorShape::Underline => painter.rect_filled(
                    Rect::from_min_size(Pos2::new(r.min.x, r.max.y - 2.0), Vec2::new(r.width(), 2.0)),
                    0.0,
                    pal.accent,
                ),
                _ => painter.rect_filled(r, 0.0, pal.accent.gamma_multiply(0.75)),
            };
        }
    }
}

/// Rectangle of one cell, in screen space.
fn cell_rect(origin: Pos2, row: usize, col: usize, width: usize, cell: Vec2) -> Rect {
    Rect::from_min_size(
        origin + Vec2::new(col as f32 * cell.x, row as f32 * cell.y),
        Vec2::new(cell.x * width as f32, cell.y),
    )
}

/// A hash of what a row looks like: its characters, colours, styles and selection. Two rows with
/// the same signature lay out to the same text, so the second one is not laid out again.
fn row_signature(term: &Term<Listener>, row: usize, offset: usize, cols: usize, pal: &Palette, selection: Option<&SelectionRange>) -> u64 {
    use std::hash::{Hash, Hasher};
    let line = Line(row as i32 - offset as i32);
    let grid = term.grid();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for col in 0..cols {
        let point = Point::new(line, Column(col));
        let c = &grid[point];
        c.c.hash(&mut hasher);
        pal.resolve(c.fg).hash(&mut hasher);
        pal.resolve(c.bg).hash(&mut hasher);
        c.flags.bits().hash(&mut hasher);
        selection.is_some_and(|s| s.contains(point)).hash(&mut hasher);
    }
    hasher.finish()
}

/// Lay out one viewport row: backgrounds per cell, text per run of same-coloured cells.
#[allow(clippy::too_many_arguments)]
fn build_row(
    painter: &Painter,
    term: &Term<Listener>,
    row: usize,
    offset: usize,
    cols: usize,
    pal: &Palette,
    font: &FontId,
    cell: Vec2,
    selection: Option<&SelectionRange>,
) -> RowPaint {
    let mut out = RowPaint::default();
    let line = Line(row as i32 - offset as i32);
    let grid = term.grid();
    let top_left = |col: usize| Pos2::new(col as f32 * cell.x, row as f32 * cell.y);

    // A run: start column, text, colour, and how many cells it covers.
    let mut run: Option<(usize, String, Color32, usize)> = None;
    let flush = |run: &mut Option<(usize, String, Color32, usize)>, out: &mut RowPaint| {
        if let Some((col, text, fg, _)) = run.take() {
            let galley = painter.layout_no_wrap(text, font.clone(), fg);
            out.texts.push((top_left(col), galley));
        }
    };

    for col in 0..cols {
        let point = Point::new(line, Column(col));
        let c = &grid[point];
        if c.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        let wide = c.flags.contains(Flags::WIDE_CHAR);
        let width = if wide { 2 } else { 1 };

        let mut fg = pal.resolve(c.fg);
        let mut bg = match c.bg {
            Color::Named(NamedColor::Background) => None,
            other => Some(pal.resolve(other)),
        };
        if c.flags.contains(Flags::INVERSE) {
            let new_bg = Some(fg);
            fg = bg.unwrap_or(pal.term_bg());
            bg = new_bg;
        }
        if selection.is_some_and(|s| s.contains(point)) {
            bg = Some(pal.selection);
        }
        if let Some(bg) = bg {
            out.bgs.push((cell_rect(Pos2::ZERO, row, col, width, cell), bg));
        }

        if let Some(outline) = powerline_shape(c.c, cell.x * width as f32, cell.y) {
            flush(&mut run, &mut out);
            let origin = top_left(col);
            let pts = outline.into_iter().map(|p| origin + p.to_vec2()).collect();
            out.shapes.push((pts, fg));
            continue;
        }
        // A Unicode placeholder picture's cell is drawn as a picture, not as a glyph (see `kitty`).
        if c.c == ' ' || c.c == '\0' || c.c == crate::kitty::PLACEHOLDER {
            flush(&mut run, &mut out);
            continue;
        }
        let continues = run
            .as_ref()
            .is_some_and(|(start, _, color, n)| *color == fg && start + n == col);
        if !continues {
            flush(&mut run, &mut out);
            run = Some((col, String::new(), fg, 0));
        }
        if let Some((_, text, _, n)) = run.as_mut() {
            text.push(c.c);
            *n += width;
        }
        if wide {
            flush(&mut run, &mut out);
        }
    }
    flush(&mut run, &mut out);
    out
}

/// Accent outline around the focused pane.
pub fn focus_ring(painter: &Painter, rect: Rect, radius: f32, pal: &Palette) {
    painter.rect_stroke(rect.shrink(0.5), radius, Stroke::new(1.0_f32, pal.accent), egui::StrokeKind::Inside);
}

/// Grid point under a screen position.
pub fn grid_point(pos: Pos2, origin: Pos2, cell: Vec2, cols: usize, rows: usize, display_offset: usize) -> Point {
    let col = ((pos.x - origin.x) / cell.x).floor().clamp(0.0, (cols - 1) as f32) as usize;
    let row = ((pos.y - origin.y) / cell.y).floor().clamp(0.0, (rows - 1) as f32) as i32;
    Point::new(Line(row - display_offset as i32), Column(col))
}
