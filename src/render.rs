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
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};
use alacritty_terminal::Term;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, Galley, Painter, Pos2, Rect, Stroke, Vec2};

use crate::accents::{self, Letter, Place};
use crate::fonts::{Faces, Style};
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

/// How a pane is painted: its colours, its font, and the colour it is painted on (`paper`).
pub struct Look<'a> {
    pub pal: &'a Palette,
    pub faces: &'a Faces,
    pub paper: Color32,
}

/// Where a line under or through the text goes in a cell: its top and its thickness in points, on whole pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Lines {
    pub thick: f32,
    pub under: f32,
    strike: f32,
}

impl Lines {
    pub fn new(painter: &Painter, font: &FontId, cell: Vec2) -> Lines {
        // egui keeps laid out text, so this is a lookup.
        let letter = painter.layout_no_wrap("M".to_string(), font.clone(), Color32::WHITE);
        let baseline = letter.rows.first().and_then(|r| r.glyphs.first()).map_or(cell.y * 0.78, |g| g.pos.y);
        Lines::at(baseline, font.size, cell.y, painter.ctx().pixels_per_point())
    }

    fn at(baseline: f32, size: f32, height: f32, ppp: f32) -> Lines {
        let px = |points: f32| (points * ppp).round() / ppp;
        let thick = px(height / 20.0).max(1.0 / ppp);
        Lines {
            thick,
            // A little under the letters, and never past the cell: the next row is painted over it.
            under: (px(baseline) + px(height * 0.08).max(1.0 / ppp)).min(px(height) - thick),
            strike: px(baseline - size * 0.3 - thick / 2.0),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Underline {
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

impl Underline {
    fn of(flags: Flags) -> Option<Underline> {
        if !flags.intersects(Flags::ALL_UNDERLINES) {
            return None;
        }
        Some(if flags.contains(Flags::UNDERCURL) {
            Underline::Curly
        } else if flags.contains(Flags::DOUBLE_UNDERLINE) {
            Underline::Double
        } else if flags.contains(Flags::DOTTED_UNDERLINE) {
            Underline::Dotted
        } else if flags.contains(Flags::DASHED_UNDERLINE) {
            Underline::Dashed
        } else {
            Underline::Single
        })
    }
}

/// Cells next to each other with the same line.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Span<T> {
    from: usize,
    to: usize,
    what: T,
}

/// Adds a cell to the last span when it continues it.
fn extend<T: PartialEq>(spans: &mut Vec<Span<T>>, col: usize, width: usize, what: T) {
    match spans.last_mut() {
        Some(last) if last.to == col && last.what == what => last.to += width,
        _ => spans.push(Span { from: col, to: col + width, what }),
    }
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
    /// Text is laid out on the pixels of one screen.
    ppp: u32,
    paper: Color32,
}

#[derive(Default, Clone)]
struct RowPaint {
    /// Backgrounds, relative to the pane's text origin.
    bgs: Vec<(Rect, Color32)>,
    /// Underlines, under the text: bars, and the points of a curly one.
    unders: Vec<(Rect, Color32)>,
    waves: Vec<(Vec<Pos2>, Stroke)>,
    /// Text runs, relative to the pane's text origin.
    texts: Vec<(Pos2, Arc<Galley>)>,
    /// Lines through the text, over it.
    strikes: Vec<(Rect, Color32)>,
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
pub fn draw_pane(painter: &Painter, pane: &mut Pane, origin: Pos2, look: &Look, show_cursor: bool) {
    let (pal, font, cell) = (look.pal, look.faces.regular(), look.faces.cell);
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
        ppp: painter.ctx().pixels_per_point().to_bits(),
        paper: look.paper,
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
                cache.rows[r] = build_row(painter, &term, r, offset, cols, look, selection.as_ref());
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
        paint_bars(painter, &row.unders, origin);
        for (pts, stroke) in &row.waves {
            painter.add(egui::Shape::line(pts.iter().map(|p| *p + origin.to_vec2()).collect(), *stroke));
        }
        for (pos, galley) in &row.texts {
            painter.galley(origin + pos.to_vec2(), galley.clone(), pal.text);
        }
        paint_bars(painter, &row.strikes, origin);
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

/// Paints the lines of a row as plain quads: egui makes a soft line of a rectangle this thin, and nothing at all of
/// one as small as a dot on a 1x screen.
fn paint_bars(painter: &Painter, bars: &[(Rect, Color32)], origin: Pos2) {
    if bars.is_empty() {
        return;
    }
    let mut mesh = egui::Mesh::default();
    for (rect, color) in bars {
        mesh.add_colored_rect(rect.translate(origin.to_vec2()), *color);
    }
    painter.add(mesh);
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
        if let Some(accents) = zero_width(c) {
            accents.hash(&mut hasher);
        }
        pal.resolve(c.fg).hash(&mut hasher);
        pal.resolve(c.bg).hash(&mut hasher);
        c.flags.bits().hash(&mut hasher);
        if c.flags.intersects(Flags::ALL_UNDERLINES) {
            c.underline_color().map(|color| pal.resolve(color)).hash(&mut hasher);
        }
        selection.is_some_and(|s| s.contains(point)).hash(&mut hasher);
    }
    hasher.finish()
}

/// The characters without a width of their own in a cell, if it has any. Hardly any cell does.
#[inline]
fn zero_width(cell: &Cell) -> Option<&[char]> {
    cell.zerowidth().filter(|all| !all.is_empty())
}

/// Cells next to each other that are laid out as one piece of text.
struct Run {
    from: usize,
    cells: usize,
    text: String,
    fg: Color32,
    style: Style,
}

/// Lay out one viewport row: backgrounds per cell, text per run of same-style cells, lines per span.
fn build_row(
    painter: &Painter,
    term: &Term<Listener>,
    row: usize,
    offset: usize,
    cols: usize,
    look: &Look,
    selection: Option<&SelectionRange>,
) -> RowPaint {
    let (pal, cell) = (look.pal, look.faces.cell);
    let mut out = RowPaint::default();
    let mut unders: Vec<Span<(Underline, Color32)>> = Vec::new();
    let mut strikes: Vec<Span<Color32>> = Vec::new();
    let line = Line(row as i32 - offset as i32);
    let grid = term.grid();
    let top_left = |col: usize| Pos2::new(col as f32 * cell.x, row as f32 * cell.y);

    let mut run: Option<Run> = None;
    let flush = |run: &mut Option<Run>, out: &mut RowPaint| {
        if let Some(run) = run.take() {
            let galley = painter.layout_no_wrap(run.text, look.faces.get(run.style).clone(), run.fg);
            out.texts.push((top_left(run.from), galley));
        }
    };

    // The last character that was seen to fill a cell: a line across the screen is asked about once.
    let mut filling: Option<(char, Style)> = None;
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
        if c.flags.contains(Flags::DIM) {
            fg = crate::theme::faint(fg, bg.unwrap_or(look.paper));
        }
        if selection.is_some_and(|s| s.contains(point)) {
            bg = Some(pal.selection);
        }
        if let Some(bg) = bg {
            out.bgs.push((cell_rect(Pos2::ZERO, row, col, width, cell), bg));
        }

        // Hidden text keeps its place and its background; copying it still works.
        if c.flags.contains(Flags::HIDDEN) {
            flush(&mut run, &mut out);
            continue;
        }
        // A placeholder's underline colour is a number, not a line (see `kitty`).
        if c.c != crate::kitty::PLACEHOLDER {
            if let Some(kind) = Underline::of(c.flags) {
                let color = c.underline_color().map_or(fg, |color| pal.resolve(color));
                extend(&mut unders, col, width, (kind, color));
            }
            if c.flags.contains(Flags::STRIKEOUT) {
                extend(&mut strikes, col, width, fg);
            }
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
        let style = Style::of(c.flags.contains(Flags::BOLD), c.flags.contains(Flags::ITALIC));
        if !run.as_ref().is_some_and(|r| r.fg == fg && r.style == style && r.from + r.cells == col) {
            flush(&mut run, &mut out);
            run = Some(Run { from: col, cells: 0, text: String::new(), fg, style });
        }
        let mut ends = wide;
        if let Some(run) = run.as_mut() {
            let font = look.faces.get(style);
            let mut shown = c.c;
            if let Some(all) = zero_width(c) {
                let letter = accents::letter(c.c, all, |c| painter.fonts_mut(|f| f.has_glyph(font, c)));
                let before = (col - run.from) as f32 * cell.x;
                let marks = draw_marks(painter, font, fg, &letter, before, (cell.x, width));
                out.texts.extend(marks.into_iter().map(|(down, galley)| (top_left(run.from) + Vec2::new(0.0, down), galley)));
                shown = letter.c;
            }
            run.text.push(shown);
            run.cells += width;
            // A letter from another font may be wider or narrower than a cell: what follows starts in its own column again.
            if !shown.is_ascii() && filling != Some((shown, style)) {
                let fills = painter.fonts_mut(|f| (f.glyph_width(font, shown) - cell.x).abs() < 0.01 * cell.x);
                filling = fills.then_some((shown, style));
                ends |= !fills;
            }
        }
        if ends {
            flush(&mut run, &mut out);
        }
    }
    flush(&mut run, &mut out);

    if !unders.is_empty() || !strikes.is_empty() {
        let lines = Lines::new(painter, look.faces.regular(), cell);
        let at = top_left(0);
        for span in unders {
            let (kind, color) = span.what;
            let (x0, x1) = (span.from as f32 * cell.x, span.to as f32 * cell.x);
            if kind == Underline::Curly {
                let points = wave(x0, x1, cell, lines);
                out.waves.push((points.into_iter().map(|p| p + at.to_vec2()).collect(), Stroke::new(lines.thick, color)));
            } else {
                out.unders.extend(bars(kind, x0, x1, cell, lines).into_iter().map(|r| (r.translate(at.to_vec2()), color)));
            }
        }
        for span in strikes {
            let rect = Rect::from_min_max(
                Pos2::new(span.from as f32 * cell.x, lines.strike),
                Pos2::new(span.to as f32 * cell.x, lines.strike + lines.thick),
            );
            out.strikes.push((rect.translate(at.to_vec2()), span.what));
        }
    }
    out
}

/// The marks over a letter that is no single character, such as an x with an acute: each one is a text of its own, with
/// how far down it goes. They are laid out like the letter, `before` points into its run, so they sit on the same pixels.
fn draw_marks(painter: &Painter, font: &FontId, fg: Color32, letter: &Letter, before: f32, (cell, width): (f32, usize)) -> Vec<(f32, Arc<Galley>)> {
    let set = |c: char, before: f32| {
        let mut job = LayoutJob::default();
        job.append(&c.to_string(), before, TextFormat::simple(font.clone(), fg));
        painter.layout_job(job)
    };
    // What a character covers, from where its cell starts.
    let ink = |c: char| {
        let galley = set(c, 0.0);
        let glyph = galley.rows.first()?.glyphs.first()?;
        let ink = Rect::from_min_size(Pos2::new(0.0, glyph.pos.y) + glyph.uv_rect.offset, glyph.uv_rect.size);
        (!glyph.uv_rect.is_nothing()).then_some(ink)
    };
    if letter.marks.is_empty() {
        return Vec::new();
    }
    let (Some(plain), Some(mut taken)) = (ink('o'), ink(letter.c)) else { return Vec::new() };
    let mut out = Vec::new();
    for mark in letter.marks.iter().filter(|m| painter.fonts_mut(|f| f.has_glyph(font, **m))) {
        let Some(ink) = ink(*mark) else { continue };
        // A mark starts at the left edge of its letter, in its middle or at its right edge, as the font's makers like.
        // It is meant to end up about in the middle.
        let halves = ((0.5 - ink.center().x / cell) * 2.0).round();
        let start = ((width as f32 - 1.0) + halves) * cell / 2.0;
        let down = down_by(accents::place(*mark), plain, taken);
        taken = taken.union(ink.translate(Vec2::new(0.0, down)));
        out.push((down, set(*mark, before + start)));
    }
    out
}

/// How far down a mark goes. Fonts draw it for a letter like o (`plain`): over a tall letter, or over another mark, it
/// goes up, and under a letter with a tail down.
fn down_by(place: Place, plain: Rect, taken: Rect) -> f32 {
    match place {
        Place::Above => (taken.top() - plain.top()).min(0.0),
        Place::Below => (taken.bottom() - plain.bottom()).max(0.0),
        Place::Through => 0.0,
    }
}

/// The bars of a straight underline from `x0` to `x1`, relative to the row's top left.
fn bars(kind: Underline, x0: f32, x1: f32, cell: Vec2, lines: Lines) -> Vec<Rect> {
    let bar = |from: f32, to: f32, top: f32| Rect::from_min_max(Pos2::new(from, top), Pos2::new(to, top + lines.thick));
    // Dots and dashes are counted from the row's start, so they go on evenly from one span to the next.
    let repeated = |pitch: f32, length: f32| {
        let first = (x0 / pitch).round() as usize;
        (first..).map(|i| i as f32 * pitch).take_while(|x| *x < x1 - 0.01).map(|x| bar(x, (x + length).min(x1), lines.under)).collect()
    };
    match kind {
        Underline::Double => {
            let second = (lines.under + 2.0 * lines.thick).min(cell.y - lines.thick);
            vec![bar(x0, x1, second - 2.0 * lines.thick), bar(x0, x1, second)]
        }
        Underline::Dotted => repeated(2.0 * lines.thick, lines.thick),
        Underline::Dashed => repeated(cell.x, cell.x * 0.6),
        _ => vec![bar(x0, x1, lines.under)],
    }
}

/// The points of a curly underline from `x0` to `x1`: one wave per cell, between the letters and the cell's bottom.
fn wave(x0: f32, x1: f32, cell: Vec2, lines: Lines) -> Vec<Pos2> {
    const STEPS: usize = 8;
    let height = (cell.y - lines.under).min(4.0 * lines.thick);
    let middle = cell.y - height / 2.0;
    let swing = ((height - lines.thick) / 2.0).max(lines.thick / 2.0);
    let steps = ((x1 - x0) / cell.x * STEPS as f32).round() as usize;
    (0..=steps)
        .map(|i| {
            let x = x0 + i as f32 * cell.x / STEPS as f32;
            Pos2::new(x, middle - swing * (x / cell.x * std::f32::consts::TAU).sin())
        })
        .collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 13 pt text in a 7.8 by 17 pt cell, on a 1x and on a 2x screen.
    const CELL: Vec2 = Vec2::new(7.8, 17.0);

    #[test]
    fn lines_sit_on_whole_pixels_inside_the_cell() {
        assert_eq!(Lines::at(13.0, 13.0, 17.0, 1.0), Lines { thick: 1.0, under: 14.0, strike: 9.0 });
        assert_eq!(Lines::at(13.0, 13.0, 17.0, 2.0), Lines { thick: 1.0, under: 14.5, strike: 8.5 });
        for (size, ppp) in [(6.0, 1.0), (8.0, 1.0), (13.0, 1.5), (24.0, 2.0), (40.0, 1.0)] {
            let (baseline, height) = ((size * 1.02_f32).round(), (size * 1.32_f32).round());
            let lines = Lines::at(baseline, size, height, ppp);
            for edge in [lines.thick, lines.under, lines.strike] {
                assert!(((edge * ppp).round() - edge * ppp).abs() < 0.001, "{edge} at {ppp}x");
            }
            let all = [Underline::Single, Underline::Double, Underline::Dotted, Underline::Dashed];
            for bar in all.iter().flat_map(|kind| bars(*kind, 0.0, 3.0 * CELL.x, Vec2::new(CELL.x, height), lines)) {
                assert!(bar.top() > lines.strike && bar.bottom() <= height + 0.001, "{bar:?} of {height} at size {size}");
            }
        }
    }

    #[test]
    fn a_double_line_is_two_and_dots_go_on_from_span_to_span() {
        let lines = Lines::at(13.0, 13.0, 17.0, 1.0);
        let tops: Vec<f32> = bars(Underline::Double, 0.0, 20.0, CELL, lines).iter().map(|r| r.top()).collect();
        assert_eq!(tops, [14.0, 16.0]);
        // Two words in different colours, side by side: the same dots as one span.
        let dots = |from: f32, to: f32| bars(Underline::Dotted, from, to, CELL, lines).iter().map(|r| r.left()).collect::<Vec<_>>();
        assert_eq!([dots(0.0, 2.0 * CELL.x), dots(2.0 * CELL.x, 5.0 * CELL.x)].concat(), dots(0.0, 5.0 * CELL.x));
    }

    #[test]
    fn a_wave_stays_between_the_letters_and_the_next_row() {
        for ppp in [1.0, 2.0] {
            let lines = Lines::at(13.0, 13.0, 17.0, ppp);
            let points = wave(CELL.x, 4.0 * CELL.x, CELL, lines);
            assert_eq!((points[0].x, points.last().unwrap().x), (CELL.x, 4.0 * CELL.x));
            let half = lines.thick / 2.0;
            assert!(points.iter().all(|p| p.y - half >= 13.0 - 0.001 && p.y + half <= CELL.y + 0.001), "{points:?}");
        }
    }

    /// Lines of a terminal as `build_row` lays them out, in Flint's fonts on a 2x screen, with the font's cell.
    fn painted(input: &str) -> (Vec<RowPaint>, Vec<u64>, Vec2, String) {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::fonts::definitions("", None));
        ctx.set_pixels_per_point(2.0);
        let (tx, _rx) = std::sync::mpsc::channel();
        let listener = Listener { id: 1, tx, ctx: ctx.clone(), visible: Arc::new(true.into()) };
        let (cols, rows) = (40, input.lines().count());
        let mut term = Term::new(Default::default(), &crate::pane::Dims { cols, rows }, listener);
        let mut parser: alacritty_terminal::vte::ansi::Processor = Default::default();
        parser.advance(&mut term, input.replace('\n', "\r\n").as_bytes());
        let text = term.bounds_to_string(Point::new(Line(0), Column(0)), Point::new(Line(rows as i32 - 1), Column(cols - 1)));
        let pal = crate::theme::Palette::new(true);
        let mut out = None;
        // The fonts and the scale are in use from the second frame.
        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                let painter = ctx.debug_painter();
                let faces = Faces::new(ctx, 13.0);
                let look = Look { pal: &pal, faces: &faces, paper: pal.term_bg() };
                let painted = (0..rows).map(|row| build_row(&painter, &term, row, 0, cols, &look, None)).collect();
                let sigs = (0..rows).map(|row| row_signature(&term, row, 0, cols, &pal, None)).collect();
                out = Some((painted, sigs, faces.cell));
            });
        }
        let (painted, sigs, cell) = out.unwrap();
        (painted, sigs, cell, text)
    }

    /// Where each glyph of a row is inked, without the height of the rows above it.
    fn inked(paint: &RowPaint, row: usize, cell: Vec2) -> Vec<(char, Rect)> {
        let glyphs = paint.texts.iter().flat_map(|(pos, galley)| {
            let at = pos.to_vec2() - Vec2::new(0.0, row as f32 * cell.y);
            galley.rows[0].glyphs.iter().map(move |g| (g.chr, Rect::from_min_size(g.pos + at + g.uv_rect.offset, g.uv_rect.size)))
        });
        glyphs.collect()
    }

    #[test]
    fn a_letter_and_its_accents_are_drawn_as_the_letter() {
        // The same name, its accents apart and together, in each style and with a line, faint and inverse.
        let (apart, whole) = ("Tie\u{302}\u{301}ng Vie\u{323}\u{302}t u\u{31b}\u{303}", "Ti\u{1ebf}ng Vi\u{1ec7}t \u{1eef}");
        for sgr in ["0", "1", "3", "1;3", "2", "4", "7", "9;31"] {
            let (rows, sigs, cell, text) = painted(&format!("\x1b[{sgr}m{apart}|\x1b[0m\n\x1b[{sgr}m{whole}|\x1b[0m"));
            assert_eq!(inked(&rows[0], 0, cell), inked(&rows[1], 1, cell), "SGR {sgr}");
            assert_eq!(rows[0].bgs.len(), rows[1].bgs.len());
            assert_ne!(sigs[0], sigs[1]);
            // What is copied is what was printed.
            assert_eq!(text.lines().map(str::trim_end).collect::<Vec<_>>(), [format!("{apart}|"), format!("{whole}|")]);
        }
    }

    #[test]
    fn a_row_is_laid_out_again_when_an_accent_arrives() {
        let (_, sigs, ..) = painted("e\ne\u{301}\nx\u{200d}\nx");
        assert_ne!(sigs[0], sigs[1]);
    }

    #[test]
    fn a_mark_without_a_letter_of_its_own_is_over_its_letter() {
        for sgr in ["0", "1", "3", "1;3"] {
            let (rows, _, cell, _) = painted(&format!("\x1b[{sgr}mabx\u{301}X\u{301}x\u{302}\u{301}g\u{325}c"));
            let all = inked(&rows[0], 0, cell);
            let (letters, marks): (Vec<_>, Vec<_>) = all.into_iter().partition(|(c, _)| c.is_ascii());
            assert_eq!(letters.iter().map(|(c, _)| *c).collect::<String>(), "abxXxgc");
            assert_eq!(marks.iter().map(|(c, _)| *c).collect::<String>(), "\u{301}\u{301}\u{302}\u{301}\u{325}");
            let middle = |col: usize| (col as f32 + 0.5) * cell.x;
            for ((mark, ink), col) in marks.iter().zip([2, 3, 4, 4, 5]) {
                let letter = letters[col].1;
                assert!((ink.center().x - middle(col)).abs() < 0.25 * cell.x, "{mark:?} at {ink:?} in column {col}, SGR {sgr}");
                let apart = if *mark == '\u{325}' { ink.top() >= letter.bottom() } else { ink.bottom() <= letter.top() };
                assert!(apart, "{mark:?} at {ink:?} over {letter:?}, SGR {sgr}");
            }
            assert!(marks[3].1.bottom() <= marks[2].1.top(), "one mark over the other");
        }
    }

    #[test]
    fn a_letter_of_another_width_moves_nothing_after_it() {
        // An I with a caron (pinyin): not in JetBrains Mono, and less than half as wide in the font it comes from.
        let (rows, _, cell, _) = painted("I\u{30c}I\u{30c}b\n\u{1cf}\u{1cf}b\n--b");
        let last = |row: usize| *inked(&rows[row], row, cell).last().unwrap();
        for (c, ink) in [last(0), last(1)] {
            assert!(c == 'b' && (ink.left() - last(2).1.left()).abs() < 0.25, "{ink:?} and not {:?}", last(2).1);
        }
    }

    #[test]
    fn what_is_not_a_mark_leaves_the_row_as_it_is() {
        let (rows, _, cell, _) = painted("a\u{200d}b\u{fe0f}c\u{20e3}d\nabcd");
        assert_eq!(inked(&rows[0], 0, cell), inked(&rows[1], 1, cell));
    }

    #[test]
    fn cells_with_the_same_line_are_one_span() {
        let mut spans = Vec::new();
        for (col, width, what) in [(2, 1, 'a'), (3, 2, 'a'), (5, 1, 'b'), (7, 1, 'b')] {
            extend(&mut spans, col, width, what);
        }
        let found: Vec<(usize, usize, char)> = spans.iter().map(|s| (s.from, s.to, s.what)).collect();
        assert_eq!(found, [(2, 5, 'a'), (5, 6, 'b'), (7, 8, 'b')]);
    }

    #[test]
    fn the_kind_of_underline_is_read_from_the_cell() {
        assert_eq!(Underline::of(Flags::BOLD | Flags::STRIKEOUT), None);
        assert_eq!(Underline::of(Flags::UNDERLINE | Flags::BOLD), Some(Underline::Single));
        assert_eq!(Underline::of(Flags::DOUBLE_UNDERLINE), Some(Underline::Double));
        assert_eq!(Underline::of(Flags::UNDERCURL), Some(Underline::Curly));
        assert_eq!(Underline::of(Flags::DOTTED_UNDERLINE), Some(Underline::Dotted));
        assert_eq!(Underline::of(Flags::DASHED_UNDERLINE), Some(Underline::Dashed));
    }
}
