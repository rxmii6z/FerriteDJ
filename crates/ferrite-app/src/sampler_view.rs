//! Sampler pads (built-in synthesised kit).

use eframe::egui::{self, Align, Layout, RichText, vec2};
use ferrite_core::{Command, KIT_NAMES, sampler::kit_category};

use crate::app::FerriteApp;
use crate::{theme, widgets};

const COLUMNS: usize = 4;

impl FerriteApp {
    pub(crate) fn sampler_view(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("SAMPLER").strong().size(14.0));
            widgets::caption(ui, "built-in kit");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().slider_width = 90.0;
                if ui
                    .add(egui::Slider::new(&mut self.sampler_volume, 0.0..=1.0).show_value(false))
                    .changed()
                {
                    self.send(Command::SetSamplerVolume(self.sampler_volume));
                }
                widgets::caption(ui, "VOL");
            });
        });
        ui.add_space(4.0);

        let spacing = 6.0;
        ui.spacing_mut().item_spacing = vec2(spacing, spacing);
        let rows = KIT_NAMES.len().div_ceil(COLUMNS);
        let pad_w = (ui.available_width() - spacing * (COLUMNS as f32 - 1.0)) / COLUMNS as f32;
        let pad_h = ((ui.available_height() - spacing * (rows as f32 - 1.0)) / rows as f32)
            .clamp(24.0, 70.0);

        for row in 0..rows {
            ui.horizontal(|ui| {
                for col in 0..COLUMNS {
                    let slot = row * COLUMNS + col;
                    let Some(name) = KIT_NAMES.get(slot) else {
                        break;
                    };
                    let color = theme::PAD_COLORS[kit_category(slot)];
                    let playing = self.sampler_playing(slot);
                    let response = widgets::pad(ui, vec2(pad_w, pad_h), name, color, playing, true)
                        .on_hover_text("Click: play · Right-click: stop");
                    if response.clicked() {
                        self.send(Command::TriggerSample(slot));
                    }
                    if response.secondary_clicked() {
                        self.send(Command::StopSample(slot));
                    }
                }
            });
        }
    }
}
