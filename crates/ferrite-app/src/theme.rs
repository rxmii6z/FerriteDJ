//! Colours and global egui style.

use eframe::egui::{self, Color32, CornerRadius, Stroke};

pub const BG: Color32 = Color32::from_rgb(14, 15, 18);
pub const PANEL: Color32 = Color32::from_rgb(26, 28, 33);
pub const PANEL_LIGHT: Color32 = Color32::from_rgb(36, 39, 45);
pub const CONTROL: Color32 = Color32::from_rgb(46, 50, 58);
pub const BORDER: Color32 = Color32::from_rgb(58, 62, 72);
pub const TEXT: Color32 = Color32::from_rgb(222, 225, 232);
pub const TEXT_DIM: Color32 = Color32::from_rgb(128, 134, 146);

/// FerriteDJ's own accent: iron-oxide orange.
pub const ACCENT: Color32 = Color32::from_rgb(255, 122, 48);

pub const DECK_COLORS: [Color32; 2] = [
    Color32::from_rgb(40, 178, 255),
    Color32::from_rgb(255, 72, 104),
];
pub const DECK_NAMES: [&str; 2] = ["A", "B"];

/// Sampler pad colours by category (drums, cymbals, synths/FX).
pub const PAD_COLORS: [Color32; 3] = [
    Color32::from_rgb(240, 70, 60),
    Color32::from_rgb(60, 150, 255),
    Color32::from_rgb(240, 200, 40),
];

/// Hot cue colours, one per pad.
pub const HOT_CUE_COLORS: [Color32; 8] = [
    Color32::from_rgb(255, 80, 80),
    Color32::from_rgb(255, 160, 40),
    Color32::from_rgb(250, 220, 50),
    Color32::from_rgb(90, 220, 100),
    Color32::from_rgb(40, 200, 220),
    Color32::from_rgb(70, 130, 255),
    Color32::from_rgb(170, 100, 255),
    Color32::from_rgb(255, 100, 200),
];

pub fn apply(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = PANEL;
    visuals.window_fill = PANEL;
    visuals.extreme_bg_color = BG;
    visuals.faint_bg_color = PANEL_LIGHT;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = ACCENT.gamma_multiply(0.45);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);

    let radius = CornerRadius::same(4);
    for w in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        w.corner_radius = radius;
    }
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.bg_fill = CONTROL;
    visuals.widgets.inactive.weak_bg_fill = CONTROL;
    visuals.widgets.hovered.bg_fill = PANEL_LIGHT.gamma_multiply(1.4);
    visuals.widgets.hovered.weak_bg_fill = PANEL_LIGHT.gamma_multiply(1.4);
    ctx.set_visuals(visuals);
}
