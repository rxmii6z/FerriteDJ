//! Mixer section: per-channel gain, 3-band EQ and filter, channel faders with
//! VU meters, master volume and crossfader.

use eframe::egui::{self, Align, Layout, RichText, vec2};
use ferrite_core::{Command, EQ_HIGH, EQ_LOW, EQ_MID};

use crate::app::FerriteApp;
use crate::{theme, widgets};

impl FerriteApp {
    pub(crate) fn mixer_view(&mut self, ui: &mut egui::Ui) {
        let total_h = ui.available_height();
        let crossfader_h = 44.0;
        let strip_h = total_h - crossfader_h;

        ui.horizontal(|ui| {
            ui.set_height(strip_h);
            self.channel_knobs(ui, 0);
            let center_w = (ui.available_width() - 56.0).max(100.0);
            ui.allocate_ui_with_layout(
                vec2(center_w, strip_h),
                Layout::top_down(Align::Center),
                |ui| self.mixer_center(ui, strip_h),
            );
            self.channel_knobs(ui, 1);
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("A").strong().color(theme::DECK_COLORS[0]));
            ui.spacing_mut().slider_width = ui.available_width() - 20.0;
            let response =
                ui.add(egui::Slider::new(&mut self.crossfader, -1.0..=1.0).show_value(false));
            ui.label(RichText::new("B").strong().color(theme::DECK_COLORS[1]));
            if response.double_clicked() {
                self.crossfader = 0.0;
            }
            if response.changed() || response.double_clicked() {
                self.send(Command::SetCrossfader(self.crossfader));
            }
        });
    }

    fn channel_knobs(&mut self, ui: &mut egui::Ui, deck: usize) {
        let color = theme::DECK_COLORS[deck];
        ui.allocate_ui_with_layout(
            vec2(50.0, ui.available_height()),
            Layout::top_down(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let d = &mut self.decks[deck];
                let mut commands = Vec::new();
                if widgets::knob(ui, &mut d.trim_db, -12.0..=12.0, 0.0, "GAIN", color, true) {
                    commands.push(Command::SetTrim {
                        deck,
                        db: d.trim_db,
                    });
                }
                for (band, label) in [(EQ_HIGH, "HIGH"), (EQ_MID, "MID"), (EQ_LOW, "LOW")] {
                    if widgets::knob(ui, &mut d.eq[band], -1.0..=1.0, 0.0, label, color, true) {
                        commands.push(Command::SetEq {
                            deck,
                            band,
                            value: d.eq[band],
                        });
                    }
                }
                if widgets::knob(
                    ui,
                    &mut d.filter,
                    -1.0..=1.0,
                    0.0,
                    "FILTER",
                    theme::ACCENT,
                    true,
                ) {
                    commands.push(Command::SetFilter {
                        deck,
                        value: d.filter,
                    });
                }
                for command in commands {
                    self.send(command);
                }
            },
        );
    }

    fn mixer_center(&mut self, ui: &mut egui::Ui, height: f32) {
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() - 48.0) * 0.5);
            if widgets::knob(
                ui,
                &mut self.master,
                0.0..=1.0,
                0.8,
                "MASTER",
                theme::ACCENT,
                false,
            ) {
                self.send(Command::SetMaster(self.master));
            }
        });
        ui.add_space(6.0);

        let fader_h = (height - 90.0).max(60.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let w = ui.available_width();
            ui.add_space(((w - 120.0) * 0.5).max(0.0));
            for deck in 0..2 {
                if deck == 1 {
                    ui.add_space(12.0);
                }
                let vu = |ui: &mut egui::Ui, peak| widgets::vu_meter(ui, vec2(12.0, fader_h), peak);
                if deck == 0 {
                    vu(ui, self.snapshots[0].peak);
                }
                ui.spacing_mut().slider_width = fader_h;
                let response = ui.add(
                    egui::Slider::new(&mut self.decks[deck].volume, 0.0..=1.0)
                        .vertical()
                        .show_value(false),
                );
                if response.changed() {
                    let volume = self.decks[deck].volume;
                    self.send(Command::SetVolume { deck, volume });
                }
                if deck == 1 {
                    vu(ui, self.snapshots[1].peak);
                }
            }
        });
    }
}
