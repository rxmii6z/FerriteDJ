//! Settings window (Shift+Esc).

use eframe::egui::{self, RichText};
use ferrite_core::{Command, DECK_COUNT, Engine, OutputMode};

use crate::app::{FerriteApp, PITCH_RANGES};
use crate::settings::{KeyNotation, Output};
use crate::{keyboard, theme};

const BUFFER_SIZES: [Option<u32>; 6] = [
    None,
    Some(128),
    Some(256),
    Some(512),
    Some(1024),
    Some(2048),
];

impl FerriteApp {
    pub(crate) fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let before = self.settings.clone();
        let mut open = true;
        egui::Window::new("Settings")
            .open(&mut open)
            .default_width(460.0)
            .collapsible(false)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(620.0)
                    .show(ui, |ui| {
                        self.audio_settings(ui);
                        ui.separator();
                        self.deck_settings(ui);
                        ui.separator();
                        self.mixer_settings(ui);
                        ui.separator();
                        self.library_settings(ui);
                        ui.separator();
                        egui::CollapsingHeader::new("Keyboard shortcuts").show(ui, |ui| {
                            egui::Grid::new("keys").striped(true).show(ui, |ui| {
                                for (keys, what) in keyboard::HELP {
                                    ui.label(RichText::new(*keys).monospace());
                                    ui.label(*what);
                                    ui.end_row();
                                }
                            });
                        });
                    });
            });
        self.settings_open = open;
        if !open {
            self.devices = None;
        }
        if self.settings != before {
            self.settings.save();
        }
    }

    fn audio_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Audio");
        let devices = self
            .devices
            .get_or_insert_with(Engine::output_devices)
            .clone();
        egui::Grid::new("audio").num_columns(2).show(ui, |ui| {
            ui.label("Output device");
            let current = self
                .settings
                .audio_device
                .clone()
                .unwrap_or_else(|| "System default".into());
            egui::ComboBox::from_id_salt("device")
                .width(280.0)
                .selected_text(current)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.settings.audio_device, None, "System default");
                    for d in &devices {
                        let label = format!(
                            "{} ({} ch){}",
                            d.name,
                            d.max_channels,
                            if d.is_default { " — default" } else { "" }
                        );
                        ui.selectable_value(
                            &mut self.settings.audio_device,
                            Some(d.name.clone()),
                            label,
                        );
                    }
                });
            ui.end_row();

            ui.label("Output mode");
            egui::ComboBox::from_id_salt("output")
                .width(280.0)
                .selected_text(self.settings.output.to_core().name())
                .show_ui(ui, |ui| {
                    for mode in OutputMode::ALL {
                        ui.selectable_value(
                            &mut self.settings.output,
                            Output::from_core(mode),
                            mode.name(),
                        );
                    }
                });
            ui.end_row();

            ui.label("Buffer size");
            let rate = f64::from(self.sample_rate());
            let label = |b: Option<u32>| match b {
                None => "Driver default".to_owned(),
                Some(n) => format!("{n} frames ({:.1} ms)", f64::from(n) / rate * 1000.0),
            };
            egui::ComboBox::from_id_salt("buffer")
                .width(280.0)
                .selected_text(label(self.settings.buffer_frames))
                .show_ui(ui, |ui| {
                    for b in BUFFER_SIZES {
                        ui.selectable_value(&mut self.settings.buffer_frames, b, label(b));
                    }
                });
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.button("Refresh devices").clicked() {
                self.devices = None;
            }
            if ui.button("Apply audio settings").clicked() {
                self.start_engine();
            }
            ui.label(
                RichText::new("Restarts the audio output; decks keep their tracks.")
                    .size(11.0)
                    .color(theme::TEXT_DIM),
            );
        });
    }

    fn deck_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Decks");
        let s = &mut self.settings;
        ui.checkbox(&mut s.keylock_default, "Key lock on by default");
        ui.checkbox(
            &mut s.vinyl_mode,
            "Jog wheels in vinyl (scratch) mode by default",
        );
        ui.checkbox(&mut s.slip_default, "Slip mode on by default");
        let mut quantize = s.quantize;
        if ui
            .checkbox(&mut quantize, "Quantize cues, loops and jumps")
            .changed()
        {
            s.quantize = quantize;
            for deck in 0..DECK_COUNT {
                self.decks[deck].quantize = quantize;
                self.send(Command::SetQuantize { deck, on: quantize });
            }
        }
        let s = &mut self.settings;
        ui.horizontal(|ui| {
            ui.label("Default pitch range");
            for range in PITCH_RANGES {
                ui.radio_value(&mut s.pitch_range, range, format!("±{:.0}%", range * 100.0));
            }
        });
        ui.horizontal(|ui| {
            ui.label("Key notation");
            ui.radio_value(&mut s.key_notation, KeyNotation::Camelot, "Camelot (8A)");
            ui.radio_value(&mut s.key_notation, KeyNotation::Musical, "Musical (Am)");
        });
        let mut brake = s.brake_secs;
        ui.horizontal(|ui| {
            ui.label("Brake time");
            if ui
                .add(egui::Slider::new(&mut brake, 0.1..=4.0).suffix(" s"))
                .changed()
            {
                self.settings.brake_secs = brake;
                for deck in 0..DECK_COUNT {
                    self.send(Command::SetBrakeTime {
                        deck,
                        seconds: brake,
                    });
                }
            }
        });
    }

    fn mixer_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Mixer");
        let mut auto_gain = self.settings.auto_gain;
        if ui
            .checkbox(
                &mut auto_gain,
                "Auto gain (level every track to the same loudness)",
            )
            .changed()
        {
            self.settings.auto_gain = auto_gain;
            for deck in 0..DECK_COUNT {
                let db = match (&self.decks[deck].track, auto_gain) {
                    (Some(t), true) => t.gain_db,
                    _ => 0.0,
                };
                self.send(Command::SetAutoGain { deck, db });
            }
        }
        ui.label(
            RichText::new(
                "The crossfader curve, hamster mode and the filter knob effect are set from the \
                 mixer; the master always runs through a limiter.",
            )
            .size(11.0)
            .color(theme::TEXT_DIM),
        );
    }

    fn library_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Library");
        let s = &mut self.settings;
        ui.horizontal(|ui| {
            ui.label("Count a track as played after");
            ui.add(
                egui::DragValue::new(&mut s.history_secs)
                    .range(5.0..=600.0)
                    .suffix(" s"),
            );
        });
        ui.horizontal(|ui| {
            ui.label("Recordings folder");
            ui.label(RichText::new(s.record_dir().display().to_string()).monospace());
            if ui.button("Change…").clicked()
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
            {
                s.record_dir = Some(dir);
            }
        });
        ui.horizontal(|ui| {
            ui.label(format!("{} tracks in the database", self.db.len()));
            if ui.button("Remove missing files").clicked() {
                let removed = self.db.remove_missing();
                self.status_message = Some(format!("Removed {removed} missing tracks"));
            }
            if ui.button("Clear history").clicked() {
                self.history.clear();
                if let Err(err) = self.history.save() {
                    log::warn!("could not save the history: {err}");
                }
            }
        });
        if let Some(dir) = ferrite_library::store::data_dir() {
            ui.label(
                RichText::new(format!("Data folder: {}", dir.display()))
                    .size(11.0)
                    .color(theme::TEXT_DIM),
            );
        }
    }
}
