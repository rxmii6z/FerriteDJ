//! FerriteDJ — open-source DJ software written in Rust.

// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod automix;
mod browser;
mod deck_view;
mod keyboard;
mod mixer_view;
mod rhythm;
mod sampler_view;
mod settings;
mod settings_view;
mod side_view;
mod theme;
mod waveform;
mod widgets;
mod worker;

fn main() -> eframe::Result {
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("warn,ferrite_core=info,ferrite_dj=info"),
    )
    .init();

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(format!("FerriteDJ {}", env!("CARGO_PKG_VERSION")))
            .with_inner_size([1600.0, 940.0])
            .with_min_inner_size([1100.0, 700.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };

    eframe::run_native(
        "FerriteDJ",
        options,
        Box::new(|cc| Ok(Box::new(app::FerriteApp::new(cc)))),
    )
}
