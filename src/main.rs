//! Flint: a small, fast terminal with a vertical tab sidebar.

mod app;
mod keys;
mod layout;
mod pane;
mod profile;
mod render;
mod settings;
mod telemetry;
mod theme;
mod updater;
mod util;

fn main() -> eframe::Result {
    let process_start = std::time::Instant::now();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Flint")
            .with_inner_size([1100.0, 700.0])
            .with_min_inner_size([480.0, 300.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Flint",
        options,
        Box::new(move |cc| Ok(Box::new(app::FlintApp::new(cc, process_start)))),
    )
}
