//! Mixer section, laid out like a club mixer:
//!
//! ```text
//! ┌ GAIN ┬──── MASTER ────┬ GAIN ┐
//! │ HIGH │ PHONES CUE/MIX │ HIGH │
//! │ MID  │   FILTER FX    │ MID  │
//! │ LOW  │   MASTER FX    │ LOW  │
//! │FILTER│                │FILTER│
//! │ CUE  │                │ CUE  │
//! ├ fader VU ── master VU ── VU fader ┤
//! └──────── crossfader + curve ───────┘
//! ```

use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Rect, RichText, pos2, vec2};
use ferrite_core::{Command, EQ_HIGH, EQ_LOW, EQ_MID, EngineStatus, FxTarget};

use crate::app::{FerriteApp, format_time};
use crate::deck_view::effect_combo;
use crate::settings::{Curve, effect_from_name};
use crate::theme;
use crate::widgets::{self, child};

const REC_RED: Color32 = Color32::from_rgb(220, 50, 50);
const PHONES: Color32 = Color32::from_rgb(230, 170, 40);
const STRIP_W: f32 = 58.0;
const KNOBS_PER_STRIP: f32 = 5.0;
const XFADE_H: f32 = 56.0;

impl FerriteApp {
    pub(crate) fn mixer_view(&mut self, ui: &mut egui::Ui, rect: Rect) {
        // Knob size adapts to the height so the faders keep some travel.
        let cue_h = 28.0;
        let fader_min = 84.0;
        let room = rect.height() - XFADE_H - fader_min - cue_h - 8.0;
        let scale = (room / (KNOBS_PER_STRIP * 52.0)).clamp(0.6, 1.0);
        let knobs_h = KNOBS_PER_STRIP * 52.0 * scale + cue_h;

        let top = Rect::from_min_size(rect.min, vec2(rect.width(), knobs_h));
        let [left, center, right] = widgets::split(
            top,
            [STRIP_W, rect.width() - 2.0 * STRIP_W - 12.0, STRIP_W],
            6.0,
            false,
        );
        let faders = Rect::from_min_max(
            pos2(rect.left(), top.bottom() + 8.0),
            pos2(rect.right(), rect.bottom() - XFADE_H),
        );
        let xfade = Rect::from_min_max(pos2(rect.left(), faders.bottom() + 4.0), rect.max);

        // Thin separators between the channel strips and the centre.
        let painter = ui.painter();
        for x in [left.right() + 3.0, right.left() - 3.0] {
            painter.vline(x, top.y_range(), egui::Stroke::new(1.0, theme::BORDER));
        }

        let down = Layout::top_down(Align::Center);
        child(ui, left, down, |ui| self.channel_strip(ui, 0, scale));
        child(ui, right, down, |ui| self.channel_strip(ui, 1, scale));
        let center_bottom = child(ui, center, down, |ui| {
            self.mixer_center(ui, scale);
            ui.min_rect().bottom()
        });
        self.channel_faders(ui, faders, left, right, center_bottom + 10.0);
        self.crossfader_section(ui, xfade);
    }

    fn channel_strip(&mut self, ui: &mut egui::Ui, deck: usize, scale: f32) {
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
        ui.spacing_mut().item_spacing.y = 0.0;
        let d = &mut self.decks[deck];
        let mut commands = Vec::new();
        let knob = |ui: &mut egui::Ui, value: &mut f32, range, label: &str, color| {
            widgets::knob_scaled(ui, value, range, 0.0, label, color, true, scale)
        };
        if knob(ui, &mut d.trim_db, -12.0..=12.0, "GAIN", color) {
            commands.push(Command::SetTrim {
                deck,
                db: d.trim_db,
            });
        }
        for (band, label) in [(EQ_HIGH, "HIGH"), (EQ_MID, "MID"), (EQ_LOW, "LOW")] {
            if knob(ui, &mut d.eq[band], -1.0..=1.0, label, color) {
                commands.push(Command::SetEq {
                    deck,
                    band,
                    value: d.eq[band],
                });
            }
        }
        if knob(ui, &mut d.filter, -1.0..=1.0, &filter_label, theme::ACCENT) {
            commands.push(Command::SetFilter {
                deck,
                value: d.filter,
            });
        }
        ui.add_space(6.0);
        let pfl = d.pfl;
        if widgets::flat_button(ui, vec2(48.0, 22.0), "CUE", pfl.then_some(PHONES), 10.0)
            .on_hover_text("Listen to this deck in the headphones")
            .clicked()
        {
            d.pfl = !pfl;
            commands.push(Command::SetPfl { deck, on: !pfl });
        }
        for command in commands {
            self.send(command);
        }
    }

    /// Master and headphone levels, filter-knob effect and master effect.
    fn mixer_center(&mut self, ui: &mut egui::Ui, scale: f32) {
        ui.spacing_mut().item_spacing.y = 2.0;
        if widgets::knob_scaled(
            ui,
            &mut self.master,
            0.0..=1.0,
            0.8,
            "MASTER",
            theme::ACCENT,
            false,
            scale * 1.15,
        ) {
            self.send(Command::SetMaster(self.master));
        }

        let has_phones = self.settings.output.to_core().has_headphones();
        centered_row(ui, 2.0 * 48.0 * scale * 0.9 + 8.0, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let phones = widgets::knob_scaled(
                ui,
                &mut self.headphone_volume,
                0.0..=1.0,
                0.8,
                "PHONES",
                PHONES,
                false,
                scale * 0.9,
            );
            if phones {
                self.send(Command::SetHeadphoneVolume(self.headphone_volume));
            }
            let mix = widgets::knob_scaled(
                ui,
                &mut self.headphone_mix,
                0.0..=1.0,
                0.0,
                "CUE/MIX",
                PHONES,
                false,
                scale * 0.9,
            );
            if mix {
                self.send(Command::SetHeadphoneMix(self.headphone_mix));
            }
        })
        .on_hover_text(if has_phones {
            "Headphones: volume and cue / master mix"
        } else {
            "No headphone output: choose an output mode in Settings"
        });

        ui.add_space(4.0);
        let width = ui.available_width();
        widgets::caption(ui, "FILTER KNOB EFFECT");
        let current = self.settings.color_effect();
        if let Some(kind) = effect_combo(ui, "color_fx", current, width - 12.0) {
            self.settings.color_fx = kind.map(|k| k.name().to_owned());
            self.apply_color_fx();
        }

        ui.add_space(4.0);
        widgets::caption(ui, "MASTER EFFECT");
        let fx = self.master_fx;
        centered_row(ui, width, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if let Some(kind) = effect_combo(ui, "master_fx", fx.kind, width - 48.0) {
                self.set_fx_kind(FxTarget::Master, 0, kind);
            }
            let lit = fx.on.then_some(theme::ACCENT.gamma_multiply(0.8));
            if widgets::flat_button(ui, vec2(32.0, 20.0), "ON", lit, 9.0).clicked()
                && fx.kind.is_some()
            {
                self.master_fx.on = !fx.on;
                self.send(Command::SetEffectEnabled {
                    target: FxTarget::Master,
                    slot: 0,
                    on: !fx.on,
                });
            }
        });
        if let Some(kind) = fx.kind {
            let names = kind.param_names();
            let knob_scale = (scale * 0.7).max(0.55);
            centered_row(ui, 2.0 * 48.0 * knob_scale + 8.0, |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (index, name) in names.iter().enumerate() {
                    let value = &mut self.master_fx.params[index];
                    if widgets::knob_scaled(
                        ui,
                        value,
                        0.0..=1.0,
                        kind.defaults()[index],
                        name,
                        theme::ACCENT,
                        false,
                        knob_scale,
                    ) {
                        let value = *value;
                        self.send(Command::SetEffectParam {
                            target: FxTarget::Master,
                            slot: 0,
                            index,
                            value,
                        });
                    }
                }
            });
        }
    }

    /// Channel faders under their strips, VU meters on the inner side and
    /// the master meter in the middle.
    fn channel_faders(
        &mut self,
        ui: &mut egui::Ui,
        area: Rect,
        left: Rect,
        right: Rect,
        meter_top: f32,
    ) {
        let fader_w = 34.0;
        let vu_w = 12.0;
        for deck in 0..2 {
            let strip = if deck == 0 { left } else { right };
            let fader_rect = Rect::from_center_size(
                pos2(strip.center().x, area.center().y),
                vec2(fader_w, area.height()),
            );
            let vu_x = if deck == 0 {
                fader_rect.right() + 6.0
            } else {
                fader_rect.left() - 6.0 - vu_w
            };
            let vu = Rect::from_min_size(
                pos2(vu_x, area.top() + 4.0),
                vec2(vu_w, area.height() - 8.0),
            );
            let color = theme::DECK_COLORS[deck];
            let (response, changed) = widgets::fader(
                ui,
                fader_rect,
                &mut self.decks[deck].volume,
                0.0..=1.0,
                true,
                color,
            );
            if response.double_clicked() {
                self.decks[deck].volume = 1.0;
            }
            if changed || response.double_clicked() {
                let volume = self.decks[deck].volume;
                self.send(Command::SetVolume { deck, volume });
            }
            let peak = self.snapshots[deck].peak;
            widgets::child(ui, vu, Layout::top_down(Align::Min), |ui| {
                widgets::vu_meter(ui, vu.size(), peak);
            });
        }

        // Master (and headphone) meters in the centre.
        let master = self.status().map_or(0.0, EngineStatus::master_peak);
        let phones = self.settings.output.to_core().has_headphones();
        let meters = if phones { 2.0 } else { 1.0 };
        let total_w = meters * 14.0 + (meters - 1.0) * 6.0;
        // The master meter uses the free space under the centre controls.
        let meter_top = meter_top.min(area.top() + 4.0);
        let meter_rect = Rect::from_min_max(
            pos2(area.center().x - total_w * 0.5, meter_top),
            pos2(area.center().x + total_w * 0.5, area.bottom() - 14.0),
        );
        widgets::child(ui, meter_rect, Layout::left_to_right(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            widgets::vu_meter(ui, vec2(14.0, meter_rect.height()), master);
            if phones {
                let level = self.status().map_or(0.0, EngineStatus::headphone_peak);
                widgets::vu_meter(ui, vec2(14.0, meter_rect.height()), level);
            }
        });
        let label = if phones { "MST  PH" } else { "MASTER" };
        ui.painter().text(
            pos2(area.center().x, area.bottom() - 6.0),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(9.0),
            theme::TEXT_DIM,
        );
        let limiting = self.status().map_or(0.0, EngineStatus::limiter_db);
        if limiting > 0.5 {
            ui.painter().text(
                pos2(area.center().x, meter_rect.top() - 2.0),
                Align2::CENTER_BOTTOM,
                "LIMIT",
                FontId::proportional(9.0),
                Color32::from_rgb(255, 90, 90),
            );
        }
    }

    fn crossfader_section(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter();
        let fader_w = (rect.width() - 50.0).min(280.0);
        let fader = Rect::from_center_size(
            pos2(rect.center().x, rect.top() + 15.0),
            vec2(fader_w, 30.0),
        );
        for (deck, x) in [(0, fader.left() - 12.0), (1, fader.right() + 12.0)] {
            painter.text(
                pos2(x, fader.center().y),
                Align2::CENTER_CENTER,
                theme::DECK_NAMES[deck],
                FontId::proportional(14.0),
                theme::DECK_COLORS[deck],
            );
        }
        let (response, changed) = widgets::fader(
            ui,
            fader,
            &mut self.crossfader,
            -1.0..=1.0,
            false,
            theme::ACCENT,
        );
        if response.double_clicked() {
            self.crossfader = 0.0;
        }
        if changed || response.double_clicked() {
            self.send(Command::SetCrossfader(self.crossfader));
        }

        let row = Rect::from_min_max(pos2(rect.left(), fader.bottom() + 6.0), rect.max);
        widgets::child(ui, row, Layout::left_to_right(Align::Center), |ui| {
            centered_row(ui, 70.0 + 36.0 + 60.0 + 8.0, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                widgets::caption(ui, "CURVE");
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
                    vec2(36.0, 20.0),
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
            });
        });
    }

    /// REC button with the recording time; lives in the top bar.
    pub(crate) fn record_button(&mut self, ui: &mut egui::Ui) {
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
            vec2(if recording { 110.0 } else { 56.0 }, 22.0),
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
    }
}

/// Lays out `add` horizontally, centred in the available width, assuming
/// its content is about `content_w` wide.
pub(crate) fn centered_row<R>(
    ui: &mut egui::Ui,
    content_w: f32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::Response {
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - content_w) * 0.5).max(0.0));
        add(ui);
    })
    .response
}
