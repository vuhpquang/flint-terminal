//! Painting a terminal grid. Text is drawn in runs of same-style cells, positioned on the grid.

use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, Vec2};

use crate::pane::Pane;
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

#[derive(PartialEq, Clone, Copy)]
struct Style {
    fg: Color32,
}

struct Run {
    row: usize,
    col: usize,
    cells: usize,
    text: String,
    style: Style,
}

pub fn draw_pane(
    painter: &Painter,
    pane: &Pane,
    rect: Rect,
    focused: bool,
    pal: &Palette,
    font: &FontId,
    cell: Vec2,
) {
    painter.rect_filled(rect, 0.0, pal.term_bg());
    let term = pane.term.lock();
    let content = term.renderable_content();
    let offset = content.display_offset as i32;
    let origin = rect.min;
    let cell_rect = |row: usize, col: usize, width: usize| {
        Rect::from_min_size(
            origin + Vec2::new(col as f32 * cell.x, row as f32 * cell.y),
            Vec2::new(cell.x * width as f32, cell.y),
        )
    };

    let mut run: Option<Run> = None;
    let flush = |run: &mut Option<Run>| {
        if let Some(r) = run.take() {
            let pos = origin + Vec2::new(r.col as f32 * cell.x, r.row as f32 * cell.y);
            let galley = painter.layout_no_wrap(r.text, font.clone(), r.style.fg);
            painter.galley(pos, galley, r.style.fg);
        }
    };

    for indexed in content.display_iter {
        let row = (indexed.point.line.0 + offset) as usize;
        let col = indexed.point.column.0;
        let c = indexed.cell;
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
        let selected = content.selection.is_some_and(|s| s.contains(indexed.point));
        if selected {
            bg = Some(pal.selection);
        }
        if let Some(bg) = bg {
            painter.rect_filled(cell_rect(row, col, width), 0.0, bg);
        }

        let blank = c.c == ' ' || c.c == '\0';
        if blank {
            flush(&mut run);
            continue;
        }
        let style = Style { fg };
        let continues = run
            .as_ref()
            .is_some_and(|r| r.row == row && r.col + r.cells == col && r.style == style);
        if !continues {
            flush(&mut run);
            run = Some(Run { row, col, cells: 0, text: String::new(), style });
        }
        if let Some(r) = run.as_mut() {
            r.text.push(c.c);
            r.cells += width;
        }
        if wide {
            flush(&mut run);
        }
    }
    flush(&mut run);

    // Cursor
    if focused && content.cursor.shape != CursorShape::Hidden {
        let p = content.cursor.point;
        let row = (p.line.0 + offset) as usize;
        let col = p.column.0;
        let r = cell_rect(row, col, 1);
        match content.cursor.shape {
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

    drop(term);

    if pane.exited {
        painter.text(
            rect.left_bottom() + Vec2::new(12.0, -10.0),
            Align2::LEFT_BOTTOM,
            "Process ended. ⌘W closes this pane.",
            FontId::proportional(12.0),
            pal.muted,
        );
    }
}

/// Divider lines between panes.
pub fn draw_dividers(painter: &Painter, rects: &[Rect], pal: &Palette) {
    for r in rects {
        painter.rect_filled(*r, 0.0, pal.border);
    }
}

pub fn focus_ring(painter: &Painter, rect: Rect, pal: &Palette) {
    painter.rect_stroke(rect.shrink(0.5), 0.0, Stroke::new(1.0_f32, pal.accent), egui::StrokeKind::Inside);
}

/// Grid point under a screen position.
pub fn grid_point(pos: Pos2, rect: Rect, cell: Vec2, cols: usize, rows: usize, display_offset: usize) -> Point {
    let col = ((pos.x - rect.left()) / cell.x).floor().clamp(0.0, (cols - 1) as f32) as usize;
    let row = ((pos.y - rect.top()) / cell.y).floor().clamp(0.0, (rows - 1) as f32) as i32;
    Point::new(Line(row - display_offset as i32), Column(col))
}
