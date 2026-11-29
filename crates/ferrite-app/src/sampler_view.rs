//! Sampler pads: built-in synthesised kit, or your own samples dropped on
//! the pads. Each pad has a trigger mode and can loop.

use eframe::egui::{self, Align, Layout, RichText, vec2};
use ferrite_core::{Command, KIT_NAMES, PadMode, sampler::kit_category};

use crate::app::{DraggedTrack, FerriteApp};
use crate::{theme, widgets};

const COLUMNS: usize = 4;

/// UI-side state of the sampler pads.
#[derive(Debug, Clone)]
pub struct SamplerUi {
    pub modes: Vec<PadMode>,
    pub looped: Vec<bool>,
    held: Option<usize>,
}

impl Default for SamplerUi {
    fn default() -> Self {
        Self {
            modes: vec![PadMode::default(); KIT_NAMES.len()],
            looped: vec![false; KIT_NAMES.len()],
            held: None,
        }
    }
}

impl FerriteApp {
    pub(crate) fn sampler_view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            widgets::caption(ui, "Drop tracks on pads");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().slider_width = 80.0;
                if ui
                    .add(egui::Slider::new(&mut self.sampler_volume, 0.0..=1.0).show_value(false))
                    .changed()
                {
                    self.send(Command::SetSamplerVolume(self.sampler_volume));
                }
                widgets::caption(ui, "VOL");
                if ui.small_button("stop all").clicked() {
                    self.send(Command::StopAllSamples);
                }
            });
        });
        ui.add_space(4.0);

        let spacing = 6.0;
        ui.spacing_mut().item_spacing = vec2(spacing, spacing);
        let count = self.sampler_names.len();
        let rows = count.div_ceil(COLUMNS);
        let pad_w = (ui.available_width() - spacing * (COLUMNS as f32 - 1.0)) / COLUMNS as f32;
        let pad_h = ((ui.available_height() - spacing * (rows as f32 - 1.0)) / rows as f32)
            .clamp(24.0, 64.0);

        for row in 0..rows {
            ui.horizontal(|ui| {
                for col in 0..COLUMNS {
                    let slot = row * COLUMNS + col;
                    if slot >= count {
                        break;
                    }
                    let name = self.sampler_names[slot].clone();
                    let mode = self.sampler_ui.modes[slot];
                    let looped = self.sampler_ui.looped[slot];
                    let color = theme::PAD_COLORS[kit_category(slot)];
                    let playing = self.sampler_playing(slot);
                    let mut label = name;
                    if mode != PadMode::Stutter || looped {
                        label = format!(
                            "{label}\n{}{}",
                            if mode == PadMode::Stutter {
                                ""
                            } else {
                                mode.name()
                            },
                            if looped { " loop" } else { "" }
                        );
                    }
                    let response =
                        widgets::pad(ui, vec2(pad_w, pad_h), &label, color, playing, true);

                    // Press / release for hold and unmute modes.
                    let down = response.is_pointer_button_down_on();
                    let held = self.sampler_ui.held == Some(slot);
                    if down && !held {
                        self.sampler_ui.held = Some(slot);
                        self.send(Command::SamplerPress(slot));
                    } else if !down && held {
                        self.sampler_ui.held = None;
                        self.send(Command::SamplerRelease(slot));
                    }

                    if let Some(payload) = response.dnd_release_payload::<DraggedTrack>() {
                        let path = payload.0.clone();
                        self.track_action(path, crate::browser::TrackAction::Sampler(slot), &ctx);
                    }

                    response.context_menu(|ui| {
                        ui.label(RichText::new(format!("Pad {}", slot + 1)).strong());
                        for m in PadMode::ALL {
                            if ui.radio(mode == m, m.name()).clicked() {
                                self.sampler_ui.modes[slot] = m;
                                self.send(Command::SetSamplerMode { slot, mode: m });
                            }
                        }
                        let mut lp = looped;
                        if ui.checkbox(&mut lp, "Loop").changed() {
                            self.sampler_ui.looped[slot] = lp;
                            self.send(Command::SetSamplerLoop { slot, on: lp });
                        }
                        ui.separator();
                        if ui.button("Stop").clicked() {
                            self.send(Command::StopSample(slot));
                            ui.close();
                        }
                        if ui.button("Load a sample…").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("Audio", ferrite_core::SUPPORTED_EXTENSIONS)
                                .pick_file()
                            {
                                self.track_action(
                                    path,
                                    crate::browser::TrackAction::Sampler(slot),
                                    &ctx,
                                );
                            }
                            ui.close();
                        }
                        let custom = self
                            .settings
                            .sampler_pads
                            .get(slot)
                            .is_some_and(Option::is_some);
                        if custom && ui.button("Back to the built-in sound").clicked() {
                            self.settings.sampler_pads[slot] = None;
                            self.settings.save();
                            self.sampler_names[slot] = KIT_NAMES[slot].to_owned();
                            let kit = ferrite_core::sampler::builtin_kit(self.sample_rate());
                            if let Some(track) = kit.into_iter().nth(slot) {
                                self.send(Command::SetSamplerSlot {
                                    slot,
                                    sample: std::sync::Arc::new(track),
                                });
                            }
                            ui.close();
                        }
                    });
                }
            });
        }
    }
}
