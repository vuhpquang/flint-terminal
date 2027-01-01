//! Flint's own controls, painted from the palette. egui's defaults are not used for Settings or menus.

use egui::{Align, Color32, FontId, Pos2, Rect, Response, RichText, Sense, Stroke, Ui, Vec2};

use crate::theme::Palette;

/// A rounded group of rows, like a settings card.
pub fn card(ui: &mut Ui, pal: &Palette, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(pal.card)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(12.0)
        .inner_margin(egui::Margin::symmetric(0, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

/// A thin divider inside a card.
pub fn divider(ui: &mut Ui, pal: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(Rect::from_min_size(Pos2::new(rect.left() + 14.0, rect.top()), Vec2::new(rect.width() - 14.0, 1.0)), 0.0, pal.border);
}

/// One row: the label on the left, the control on the right. `info` is the one sentence the label cannot say
/// alone; it sits behind a small (i), never under the label.
pub fn row(ui: &mut Ui, pal: &Palette, label: &str, info: Option<&str>, control: impl FnOnce(&mut Ui)) {
    row_frame(ui, control, |ui, _| {
        ui.label(RichText::new(label).size(13.0).color(pal.text));
        if let Some(text) = info {
            info_mark(ui, pal, text);
        }
    });
}

/// A row with a second line under the label. Only for data ("Last checked 5 min ago") and for what the user
/// agrees to, never to explain the row.
pub fn row_detail(ui: &mut Ui, pal: &Palette, label: RichText, detail: Option<&str>, control: impl FnOnce(&mut Ui)) {
    row_frame(ui, control, |ui, text_width| {
        ui.vertical(|ui| {
            ui.set_max_width(text_width);
            ui.label(label.size(13.0));
            if let Some(detail) = detail {
                ui.label(RichText::new(detail).size(12.0).color(pal.muted));
            }
        });
    });
}

/// The shape both rows share. `text` also gets the width it may use, which stops short of the control.
fn row_frame(ui: &mut Ui, control: impl FnOnce(&mut Ui), text: impl FnOnce(&mut Ui, f32)) {
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 46.0), egui::Layout::left_to_right(Align::Center), |ui| {
        ui.add_space(14.0);
        let text_width = (ui.available_width() - 240.0).max(120.0);
        text(ui, text_width);
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(14.0);
            control(ui);
        });
    });
}

/// The small (i) after a label. Its sentence shows under the pointer, and while the mark has keyboard focus.
fn info_mark(ui: &mut Ui, pal: &Palette, text: &str) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
    let color = if resp.hovered() || resp.has_focus() { pal.text } else { pal.muted };
    ui.painter().circle_stroke(rect.center(), 6.5, Stroke::new(1.0_f32, color));
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "i", FontId::proportional(10.0), color);
    if resp.has_focus() {
        resp.show_tooltip_text(text);
    } else {
        resp.on_hover_text(text);
    }
}

/// A row of widgets in the middle of the width. egui lays a row out from the left, so the width the row had in
/// the last frame says where it starts; the first frame only measures and shows nothing.
pub fn centered_row(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    let id = ui.id().with(id);
    let known: Option<f32> = ui.data(|d| d.get_temp(id));
    let full = ui.available_width();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(((full - known.unwrap_or(0.0)) / 2.0).max(0.0));
        let width = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if known.is_none() {
                    ui.set_invisible();
                }
                add(ui);
            })
            .response
            .rect
            .width();
        if known.is_none_or(|k| (k - width).abs() > 0.5) {
            ui.data_mut(|d| d.insert_temp(id, width));
            ui.ctx().request_repaint();
        }
    });
}

/// A text that opens something in the browser.
pub fn link(ui: &mut Ui, pal: &Palette, text: &str) -> Response {
    ui.add(egui::Link::new(RichText::new(text).size(12.5).color(pal.accent)))
}

/// One line of release notes.
#[derive(Debug, PartialEq)]
pub enum NoteLine {
    Heading(String),
    Bullet(String),
    Text(String),
}

/// GitHub's release notes (Markdown) as headings, bullets and plain lines. Bold and code marks are dropped.
pub fn note_lines(notes: &str) -> Vec<NoteLine> {
    let plain = |s: &str| s.trim().replace("**", "").replace('`', "");
    notes
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            if line.starts_with('#') {
                NoteLine::Heading(plain(line.trim_start_matches('#')))
            } else if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
                NoteLine::Bullet(plain(item))
            } else {
                NoteLine::Text(plain(line))
            }
        })
        .collect()
}

/// Release notes in a dialog, scrolling past `max_height`.
pub fn notes(ui: &mut Ui, pal: &Palette, notes: &str, max_height: f32) {
    egui::ScrollArea::vertical().max_height(max_height).show(ui, |ui| {
        ui.set_width(ui.available_width());
        for (i, line) in note_lines(notes).into_iter().enumerate() {
            match line {
                NoteLine::Heading(text) => {
                    if i > 0 {
                        ui.add_space(8.0);
                    }
                    ui.label(RichText::new(text).size(13.0).color(pal.text).strong());
                }
                NoteLine::Bullet(text) => {
                    ui.horizontal_top(|ui| {
                        ui.label(RichText::new("•").size(12.5).color(pal.muted));
                        ui.add(egui::Label::new(RichText::new(text).size(12.5).color(pal.muted)).wrap());
                    });
                }
                NoteLine::Text(text) => {
                    ui.label(RichText::new(text).size(12.5).color(pal.muted));
                }
            }
        }
    });
}

/// A switch: a pill with a knob. Returns the response; `changed()` is true after a click.
pub fn toggle(ui: &mut Ui, pal: &Palette, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(36.0, 20.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let track = if *on { pal.accent } else { pal.track };
    ui.painter().rect_filled(rect, 10.0, track);
    let knob_x = if *on { rect.right() - 10.0 } else { rect.left() + 10.0 };
    ui.painter().circle_filled(Pos2::new(knob_x, rect.center().y), 8.0, Color32::WHITE);
    resp
}

/// A row of choices in a track, the chosen one raised. Returns true when the choice changed.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, pal: &Palette, value: &mut T, options: &[(T, &str)]) -> bool {
    let font = FontId::proportional(12.0);
    let pad = 12.0;
    let widths: Vec<f32> = options
        .iter()
        .map(|(_, label)| ui.painter().layout_no_wrap(label.to_string(), font.clone(), pal.text).size().x + pad * 2.0)
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + 4.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total, 28.0), Sense::hover());
    ui.painter().rect_filled(rect, 8.0, pal.track);
    let mut changed = false;
    let mut x = rect.left() + 2.0;
    for (i, (v, label)) in options.iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(x, rect.top() + 2.0), Vec2::new(widths[i], 24.0));
        let resp = ui.interact(r, ui.id().with(("segment", i)), Sense::click());
        let selected = *value == *v;
        if selected {
            ui.painter().rect_filled(r, 6.0, pal.card);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 6.0, pal.hover);
        }
        ui.painter().text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            *label,
            font.clone(),
            if selected { pal.text } else { pal.muted },
        );
        if resp.clicked() && !selected {
            *value = *v;
            changed = true;
        }
        x += widths[i];
    }
    changed
}

/// A left navigation item: a full-width pill, raised when selected.
pub fn nav_item(ui: &mut Ui, pal: &Palette, label: &str, selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
    if selected {
        ui.painter().rect_filled(rect, 8.0, pal.selected);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 8.0, pal.hover);
    }
    ui.painter().text(
        Pos2::new(rect.left() + 12.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        if selected { pal.text } else { pal.muted },
    );
    resp
}

/// A small pill button for an action inside a row.
pub fn button(ui: &mut Ui, pal: &Palette, label: &str, enabled: bool) -> Response {
    let font = FontId::proportional(12.5);
    let width = ui.painter().layout_no_wrap(label.to_string(), font.clone(), pal.text).size().x + 28.0;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 26.0), sense);
    let fill = if !enabled {
        pal.track
    } else if resp.hovered() {
        pal.selected
    } else {
        pal.track
    };
    ui.painter().rect_filled(rect, 8.0, fill);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font,
        if enabled { pal.text } else { pal.muted },
    );
    resp
}

/// The primary button of a dialog (Enter): accent fill, light text. Secondary buttons use `button`.
pub fn primary_button(ui: &mut Ui, pal: &Palette, label: &str, enabled: bool) -> Response {
    let font = FontId::proportional(12.5);
    let width = ui.painter().layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE).size().x + 28.0;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 26.0), sense);
    let (fill, text) = if !enabled {
        (pal.track, pal.muted)
    } else if resp.hovered() {
        (pal.accent.gamma_multiply(0.85), Color32::WHITE)
    } else {
        (pal.accent, Color32::WHITE)
    };
    ui.painter().rect_filled(rect, 8.0, fill);
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, label, font, text);
    resp
}

/// The dim layer behind a dialog, over Settings too. Returns true when it is clicked (the dialog cancels).
pub fn dialog_backdrop(ctx: &egui::Context, id: &str) -> bool {
    let mut clicked = false;
    egui::Area::new(egui::Id::new(id))
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::ZERO)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(ctx.content_rect().size(), Sense::click());
            ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(110));
            clicked = resp.clicked();
        });
    clicked
}

/// The card of a dialog, centred: a title, then whatever `contents` adds. Every dialog uses it.
pub fn dialog(ctx: &egui::Context, pal: &Palette, id: &str, width: f32, title: &str, contents: impl FnOnce(&mut Ui)) {
    egui::Area::new(egui::Id::new(id))
        .order(egui::Order::Tooltip)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(pal.card)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(14.0)
                .inner_margin(egui::Margin::same(20))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.label(RichText::new(title).size(17.0).color(pal.text).strong());
                    ui.add_space(6.0);
                    contents(ui);
                });
        });
}

/// A dialog's body text.
pub fn dialog_text(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.label(RichText::new(text).size(12.5).color(pal.muted));
}

/// A dialog's button row: the secondary button on the left, the primary (Enter) on the right.
/// Returns (secondary clicked, primary clicked).
pub fn dialog_actions(ui: &mut Ui, pal: &Palette, secondary: &str, primary: &str, primary_enabled: bool) -> (bool, bool) {
    let mut out = (false, false);
    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
        out.1 = primary_button(ui, pal, primary, primary_enabled).clicked();
        ui.add_space(8.0);
        out.0 = button(ui, pal, secondary, true).clicked();
    });
    out
}

/// One item of a menu: a full-width row, highlighted on hover.
pub fn menu_item(ui: &mut Ui, pal: &Palette, label: &str, danger: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect.shrink(4.0), 6.0, pal.selected);
    }
    ui.painter().text(
        Pos2::new(rect.left() + 12.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        if danger { pal.attention } else { pal.text },
    );
    resp
}

/// A menu item with its keyboard shortcut written on the right, in muted text.
pub fn menu_item_key(ui: &mut Ui, pal: &Palette, label: &str, shortcut: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect.shrink(4.0), 6.0, pal.selected);
    }
    ui.painter().text(
        Pos2::new(rect.left() + 12.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        pal.text,
    );
    ui.painter().text(
        Pos2::new(rect.right() - 12.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        shortcut,
        FontId::monospace(12.0),
        pal.muted,
    );
    resp
}

/// A row in a long list (the font picker): taller and larger text than a navigation item.
pub fn list_item(ui: &mut Ui, pal: &Palette, label: &str, selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
    if selected {
        ui.painter().rect_filled(rect, 8.0, pal.selected);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 8.0, pal.hover);
    }
    ui.painter().text(
        Pos2::new(rect.left() + 14.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.0),
        if selected { pal.text } else { pal.text },
    );
    if selected {
        ui.painter().circle_filled(Pos2::new(rect.right() - 14.0, rect.center().y), 3.5, pal.accent);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::{NoteLine, note_lines};

    #[test]
    fn release_notes_become_headings_bullets_and_text() {
        let notes = "For **macOS**.\r\n\r\n## What's new\n- Run `flint`\n* Faster\n\n### Fixes\n";
        assert_eq!(
            note_lines(notes),
            [
                NoteLine::Text("For macOS.".into()),
                NoteLine::Heading("What's new".into()),
                NoteLine::Bullet("Run flint".into()),
                NoteLine::Bullet("Faster".into()),
                NoteLine::Heading("Fixes".into()),
            ]
        );
        assert!(note_lines(" \n").is_empty());
    }
}
