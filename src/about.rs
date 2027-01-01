//! The About page: what Flint is, its version, updates, and who made it. The order and the author's lines are the
//! same in every app of the owner (the hub's `.claude/rules/app-shell.md`).

use egui::{Label, Pos2, Rect, RichText, Sense, TextureHandle, Ui, Vec2};

use crate::theme::Palette;
use crate::widgets;

const TAGLINE: &str = "A minimal, fast terminal";
const AUTHOR: &str = "Ha Phung Quang Vu";
/// From the year of the first release (0.1.0, December 2026) to this one.
const COPYRIGHT: &str = "© 2026–2027 Ha Phung Quang Vu";

const WEBSITE: &str = "https://vuhpquang.com";
const GITHUB: &str = "https://github.com/vuhpquang";
const LINKEDIN: &str = "https://www.linkedin.com/in/vuhpquang/";
const SOURCE: &str = "https://github.com/vuhpquang/flint-terminal";
const NEW_ISSUE: &str = "https://github.com/vuhpquang/flint-terminal/issues/new";
const ALACRITTY: &str = "https://github.com/alacritty/alacritty";
const EGUI: &str = "https://github.com/emilk/egui";

/// What is known about updates, as About and Settings → Updates show it.
pub struct UpdateLine {
    pub text: String,
    /// `text` is an error.
    pub failed: bool,
    /// When the last check was, if `text` does not say it already.
    pub checked: Option<String>,
    /// A newer version is there: the button offers it instead of checking.
    pub newer: bool,
    /// A check or an install is running: the button waits.
    pub busy: bool,
}

/// What was clicked.
#[derive(Clone, Copy)]
pub enum Action {
    Update,
    WhatsNew,
    Open(&'static str),
}

/// The button that goes with an `UpdateLine`. True when clicked.
pub fn update_button(ui: &mut Ui, pal: &Palette, update: &UpdateLine) -> bool {
    if update.newer {
        // It opens the offer with the notes; only the Mac app installs from there.
        let label = if crate::updater::CAN_INSTALL { "Install Update…" } else { "View Update…" };
        widgets::primary_button(ui, pal, label, !update.busy).clicked()
    } else {
        widgets::button(ui, pal, "Check for Updates", !update.busy).clicked()
    }
}

pub fn page(ui: &mut Ui, pal: &Palette, icon: &TextureHandle, update: &UpdateLine) -> Option<Action> {
    let mut action = None;
    let muted = |text: &str| RichText::new(text).size(12.5).color(pal.muted);
    widgets::card(ui, pal, |ui| {
        ui.add_space(14.0);
        widgets::centered_row(ui, "icon", |ui| {
            ui.add(egui::Image::new(icon).fit_to_exact_size(Vec2::splat(72.0)));
        });
        ui.add_space(4.0);
        widgets::centered_row(ui, "name", |ui| {
            ui.label(RichText::new("Flint").size(22.0).color(pal.text).strong());
        });
        widgets::centered_row(ui, "tagline", |ui| {
            ui.label(muted(TAGLINE));
        });
        widgets::centered_row(ui, "version", |ui| {
            ui.label(muted(&version_line()));
        });
        ui.add_space(8.0);

        if update.failed {
            // An error can be long: it gets its own lines, over the button.
            ui.vertical_centered(|ui| {
                ui.set_max_width(440.0);
                ui.add(Label::new(RichText::new(&update.text).size(12.5).color(pal.attention)).wrap());
            });
        }
        widgets::centered_row(ui, "update", |ui| {
            // The button's height from the start, so the text sits on the button's middle.
            ui.set_min_height(26.0);
            if !update.failed {
                ui.label(muted(&update.text));
                ui.add_space(4.0);
            }
            if update_button(ui, pal, update) {
                action = Some(Action::Update);
            }
        });
        ui.add_space(6.0);
        widgets::centered_row(ui, "actions", |ui| {
            if widgets::button(ui, pal, "What's New", true).clicked() {
                action = Some(Action::WhatsNew);
            }
            if widgets::button(ui, pal, "Report Issue", true).clicked() {
                action = Some(Action::Open(NEW_ISSUE));
            }
        });

        ui.add_space(12.0);
        let (line, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
        let inset = Rect::from_min_max(Pos2::new(line.left() + 14.0, line.top()), Pos2::new(line.right() - 14.0, line.bottom()));
        ui.painter().rect_filled(inset, 0.0, pal.border);
        ui.add_space(12.0);

        widgets::centered_row(ui, "author", |ui| {
            ui.label(muted("Made by"));
            if widgets::link(ui, pal, AUTHOR).clicked() {
                action = Some(Action::Open(WEBSITE));
            }
        });
        widgets::centered_row(ui, "links", |ui| {
            let links = [("vuhpquang.com", WEBSITE), ("GitHub", GITHUB), ("LinkedIn", LINKEDIN), ("Source code", SOURCE)];
            for (i, (text, url)) in links.into_iter().enumerate() {
                if i > 0 {
                    ui.label(muted("·"));
                }
                if widgets::link(ui, pal, text).clicked() {
                    action = Some(Action::Open(url));
                }
            }
        });
        widgets::centered_row(ui, "credits", |ui| {
            ui.label(muted("Built on"));
            if widgets::link(ui, pal, "alacritty_terminal").clicked() {
                action = Some(Action::Open(ALACRITTY));
            }
            ui.label(muted("and"));
            if widgets::link(ui, pal, "egui").clicked() {
                action = Some(Action::Open(EGUI));
            }
        });
        widgets::centered_row(ui, "copyright", |ui| {
            ui.label(muted(COPYRIGHT));
        });
        ui.add_space(12.0);
    });
    action
}

/// "Version 1.1.0 (70)". `scripts/bundle.sh` gives the build number (`FLINT_BUILD`); other builds have none.
fn version_line() -> String {
    version_text(env!("CARGO_PKG_VERSION"), option_env!("FLINT_BUILD"))
}

fn version_text(version: &str, build: Option<&str>) -> String {
    match build.filter(|b| !b.is_empty()) {
        Some(build) => format!("Version {version} ({build})"),
        None => format!("Version {version}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_shows_its_build_when_there_is_one() {
        assert_eq!(version_text("1.1.0", Some("70")), "Version 1.1.0 (70)");
        assert_eq!(version_text("1.1.0", None), "Version 1.1.0");
        assert_eq!(version_text("1.1.0", Some("")), "Version 1.1.0");
    }

    #[test]
    fn the_links_belong_to_this_repo_and_author() {
        assert_eq!(SOURCE, format!("https://github.com/{}", crate::updater::REPO));
        assert_eq!(NEW_ISSUE, format!("{SOURCE}/issues/new"));
        assert!(COPYRIGHT.ends_with(AUTHOR));
        // The bundle says the same as About (Finder's Get Info reads it there).
        assert!(include_str!("../scripts/Info.plist.in").contains(COPYRIGHT));
        for url in [WEBSITE, GITHUB, LINKEDIN, SOURCE, NEW_ISSUE, ALACRITTY, EGUI] {
            assert!(crate::util::url_allowed(url), "{url}");
        }
    }
}
