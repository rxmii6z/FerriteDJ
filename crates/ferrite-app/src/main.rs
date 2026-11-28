//! FerriteDJ — open-source DJ software written in Rust.

// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod waveform;

fn main() -> eframe::Result {
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("warn,ferrite_core=info,ferrite_dj=info"),
    )
    .init();

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(format!("FerriteDJ {}", env!("CARGO_PKG_VERSION")))
            .with_inner_size([1100.0, 560.0])
            .with_min_inner_size([760.0, 420.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };

    eframe::run_native(
        "FerriteDJ",
        options,
        Box::new(|cc| Ok(Box::new(app::FerriteApp::new(cc)))),
    )
}
