//! One deck: header, overview waveform, pads, jog wheel, pitch and transport.
//! Deck B is laid out as a mirror image of deck A.

use std::f32::consts::TAU;

use eframe::egui::{self, Align, Color32, Layout, RichText, Sense, Stroke, StrokeKind, vec2};
use ferrite_core::{Command, HOT_CUES};

use crate::app::{DraggedTrack, FerriteApp, LOOP_PAD_SIZES, PITCH_RANGES, PadMode, format_time};
use crate::theme;
use crate::waveform::OverviewWaveform;
use crate::widgets::{self, SECONDS_PER_TURN};

const TRANSPORT_H: f32 = 40.0;

impl FerriteApp {
    pub(crate) fn deck_view(&mut self, ui: &mut egui::Ui, deck: usize) {
        let deck_rect = ui.max_rect();
        let color = theme::DECK_COLORS[deck];
        let mirrored = deck == 1;

        self.deck_header(ui, deck);
        ui.add_space(4.0);

        // Overview waveform.
        let snap = self.snapshots[deck];
        let duration = self.decks[deck]
            .track
            .as_ref()
            .map_or(0.0, |t| t.duration_secs());
        let peaks = self.decks[deck]
            .track
            .as_ref()
            .map_or(&[][..], |t| t.waveform());
        if let Some(seconds) = (OverviewWaveform {
            peaks,
            duration,
            position: snap.position,
            cue: snap.cue,
            hot_cues: &snap.hot_cues,
            active_loop: snap.active_loop,
            color,
        })
        .show(ui, 34.0)
        {
            self.send(Command::Seek { deck, seconds });
        }

        // Time / pitch info line.
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format_time(snap.position))
                    .monospace()
                    .size(15.0),
            );
            ui.label(
                RichText::new(format!(
                    "-{}",
                    format_time((duration - snap.position).max(0.0))
                ))
                .monospace()
                .color(theme::TEXT_DIM),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let range = self.decks[deck].pitch_range;
                if ui
                    .small_button(format!("±{:.0}%", range * 100.0))
                    .on_hover_text("Pitch range")
                    .clicked()
                {
                    let next = PITCH_RANGES
                        .iter()
                        .position(|r| *r == range)
                        .map_or(0, |i| (i + 1) % PITCH_RANGES.len());
                    let pitch = self.pitch(deck);
                    self.decks[deck].pitch_range = PITCH_RANGES[next];
                    self.set_pitch(deck, pitch.clamp(-PITCH_RANGES[next], PITCH_RANGES[next]));
                }
                ui.label(
                    RichText::new(format!("{:+.2}%", self.pitch(deck) * 100.0))
                        .monospace()
                        .color(theme::TEXT_DIM),
                );
            });
        });
        ui.add_space(2.0);

        // Body: pads | jog | pitch (mirrored for deck B).
        let body_h = (ui.available_height() - TRANSPORT_H - 8.0).max(80.0);
        let jog_d = body_h.min(ui.available_width() * 0.4).min(210.0);
        let pitch_w = 46.0;
        let pads_w = (ui.available_width() - jog_d - pitch_w - 24.0).max(120.0);

        ui.horizontal(|ui| {
            ui.set_height(body_h);
            let mut parts: [u8; 3] = [0, 1, 2];
            if mirrored {
                parts.reverse();
            }
            for part in parts {
                match part {
                    0 => {
                        ui.allocate_ui_with_layout(
                            vec2(pads_w, body_h),
                            Layout::top_down(Align::Min),
                            |ui| self.deck_pads(ui, deck, pads_w),
                        );
                    }
                    1 => {
                        ui.vertical(|ui| {
                            ui.add_space(((body_h - jog_d) * 0.5).max(0.0));
                            self.deck_jog(ui, deck, jog_d);
                        });
                    }
                    _ => {
                        ui.allocate_ui_with_layout(
                            vec2(pitch_w, body_h),
                            Layout::top_down(Align::Center),
                            |ui| self.deck_pitch(ui, deck, body_h),
                        );
                    }
                }
            }
        });

        ui.add_space(4.0);
        self.deck_transport(ui, deck);

        self.deck_drop_zone(ui, deck, deck_rect);
    }

    fn deck_header(&mut self, ui: &mut egui::Ui, deck: usize) {
        let color = theme::DECK_COLORS[deck];
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            let badge = widgets::flat_button(
                ui,
                vec2(26.0, 26.0),
                theme::DECK_NAMES[deck],
                Some(color),
                15.0,
            )
            .on_hover_text("Load a track…");
            if badge.clicked() {
                self.open_file_dialog(deck, &ctx);
            }

            let bpm_text = match self.effective_bpm(deck) {
                Some(bpm) => format!("{bpm:.2}"),
                None => "---.--".to_owned(),
            };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new("BPM").size(10.0).color(theme::TEXT_DIM));
                ui.label(RichText::new(bpm_text).size(24.0).strong().color(color));
                if self.decks[deck].track.is_some()
                    && widgets::flat_button(ui, vec2(44.0, 18.0), "EJECT", None, 9.0)
                        .on_hover_text("Unload the track (deck must be paused)")
                        .clicked()
                {
                    self.eject(deck);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let d = &self.decks[deck];
                    match (&d.loading, &d.track) {
                        (Some(path), _) => {
                            ui.spinner();
                            ui.label(format!("Loading {}…", crate::app::file_name(path)));
                        }
                        (None, Some(track)) => {
                            if let Some(artist) = &track.artist {
                                ui.label(RichText::new(artist).color(theme::TEXT_DIM));
                                ui.label(RichText::new("-").color(theme::TEXT_DIM));
                            }
                            ui.add(
                                egui::Label::new(RichText::new(&track.title).strong().size(15.0))
                                    .truncate(),
                            );
                        }
                        (None, None) => {
                            ui.label(
                                RichText::new("Drop a track here or click the deck letter")
                                    .color(theme::TEXT_DIM),
                            );
                        }
                    }
                });
            });
        });
    }

    fn deck_pads(&mut self, ui: &mut egui::Ui, deck: usize, width: f32) {
        let spacing = 6.0;
        ui.spacing_mut().item_spacing = vec2(spacing, spacing);

        // Mode tabs.
        ui.horizontal(|ui| {
            for (mode, label) in [(PadMode::HotCues, "HOT CUES"), (PadMode::Loops, "LOOPS")] {
                let active = self.decks[deck].pad_mode == mode;
                let lit = active.then_some(theme::DECK_COLORS[deck].gamma_multiply(0.7));
                if widgets::flat_button(ui, vec2(80.0, 20.0), label, lit, 10.0).clicked() {
                    self.decks[deck].pad_mode = mode;
                }
            }
        });

        let pad_w = ((width - spacing * 3.0) / 4.0).max(30.0);
        let pad_h = 34.0;
        let has_track = self.decks[deck].track.is_some();
        let snap = self.snapshots[deck];

        for row in 0..2 {
            ui.horizontal(|ui| {
                for col in 0..4 {
                    let slot = row * 4 + col;
                    match self.decks[deck].pad_mode {
                        PadMode::HotCues => {
                            let color = theme::HOT_CUE_COLORS[slot % HOT_CUES];
                            let set = snap.hot_cues[slot].is_some();
                            let label = format!("Cue {}", slot + 1);
                            let r =
                                widgets::pad(ui, vec2(pad_w, pad_h), &label, color, set, has_track)
                                    .on_hover_text("Click: set / jump · Right-click: delete");
                            if r.clicked() {
                                self.send(Command::HotCue { deck, slot });
                            }
                            if r.secondary_clicked() {
                                self.send(Command::DeleteHotCue { deck, slot });
                            }
                        }
                        PadMode::Loops => {
                            let beats = LOOP_PAD_SIZES[slot];
                            let active = snap.active_loop.is_some_and(|(s, e)| {
                                self.beats_between(deck, s, e)
                                    .is_some_and(|b| (b - beats).abs() < 0.01)
                            });
                            let r = widgets::pad(
                                ui,
                                vec2(pad_w, pad_h),
                                &beat_label(beats),
                                Color32::from_rgb(90, 220, 110),
                                active,
                                has_track,
                            );
                            if r.clicked() {
                                if active {
                                    self.send(Command::ExitLoop { deck });
                                } else {
                                    self.send(Command::ExitLoop { deck });
                                    self.send(Command::AutoLoop { deck, beats });
                                    self.decks[deck].loop_beats = beats;
                                }
                            }
                        }
                    }
                }
            });
        }

        // Loop controls.
        ui.add_space(2.0);
        widgets::caption(ui, "LOOP");
        ui.horizontal(|ui| {
            let small = vec2(((width - spacing * 4.0) / 5.0).max(26.0), 28.0);
            let looping = snap.active_loop.is_some();
            if widgets::flat_button(ui, small, "IN", None, 12.0).clicked() {
                self.send(Command::LoopIn { deck });
            }
            let out_lit = looping.then_some(Color32::from_rgb(60, 170, 90));
            if widgets::flat_button(ui, small, "OUT", out_lit, 12.0).clicked() {
                self.send(Command::LoopOut { deck });
            }
            let beats = self.decks[deck].loop_beats;
            if widgets::flat_button(ui, small, "‹", None, 14.0).clicked() {
                self.resize_loop(deck, (beats / 2.0).max(1.0 / 32.0));
            }
            let lit = looping.then_some(Color32::from_rgb(60, 170, 90));
            if widgets::flat_button(ui, small, &beat_label(beats), lit, 13.0)
                .on_hover_text("Auto loop")
                .clicked()
            {
                if looping {
                    self.send(Command::ExitLoop { deck });
                } else {
                    self.send(Command::AutoLoop { deck, beats });
                }
            }
            if widgets::flat_button(ui, small, "›", None, 14.0).clicked() {
                self.resize_loop(deck, (beats * 2.0).min(64.0));
            }
        });
    }

    fn resize_loop(&mut self, deck: usize, beats: f64) {
        self.decks[deck].loop_beats = beats;
        if self.snapshots[deck].active_loop.is_some() {
            self.send(Command::AutoLoop { deck, beats });
        }
    }

    fn beats_between(&self, deck: usize, start: f64, end: f64) -> Option<f64> {
        let grid = self.decks[deck].track.as_ref()?.beat_grid()?;
        Some((end - start) / grid.beat_secs())
    }

    fn deck_jog(&mut self, ui: &mut egui::Ui, deck: usize, diameter: f32) {
        let snap = self.snapshots[deck];
        let duration = self.decks[deck]
            .track
            .as_ref()
            .map_or(0.0, |t| t.duration_secs());
        let progress = if duration > 0.0 {
            (snap.position / duration) as f32
        } else {
            0.0
        };
        let jog = widgets::jog_wheel(
            ui,
            diameter,
            snap.position,
            progress,
            theme::DECK_COLORS[deck],
            theme::DECK_NAMES[deck],
            &format_time(snap.position),
        );
        if jog.dragging {
            if snap.playing {
                // Nudge: spinning the platter speeds up / slows down.
                let bend = (jog.delta * 2.5).clamp(-0.2, 0.2);
                self.send(Command::SetBend { deck, bend });
                self.decks[deck].bending = true;
            } else if jog.delta != 0.0 {
                // Paused: scrub through the track.
                let seconds = f64::from(jog.delta / TAU) * SECONDS_PER_TURN;
                self.send(Command::SeekRelative { deck, seconds });
            }
        }
        if (jog.released || !jog.dragging) && self.decks[deck].bending {
            self.send(Command::SetBend { deck, bend: 0.0 });
            self.decks[deck].bending = false;
        }
    }

    fn deck_pitch(&mut self, ui: &mut egui::Ui, deck: usize, height: f32) {
        widgets::caption(ui, "PITCH");
        let slider_h = (height - 90.0).max(60.0);
        ui.spacing_mut().slider_width = slider_h;
        let response = ui.add(
            egui::Slider::new(&mut self.decks[deck].pitch_fader, -1.0..=1.0)
                .vertical()
                .show_value(false),
        );
        if response.changed() {
            let pitch = self.pitch(deck);
            self.send(Command::SetPitch { deck, pitch });
        }
        if response.double_clicked() || ui.small_button("0").on_hover_text("Reset pitch").clicked()
        {
            self.set_pitch(deck, 0.0);
        }
        // Pitch bend buttons, active while held.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let minus = widgets::flat_button(ui, vec2(20.0, 20.0), "−", None, 13.0);
            let plus = widgets::flat_button(ui, vec2(20.0, 20.0), "+", None, 13.0);
            let bend = if minus.is_pointer_button_down_on() {
                -0.04
            } else if plus.is_pointer_button_down_on() {
                0.04
            } else {
                0.0
            };
            if bend != 0.0 {
                self.send(Command::SetBend { deck, bend });
                self.decks[deck].bending = true;
            }
        });
    }

    fn deck_transport(&mut self, ui: &mut egui::Ui, deck: usize) {
        let color = theme::DECK_COLORS[deck];
        let playing = self.snapshots[deck].playing;
        ui.horizontal(|ui| {
            let w = ((ui.available_width() - 12.0) / 3.0).clamp(50.0, 110.0);
            let size = vec2(w, TRANSPORT_H - 4.0);
            if deck == 1 {
                ui.add_space(ui.available_width() - w * 3.0 - 12.0);
            }
            if widgets::flat_button(ui, size, "CUE", None, 14.0).clicked() {
                self.send(Command::Cue { deck });
            }
            if widgets::play_button(ui, size, playing, color).clicked() {
                self.send(Command::TogglePlay { deck });
            }
            if widgets::flat_button(ui, size, "SYNC", None, 14.0)
                .on_hover_text("Match tempo and beats to the other deck")
                .clicked()
            {
                self.sync(deck);
            }
        });
    }

    /// Accepts tracks dragged from the browser.
    fn deck_drop_zone(&mut self, ui: &mut egui::Ui, deck: usize, rect: egui::Rect) {
        if !egui::DragAndDrop::has_payload_of_type::<DraggedTrack>(ui.ctx()) {
            return;
        }
        let response = ui.interact(rect, egui::Id::unique(("deck_drop", deck)), Sense::hover());
        if response.contains_pointer() {
            ui.painter().rect_stroke(
                rect.shrink(1.0),
                6.0,
                Stroke::new(2.0, theme::DECK_COLORS[deck]),
                StrokeKind::Inside,
            );
        }
        if let Some(payload) = response.dnd_release_payload::<DraggedTrack>() {
            let ctx = ui.ctx().clone();
            self.load_file(deck, payload.0.clone(), &ctx);
        }
    }
}

fn beat_label(beats: f64) -> String {
    if beats >= 1.0 {
        format!("{beats:.0}")
    } else {
        format!("1/{:.0}", 1.0 / beats)
    }
}
