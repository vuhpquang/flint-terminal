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
    row_frame(ui, ROW_HEIGHT, control, |ui| {
        ui.label(RichText::new(label).size(13.0).color(pal.text));
        if let Some(text) = info {
            info_mark(ui, pal, text);
        }
    });
}

/// A row with a second line under the label. Only for data ("Last checked 5 min ago") and for what the user
/// agrees to, never to explain the row.
pub fn row_detail(ui: &mut Ui, pal: &Palette, label: RichText, detail: Option<&str>, control: impl FnOnce(&mut Ui)) {
    // The text stops short of the control. It is laid out first, so the row fits it and it sits in the middle.
    let width = (ui.available_width() - 14.0 - 240.0).max(120.0);
    let lines: Vec<_> = [Some(label.size(13.0)), detail.map(|d| RichText::new(d).size(12.0).color(pal.muted))]
        .into_iter()
        .flatten()
        .map(|text| egui::WidgetText::from(text).into_galley(ui, Some(egui::TextWrapMode::Wrap), width, egui::TextStyle::Body))
        .collect();
    let gap = ui.spacing().item_spacing.y;
    let text_height = lines.iter().map(|g| g.size().y).sum::<f32>() + gap * (lines.len() - 1) as f32;
    let height = ROW_HEIGHT.max(text_height + 16.0);
    row_frame(ui, height, control, |ui| {
        ui.vertical(|ui| {
            ui.set_max_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space((height - text_height) / 2.0);
            ui.spacing_mut().item_spacing.y = gap;
            for line in lines {
                ui.label(line);
            }
        });
    });
}

/// A row whose control is `count` small buttons in lines of `columns`, in reading order. The row is as high as the lines
/// need. Every cell is `interact_size` large, as egui's color buttons are.
pub fn row_grid(ui: &mut Ui, pal: &Palette, label: &str, count: usize, columns: usize, mut cell: impl FnMut(&mut Ui, usize)) {
    let (size, gap) = (ui.spacing().interact_size, ui.spacing().item_spacing);
    let lines = count.div_ceil(columns);
    let along = |n: usize, size: f32, gap: f32| n as f32 * size + n.saturating_sub(1) as f32 * gap;
    let grid = Vec2::new(along(columns, size.x, gap.x), along(lines, size.y, gap.y));
    let control = |ui: &mut Ui| {
        ui.allocate_ui_with_layout(grid, egui::Layout::top_down(Align::Min), |ui| {
            for line in 0..lines {
                ui.horizontal(|ui| (line * columns..count.min((line + 1) * columns)).for_each(|i| cell(ui, i)));
            }
        });
    };
    row_frame(ui, ROW_HEIGHT.max(grid.y + 20.0), control, |ui| {
        ui.label(RichText::new(label).size(13.0).color(pal.text));
    });
}

const ROW_HEIGHT: f32 = 46.0;

/// The shape all rows share: the text, then the control at the right edge.
fn row_frame(ui: &mut Ui, height: f32, control: impl FnOnce(&mut Ui), text: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), height), egui::Layout::left_to_right(Align::Center), |ui| {
        ui.add_space(14.0);
        text(ui);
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
    egui::ScrollArea::vertical().max_height(max_height).auto_shrink([false, true]).show(ui, |ui| {
        // The scroll bar lies over the right edge while the pointer is there: the text stops before it.
        ui.set_width(ui.available_width() - 12.0);
        let mut after_bullet = false;
        for (i, line) in note_lines(notes).into_iter().enumerate() {
            let bullet = matches!(line, NoteLine::Bullet(_));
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
                    if after_bullet {
                        ui.add_space(8.0);
                    }
                    ui.label(RichText::new(text).size(12.5).color(pal.muted));
                }
            }
            after_bullet = bullet;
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

/// A card in the bottom right corner, for something worth knowing that can wait. What is behind it stays in use: nothing
/// is dimmed and no key goes to it. It is under every menu and dialog. `contents` gets the height its text may take.
pub fn corner_card(ctx: &egui::Context, pal: &Palette, id: &str, title: &str, contents: impl FnOnce(&mut Ui, f32)) {
    const MARGIN: f32 = 16.0;
    const PADDING: f32 = 16.0;
    let room = ctx.content_rect().size() - Vec2::splat(2.0 * (MARGIN + PADDING));
    egui::Area::new(egui::Id::new(id))
        .order(egui::Order::Middle)
        .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::splat(-MARGIN))
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(pal.card)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(14.0)
                .inner_margin(egui::Margin::same(PADDING as i8))
                .show(ui, |ui| {
                    ui.set_width(room.x.min(320.0));
                    ui.label(RichText::new(title).size(15.0).color(pal.text).strong());
                    ui.add_space(6.0);
                    // The title, the button and the gaps between them take about 80.
                    contents(ui, (room.y - 80.0).clamp(40.0, 200.0));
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
    button_row(ui, |ui| {
        out.1 = primary_button(ui, pal, primary, primary_enabled).clicked();
        ui.add_space(8.0);
        out.0 = button(ui, pal, secondary, true).clicked();
    });
    out
}

/// Buttons at the right edge, the first one rightmost. The row is as high as a button: a plain right-to-left
/// layout takes all the height there is, and a dialog with something under its buttons then grows in every frame.
pub fn button_row(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 26.0), egui::Layout::right_to_left(Align::Center), add);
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
    use egui::{Event, Key, Modifiers, Pos2, RawInput, Rect, Shape, Vec2};

    use super::{NoteLine, button, dialog, dialog_actions, note_lines, row, row_grid};
    use crate::theme::Palette;

    /// One frame without a window: the texts it painted, with their places.
    fn frame(ctx: &egui::Context, time: f64, events: Vec<Event>, add: impl FnMut(&egui::Context)) -> Vec<(String, Pos2)> {
        fn texts(shape: &Shape, out: &mut Vec<(String, Pos2)>) {
            match shape {
                Shape::Text(t) => out.push((t.galley.text().to_string(), t.pos)),
                Shape::Vec(all) => all.iter().for_each(|s| texts(s, out)),
                _ => {}
            }
        }
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)));
        let output = ctx.run(RawInput { screen_rect, time: Some(time), events, ..Default::default() }, add);
        let mut out = Vec::new();
        output.shapes.iter().for_each(|s| texts(&s.shape, &mut out));
        out
    }

    #[test]
    fn the_info_mark_shows_its_sentence_on_hover_and_on_focus() {
        const SENTENCE: &str = "Applies to new tabs";
        let pal = Palette::new(false);
        let add = |ctx: &egui::Context| {
            egui::CentralPanel::default().show(ctx, |ui| row(ui, &pal, "Scrollback", Some(SENTENCE), |_| {}));
        };
        let shown = |texts: &[(String, Pos2)]| texts.iter().any(|(t, _)| t == SENTENCE);

        let ctx = egui::Context::default();
        let first = frame(&ctx, 0.0, vec![], add);
        assert!(!shown(&first) && first.iter().any(|(t, _)| t == "Scrollback"));
        let mark = first.iter().find(|(t, _)| t == "i").expect("the (i)").1 + Vec2::new(1.0, 5.0);
        frame(&ctx, 1.0, vec![Event::PointerMoved(mark)], add);
        let hovered = (2..6).any(|t| shown(&frame(&ctx, t as f64, vec![], add)));
        assert!(hovered, "no sentence under the pointer");

        let ctx = egui::Context::default();
        frame(&ctx, 0.0, vec![], add);
        let tab = Event::Key { key: Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        frame(&ctx, 1.0, vec![tab], add);
        let focused = (2..6).any(|t| shown(&frame(&ctx, t as f64, vec![], add)));
        assert!(focused, "no sentence on keyboard focus");
    }

    #[test]
    fn a_grid_reads_left_to_right_and_keeps_its_distance_from_the_next_row() {
        let pal = Palette::new(false);
        let (mut cells, mut row) = (Vec::new(), Rect::NOTHING);
        frame(&egui::Context::default(), 0.0, vec![], |ctx| {
            cells.clear();
            egui::CentralPanel::default().show(ctx, |ui| {
                let add = |ui: &mut egui::Ui, _| cells.push(ui.allocate_exact_size(ui.spacing().interact_size, egui::Sense::click()).0);
                row = ui.scope(|ui| row_grid(ui, &pal, "ANSI colors", 16, 8, add)).response.rect;
            });
        });
        assert_eq!(cells.len(), 16);
        for line in cells.chunks(8) {
            assert!(line.windows(2).all(|w| w[0].right() < w[1].left() && w[0].top() == w[1].top()), "{line:?}");
        }
        assert!(cells[0].left() == cells[8].left() && cells[0].bottom() < cells[8].top());
        let (above, below) = (cells[0].top() - row.top(), row.bottom() - cells[15].bottom());
        assert!(above >= 9.0 && below >= 9.0, "{above} above, {below} below");
    }

    #[test]
    fn a_dialog_with_something_under_its_buttons_keeps_its_height() {
        let pal = Palette::new(false);
        let ctx = egui::Context::default();
        for t in 0..20 {
            frame(&ctx, t as f64, vec![], |ctx| {
                dialog(ctx, &pal, "test-dialog", 380.0, "Title", |ui| {
                    dialog_actions(ui, &pal, "Later", "Now", true);
                    button(ui, &pal, "Under the buttons", true);
                });
            });
        }
        let height = ctx.memory(|m| m.area_rect(egui::Id::new("test-dialog"))).expect("the dialog").height();
        assert!(height < 160.0, "the dialog is {height} high");
    }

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
