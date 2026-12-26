//! Flint: a small, fast terminal with a vertical tab sidebar.

// A GUI app on Windows: no console window next to it (release builds only, so panics still print).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod fonts;
mod keys;
mod layout;
mod pane;
mod profile;
mod render;
mod session;
mod settings;
mod telemetry;
mod theme;
mod updater;
mod util;
mod widgets;

fn main() -> eframe::Result {
    let process_start = std::time::Instant::now();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Flint")
            // Our icon, not eframe's default: that default is what showed up in the Dock.
            .with_icon(egui::IconData {
                rgba: include_bytes!("../assets/icon/app-icon-256.rgba").to_vec(),
                width: 256,
                height: 256,
            })
            .with_inner_size([1100.0, 700.0])
            .with_min_inner_size([480.0, 300.0]),
        ..Default::default()
    };
    profile::mark(process_start, "run_native_called");
    eframe::run_native(
        "Flint",
        options,
        Box::new(move |cc| Ok(Box::new(app::FlintApp::new(cc, process_start)))),
    )
}
