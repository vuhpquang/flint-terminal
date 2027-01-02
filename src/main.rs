//! Flint: a small, fast terminal with a vertical tab sidebar.

// A GUI app on Windows: no console window next to it (release builds only, so panics still print).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod about;
mod accents;
mod app;
#[cfg(test)]
mod english;
mod fonts;
mod keys;
mod kitty;
mod kitty_diacritics;
mod layout;
#[cfg(target_os = "macos")]
mod menu;
mod pane;
mod pointer;
mod profile;
mod render;
mod session;
mod settings;
mod telemetry;
mod theme;
mod updater;
mod util;
mod whats_new;
mod widgets;

/// The app icon, 256 × 256 RGBA (drawn by `scripts/make-icon.swift`).
pub static ICON_RGBA: &[u8] = include_bytes!("../assets/icon/app-icon-256.rgba");

/// The size the main window had when Flint last ran, or the default. Clamped to a sane range.
fn restored_size() -> [f32; 2] {
    match settings::Settings::load().window {
        Some(g) if g.w.is_finite() && g.h.is_finite() => [g.w.clamp(480.0, 5000.0), g.h.clamp(300.0, 3000.0)],
        _ => [1100.0, 700.0],
    }
}

/// Testing aid, for FLINT_SNAPSHOT (`FlintApp::take_picture`): the window opens off screen, and Flint neither comes
/// to the front nor shows in the Dock.
fn keep_out_of_sight(options: &mut eframe::NativeOptions) {
    options.viewport = std::mem::take(&mut options.viewport).with_active(false).with_position([-8000.0, 100.0]);
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        options.event_loop_builder = Some(Box::new(|builder| {
            builder.with_activation_policy(ActivationPolicy::Accessory).with_activate_ignoring_other_apps(false);
        }));
    }
}

fn main() -> eframe::Result {
    let process_start = std::time::Instant::now();
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Flint")
            // Our icon, not eframe's default: that default is what showed up in the Dock.
            .with_icon(egui::IconData {
                rgba: ICON_RGBA.to_vec(),
                width: 256,
                height: 256,
            })
            .with_inner_size(restored_size())
            .with_min_inner_size([480.0, 300.0]),
        ..Default::default()
    };
    if std::env::var_os("FLINT_SNAPSHOT").is_some() {
        keep_out_of_sight(&mut options);
    }
    profile::mark(process_start, "run_native_called");
    eframe::run_native(
        "Flint",
        options,
        Box::new(move |cc| Ok(Box::new(app::FlintApp::new(cc, process_start)))),
    )
}
