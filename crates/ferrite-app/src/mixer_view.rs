//! Mixer section: per-channel gain, 3-band EQ, filter / colour FX and
//! headphone cue, channel faders with VU meters, master and headphone
//! levels, master effect, recording and the crossfader.

use eframe::egui::{self, Align, Color32, Layout, RichText, vec2};
use ferrite_core::{Command, EQ_HIGH, EQ_LOW, EQ_MID, EngineStatus, FxTarget};

use crate::app::{FerriteApp, format_time};
use crate::deck_view::effect_combo;
use crate::settings::{Curve, effect_from_name};
use crate::{theme, widgets};

const REC_RED: Color32 = Color32::from_rgb(220, 50, 50);

impl FerriteApp {
    pub(crate) fn mixer_view(&mut self, ui: &mut egui::Ui) {
        let total_h = ui.available_height();
        let bottom_h = 3.0 * 26.0 + 30.0;
        let strip_h = (total_h - bottom_h).max(200.0);

        ui.horizontal(|ui| {
            ui.set_height(strip_h);
            self.channel_strip(ui, 0);
            let center_w = (ui.available_width() - 56.0).max(100.0);
            ui.allocate_ui_with_layout(
                vec2(center_w, strip_h),
                Layout::top_down(Align::Center),
                |ui| self.mixer_center(ui, strip_h),
            );
            self.channel_strip(ui, 1);
        });

        self.mixer_tools(ui);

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

    fn channel_strip(&mut self, ui: &mut egui::Ui, deck: usize) {
        let color = theme::DECK_COLORS[deck];
        let filter_label = self
            .settings
            .color_fx
            .as_deref()
            .and_then(effect_from_name)
            .map_or("FILTER", |k| match k.name() {
                "Distortion" => "DIST",
                "Bitcrusher" => "CRUSH",
                other => other,
            })
            .to_uppercase();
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
                    &filter_label,
                    theme::ACCENT,
                    true,
                ) {
                    commands.push(Command::SetFilter {
                        deck,
                        value: d.filter,
                    });
                }
                ui.add_space(4.0);
                let pfl = d.pfl;
                if widgets::flat_button(
                    ui,
                    vec2(44.0, 22.0),
                    "CUE",
                    pfl.then_some(Color32::from_rgb(230, 170, 40)),
                    10.0,
                )
                .on_hover_text("Pre-fader listen in the headphones")
                .clicked()
                {
                    d.pfl = !pfl;
                    commands.push(Command::SetPfl { deck, on: !pfl });
                }
                for command in commands {
                    self.send(command);
                }
            },
        );
    }

    fn mixer_center(&mut self, ui: &mut egui::Ui, height: f32) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(((ui.available_width() - 144.0) * 0.5).max(0.0));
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
            if widgets::knob(
                ui,
                &mut self.headphone_volume,
                0.0..=1.0,
                0.8,
                "PHONES",
                Color32::from_rgb(230, 170, 40),
                false,
            ) {
                self.send(Command::SetHeadphoneVolume(self.headphone_volume));
            }
            let mix = widgets::knob(
                ui,
                &mut self.headphone_mix,
                0.0..=1.0,
                0.0,
                "CUE/MIX",
                Color32::from_rgb(230, 170, 40),
                false,
            );
            if mix {
                self.send(Command::SetHeadphoneMix(self.headphone_mix));
            }
        });
        if !self.settings.output.to_core().has_headphones() {
            ui.label(
                RichText::new("headphones: choose an output mode in Settings")
                    .size(9.0)
                    .color(theme::TEXT_DIM),
            );
        }
        ui.add_space(4.0);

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

    /// Colour FX, master effect, crossfader curve and recording.
    fn mixer_tools(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 3.0;
        // Colour FX on the filter knobs.
        ui.horizontal(|ui| {
            widgets::caption(ui, "FILTER KNOB");
            let current = self.settings.color_effect();
            if let Some(kind) = effect_combo(ui, "color_fx", current, 110.0) {
                self.settings.color_fx = kind.map(|k| k.name().to_owned());
                self.apply_color_fx();
            }
            if current.is_none() {
                widgets::caption(ui, "(plain filter)");
            }
        });

        // Master effect.
        ui.horizontal(|ui| {
            widgets::caption(ui, "MASTER FX");
            let fx = self.master_fx;
            if let Some(kind) = effect_combo(ui, "master_fx", fx.kind, 90.0) {
                self.set_fx_kind(FxTarget::Master, 0, kind);
            }
            let lit = fx.on.then_some(theme::ACCENT.gamma_multiply(0.8));
            if widgets::flat_button(ui, vec2(28.0, 20.0), "ON", lit, 9.0).clicked()
                && fx.kind.is_some()
            {
                self.master_fx.on = !fx.on;
                self.send(Command::SetEffectEnabled {
                    target: FxTarget::Master,
                    slot: 0,
                    on: !fx.on,
                });
            }
            ui.spacing_mut().slider_width = (ui.available_width() - 6.0).max(30.0);
            let value = &mut self.master_fx.params[0];
            let r = ui.add_enabled(
                fx.kind.is_some(),
                egui::Slider::new(value, 0.0..=1.0).show_value(false),
            );
            if r.changed() {
                let value = *value;
                self.send(Command::SetEffectParam {
                    target: FxTarget::Master,
                    slot: 0,
                    index: 0,
                    value,
                });
            }
        });

        // Crossfader curve and recording.
        ui.horizontal(|ui| {
            widgets::caption(ui, "X-FADER");
            let mut curve = self.settings.crossfader_curve;
            egui::ComboBox::from_id_salt("xf_curve")
                .width(70.0)
                .selected_text(curve.to_core().name())
                .show_ui(ui, |ui| {
                    for c in Curve::ALL {
                        ui.selectable_value(&mut curve, c, c.to_core().name());
                    }
                });
            if curve != self.settings.crossfader_curve {
                self.settings.crossfader_curve = curve;
                self.send(Command::SetCrossfaderCurve(curve.to_core()));
            }
            let hamster = self.settings.hamster;
            if widgets::flat_button(
                ui,
                vec2(30.0, 20.0),
                "REV",
                hamster.then_some(theme::ACCENT.gamma_multiply(0.8)),
                9.0,
            )
            .on_hover_text("Reverse the crossfader (hamster)")
            .clicked()
            {
                self.settings.hamster = !hamster;
                self.send(Command::SetHamster(!hamster));
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let recording = self.recorder.is_some();
                let label = match self.record_started {
                    Some(start) => format!("REC {}", format_time(start.elapsed().as_secs_f64())),
                    None => "REC".to_owned(),
                };
                let hover = format!(
                    "Record the master to a WAV file in {}",
                    self.settings.record_dir().display()
                );
                if widgets::flat_button(
                    ui,
                    vec2(if recording { 92.0 } else { 44.0 }, 20.0),
                    &label,
                    recording.then_some(REC_RED),
                    10.0,
                )
                .on_hover_text(hover)
                .clicked()
                {
                    self.toggle_recording();
                }
                if recording
                    && self
                        .status()
                        .is_some_and(|s: &EngineStatus| s.recording_dropped() > 0)
                {
                    ui.label(RichText::new("disk too slow!").size(9.0).color(REC_RED));
                }
            });
        });
        ui.add_space(2.0);
    }
}
