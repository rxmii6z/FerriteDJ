//! One deck: header, overview waveform, mode buttons, performance pads,
//! effects, jog wheel, pitch and transport. Deck B is laid out as a mirror
//! image of deck A.

use std::f32::consts::TAU;

use eframe::egui::{
    self, Align, Color32, Layout, Response, RichText, Sense, Stroke, StrokeKind, vec2,
};
use ferrite_core::{BeatGrid, Command, EffectKind, FX_SLOTS, FxTarget, HOT_CUES, KeyMatch};

use crate::app::{
    DraggedTrack, FerriteApp, JUMP_SIZES, KEYCUE_SHIFTS, LOOP_PAD_SIZES, PITCH_RANGES, PadPage,
    ROLL_SIZES, format_time,
};
use crate::theme;
use crate::waveform::OverviewWaveform;
use crate::widgets::{self, SECONDS_PER_TURN};

const TRANSPORT_H: f32 = 36.0;
const LOOP_GREEN: Color32 = Color32::from_rgb(60, 170, 90);

/// Press / release edges of a held control.
fn edges(response: &Response, held: bool) -> (bool, bool) {
    let down = response.is_pointer_button_down_on();
    (down && !held, !down && held)
}

impl FerriteApp {
    pub(crate) fn deck_view(&mut self, ui: &mut egui::Ui, deck: usize) {
        let deck_rect = ui.max_rect();
        let color = theme::DECK_COLORS[deck];
        let mirrored = deck == 1;
        ui.spacing_mut().item_spacing.y = 4.0;

        self.deck_header(ui, deck);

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
        .show(ui, 30.0)
        {
            self.send(Command::Seek { deck, seconds });
        }

        self.deck_info_line(ui, deck, duration);
        self.deck_modes(ui, deck);

        // Body: pads | jog | pitch (mirrored for deck B).
        let body_h = (ui.available_height() - TRANSPORT_H - 6.0).max(80.0);
        let jog_d = body_h.min(ui.available_width() * 0.36).min(200.0);
        let pitch_w = 46.0;
        let pads_w = (ui.available_width() - jog_d - pitch_w - 24.0).max(140.0);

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
                            |ui| {
                                self.deck_pads(ui, deck, pads_w);
                                ui.add_space(2.0);
                                self.deck_fx(ui, deck, pads_w);
                            },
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
                ui.label(RichText::new(bpm_text).size(22.0).strong().color(color));

                // Key, coloured by how it fits the other deck.
                if let Some(key) = self.current_key(deck) {
                    let fit = self.current_key(1 - deck).map(|other| key.matches(other));
                    let key_color = match fit {
                        Some(KeyMatch::Same | KeyMatch::Compatible) => {
                            Color32::from_rgb(90, 220, 110)
                        }
                        Some(KeyMatch::Clash) => Color32::from_rgb(255, 110, 90),
                        None => theme::TEXT,
                    };
                    let text = self.key_text(key);
                    ui.label(RichText::new(text).size(16.0).strong().color(key_color))
                        .on_hover_text(format!(
                            "Key {} ({}){}",
                            key.name(),
                            key.camelot(),
                            match fit {
                                Some(KeyMatch::Same) => " — same key as the other deck",
                                Some(KeyMatch::Compatible) => " — compatible with the other deck",
                                Some(KeyMatch::Clash) => " — clashes with the other deck",
                                None => "",
                            }
                        ));
                }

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
                                egui::Label::new(RichText::new(&track.title).strong().size(14.0))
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

    /// Time, grid editing and pitch read-out.
    fn deck_info_line(&mut self, ui: &mut egui::Ui, deck: usize, duration: f64) {
        let snap = self.snapshots[deck];
        ui.horizontal(|ui| {
            let remaining = self.settings.show_remaining;
            let (main, other) = if remaining {
                (
                    format!("-{}", format_time(duration - snap.position)),
                    format_time(snap.position),
                )
            } else {
                (
                    format_time(snap.position),
                    format!("-{}", format_time(duration - snap.position)),
                )
            };
            let time = ui
                .add(
                    egui::Label::new(RichText::new(main).monospace().size(15.0))
                        .sense(Sense::click()),
                )
                .on_hover_text("Click: elapsed / remaining");
            if time.clicked() {
                self.settings.show_remaining = !remaining;
            }
            ui.label(RichText::new(other).monospace().color(theme::TEXT_DIM));
            if let Some(slip) = snap.slip {
                ui.label(
                    RichText::new(format!("SLIP {}", format_time(slip)))
                        .monospace()
                        .size(10.0)
                        .color(theme::ACCENT),
                );
            }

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
                ui.add_space(6.0);
                self.grid_buttons(ui, deck);
            });
        });
    }

    fn grid_buttons(&mut self, ui: &mut egui::Ui, deck: usize) {
        let Some(grid) = self.decks[deck].grid else {
            return;
        };
        let position = self.snapshots[deck].position;
        let size = vec2(26.0, 16.0);
        ui.spacing_mut().item_spacing.x = 2.0;
        let mut new = None;
        // Laid out right to left.
        if widgets::flat_button(ui, size, "/2", None, 9.0)
            .on_hover_text("Halve the BPM")
            .clicked()
        {
            new = Some(BeatGrid {
                bpm: grid.bpm / 2.0,
                ..grid
            });
        }
        if widgets::flat_button(ui, size, "x2", None, 9.0)
            .on_hover_text("Double the BPM")
            .clicked()
        {
            new = Some(BeatGrid {
                bpm: grid.bpm * 2.0,
                ..grid
            });
        }
        if widgets::flat_button(ui, size, ">", None, 9.0)
            .on_hover_text("Move the beat grid later (10 ms)")
            .clicked()
        {
            new = Some(BeatGrid {
                first_beat_secs: grid.first_beat_secs + 0.01,
                ..grid
            });
        }
        if widgets::flat_button(ui, size, "SET", None, 9.0)
            .on_hover_text("Put a downbeat at the play head")
            .clicked()
        {
            let beat = grid.beat_secs();
            new = Some(BeatGrid {
                first_beat_secs: position.rem_euclid(beat * 4.0),
                ..grid
            });
        }
        if widgets::flat_button(ui, size, "<", None, 9.0)
            .on_hover_text("Move the beat grid earlier (10 ms)")
            .clicked()
        {
            new = Some(BeatGrid {
                first_beat_secs: grid.first_beat_secs - 0.01,
                ..grid
            });
        }
        widgets::caption(ui, "GRID");
        if let Some(grid) = new
            && (40.0..=300.0).contains(&grid.bpm)
        {
            self.set_grid(deck, grid);
        }
    }

    /// Key lock, key shift, slip, vinyl, reverse, brake and quantize.
    fn deck_modes(&mut self, ui: &mut egui::Ui, deck: usize) {
        let color = theme::DECK_COLORS[deck];
        let lit = |on: bool| on.then_some(color.gamma_multiply(0.75));
        let h = 20.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let d = &self.decks[deck];
            let (keylock, slip, vinyl, quantize) = (d.keylock, d.slip, d.vinyl, d.quantize);
            let reverse = self.snapshots[deck].reverse;

            if widgets::flat_button(ui, vec2(54.0, h), "KEYLOCK", lit(keylock), 9.0)
                .on_hover_text("Keep the key when the tempo changes")
                .clicked()
            {
                self.decks[deck].keylock = !keylock;
                self.send(Command::SetKeylock { deck, on: !keylock });
            }
            let shift = self.decks[deck].key_shift;
            if widgets::flat_button(ui, vec2(20.0, h), "-", None, 11.0)
                .on_hover_text("Key down a semitone")
                .clicked()
            {
                self.set_key_shift(deck, shift - 1);
            }
            let key_label = if shift == 0 {
                "KEY".to_owned()
            } else {
                format!("{shift:+}")
            };
            let key_button =
                widgets::flat_button(ui, vec2(30.0, h), &key_label, lit(shift != 0), 9.0)
                    .on_hover_text("Click: reset the key · Right-click: match the other deck");
            if key_button.clicked() {
                self.set_key_shift(deck, 0);
            }
            if key_button.secondary_clicked() {
                self.match_key(deck);
            }
            if widgets::flat_button(ui, vec2(20.0, h), "+", None, 11.0)
                .on_hover_text("Key up a semitone")
                .clicked()
            {
                self.set_key_shift(deck, shift + 1);
            }
            if widgets::flat_button(ui, vec2(42.0, h), "MATCH", None, 9.0)
                .on_hover_text("Shift the key to match the other deck")
                .clicked()
            {
                self.match_key(deck);
            }
            ui.add_space(6.0);
            if widgets::flat_button(ui, vec2(36.0, h), "SLIP", lit(slip), 9.0)
                .on_hover_text("Scratch, loops and reverse return to where the track would be")
                .clicked()
            {
                self.decks[deck].slip = !slip;
                self.send(Command::SetSlip { deck, on: !slip });
            }
            if widgets::flat_button(ui, vec2(42.0, h), "VINYL", lit(vinyl), 9.0)
                .on_hover_text("Jog wheel: scratch (on) or nudge (off)")
                .clicked()
            {
                self.decks[deck].vinyl = !vinyl;
            }
            if widgets::flat_button(ui, vec2(32.0, h), "REV", lit(reverse), 9.0)
                .on_hover_text("Play backwards")
                .clicked()
            {
                self.send(Command::SetReverse { deck, on: !reverse });
            }
            if widgets::flat_button(ui, vec2(44.0, h), "BRAKE", None, 9.0)
                .on_hover_text("Slow down to a stop like a turntable")
                .clicked()
            {
                self.send(Command::Brake { deck });
            }
            if widgets::flat_button(ui, vec2(22.0, h), "Q", lit(quantize), 9.0)
                .on_hover_text("Quantize: cues, loops and jumps stay on the beat")
                .clicked()
            {
                self.decks[deck].quantize = !quantize;
                self.send(Command::SetQuantize {
                    deck,
                    on: !quantize,
                });
            }
        });
    }

    fn deck_pads(&mut self, ui: &mut egui::Ui, deck: usize, width: f32) {
        let spacing = 5.0;
        ui.spacing_mut().item_spacing = vec2(spacing, spacing);
        let color = theme::DECK_COLORS[deck];

        // Page tabs.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let tab_w = ((width - 3.0 * 5.0) / 6.0).max(30.0);
            for page in PadPage::ALL {
                let active = self.decks[deck].pad_page == page;
                let lit = active.then_some(color.gamma_multiply(0.7));
                if widgets::flat_button(ui, vec2(tab_w, 18.0), page.label(), lit, 9.0).clicked() {
                    self.decks[deck].pad_page = page;
                }
            }
        });

        let pad_w = ((width - spacing * 3.0) / 4.0).max(30.0);
        let pad_h = 30.0;
        let has_track = self.decks[deck].track.is_some();
        let snap = self.snapshots[deck];
        let page = self.decks[deck].pad_page;

        for row in 0..2 {
            ui.horizontal(|ui| {
                for col in 0..4 {
                    let slot = row * 4 + col;
                    let size = vec2(pad_w, pad_h);
                    match page {
                        PadPage::HotCues => {
                            let color = theme::HOT_CUE_COLORS[slot % HOT_CUES];
                            let set = snap.hot_cues[slot].is_some();
                            let label = format!("Cue {}", slot + 1);
                            let r = widgets::pad(ui, size, &label, color, set, has_track)
                                .on_hover_text("Click: set / jump · Right-click: delete");
                            if r.clicked() {
                                self.send(Command::HotCue { deck, slot });
                            }
                            if r.secondary_clicked() {
                                self.send(Command::DeleteHotCue { deck, slot });
                            }
                        }
                        PadPage::Loop => {
                            let beats = LOOP_PAD_SIZES[slot];
                            let active = !snap.rolling
                                && snap.active_loop.is_some_and(|(s, e)| {
                                    self.beats_between(deck, s, e)
                                        .is_some_and(|b| (b - beats).abs() < 0.01)
                                });
                            let r = widgets::pad(
                                ui,
                                size,
                                &beat_label(beats),
                                Color32::from_rgb(90, 220, 110),
                                active,
                                has_track,
                            );
                            if r.clicked() {
                                self.send(Command::ExitLoop { deck });
                                if !active {
                                    self.send(Command::AutoLoop { deck, beats });
                                    self.decks[deck].loop_beats = beats;
                                }
                            }
                        }
                        PadPage::Roll => {
                            let beats = ROLL_SIZES[slot];
                            let held = self.decks[deck].held_pad == Some(slot);
                            let r = widgets::pad(
                                ui,
                                size,
                                &beat_label(beats),
                                Color32::from_rgb(60, 200, 200),
                                held,
                                has_track,
                            )
                            .on_hover_text("Hold: loop roll");
                            let (pressed, released) = edges(&r, held);
                            if pressed {
                                self.decks[deck].held_pad = Some(slot);
                                self.send(Command::LoopRoll {
                                    deck,
                                    beats,
                                    on: true,
                                });
                            } else if released {
                                self.decks[deck].held_pad = None;
                                self.send(Command::LoopRoll {
                                    deck,
                                    beats,
                                    on: false,
                                });
                            }
                        }
                        PadPage::Jump => {
                            let beats = JUMP_SIZES[slot];
                            let label = format!(
                                "{}{}",
                                if beats < 0.0 { "-" } else { "+" },
                                beat_label(beats.abs())
                            );
                            let r = widgets::pad(
                                ui,
                                size,
                                &label,
                                Color32::from_rgb(240, 200, 60),
                                false,
                                has_track,
                            );
                            if r.clicked() {
                                self.send(Command::BeatJump { deck, beats });
                            }
                        }
                        PadPage::Sampler => {
                            let held = self.decks[deck].held_pad == Some(slot);
                            let name = self.sampler_names.get(slot).cloned().unwrap_or_default();
                            let playing = self.sampler_playing(slot);
                            let r = widgets::pad(
                                ui,
                                size,
                                &name,
                                theme::PAD_COLORS[ferrite_core::sampler::kit_category(slot)],
                                playing,
                                true,
                            );
                            let (pressed, released) = edges(&r, held);
                            if pressed {
                                self.decks[deck].held_pad = Some(slot);
                                self.send(Command::SamplerPress(slot));
                            } else if released {
                                self.decks[deck].held_pad = None;
                                self.send(Command::SamplerRelease(slot));
                            }
                        }
                        PadPage::KeyCue => {
                            let shift = KEYCUE_SHIFTS[slot];
                            let active = self.decks[deck].key_shift == shift;
                            let label = if shift == 0 {
                                "Cue1 0".to_owned()
                            } else {
                                format!("Cue1 {shift:+}")
                            };
                            let r = widgets::pad(
                                ui,
                                size,
                                &label,
                                Color32::from_rgb(190, 120, 255),
                                active,
                                has_track,
                            )
                            .on_hover_text("Jump to hot cue 1 (or the cue) at another key");
                            if r.clicked() {
                                self.set_key_shift(deck, shift);
                                if snap.hot_cues[0].is_some() {
                                    self.send(Command::HotCue { deck, slot: 0 });
                                } else {
                                    self.send(Command::Seek {
                                        deck,
                                        seconds: snap.cue,
                                    });
                                    self.send(Command::Play { deck });
                                }
                            }
                        }
                    }
                }
            });
        }

        // Loop controls.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let small = vec2(((width - 3.0 * 6.0) / 7.0).max(24.0), 24.0);
            let looping = snap.active_loop.is_some();
            if widgets::flat_button(ui, small, "IN", None, 11.0).clicked() {
                self.send(Command::LoopIn { deck });
            }
            let out_lit = looping.then_some(LOOP_GREEN);
            if widgets::flat_button(ui, small, "OUT", out_lit, 11.0).clicked() {
                self.send(Command::LoopOut { deck });
            }
            let beats = self.decks[deck].loop_beats;
            if widgets::flat_button(ui, small, "/2", None, 11.0).clicked() {
                self.resize_loop(deck, (beats / 2.0).max(1.0 / 32.0));
            }
            if widgets::flat_button(
                ui,
                small,
                &beat_label(beats),
                looping.then_some(LOOP_GREEN),
                12.0,
            )
            .on_hover_text("Auto loop")
            .clicked()
            {
                if looping {
                    self.send(Command::ExitLoop { deck });
                } else {
                    self.send(Command::AutoLoop { deck, beats });
                }
            }
            if widgets::flat_button(ui, small, "x2", None, 11.0).clicked() {
                self.resize_loop(deck, (beats * 2.0).min(64.0));
            }
            if widgets::flat_button(ui, small, "RELOOP", None, 8.0)
                .on_hover_text("Restart the last loop")
                .clicked()
            {
                self.send(Command::Reloop { deck });
            }
            let mv = widgets::flat_button(ui, small, "MOVE", None, 8.0)
                .on_hover_text("Click: move the loop forward one beat · Right-click: back");
            if mv.clicked() {
                self.send(Command::MoveLoop { deck, beats: 1.0 });
            }
            if mv.secondary_clicked() {
                self.send(Command::MoveLoop { deck, beats: -1.0 });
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
        let grid = self.decks[deck].grid?;
        Some((end - start) / grid.beat_secs())
    }

    /// Three effect slots: effect choice, on/off and two parameters.
    fn deck_fx(&mut self, ui: &mut egui::Ui, deck: usize, width: f32) {
        let color = theme::DECK_COLORS[deck];
        for slot in 0..FX_SLOTS {
            let target = FxTarget::Deck(deck);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let fx = self.decks[deck].fx[slot];
                if let Some(kind) = effect_combo(ui, ("fx", deck, slot), fx.kind, 84.0) {
                    self.set_fx_kind(target, slot, kind);
                }
                let lit = fx.on.then_some(color.gamma_multiply(0.75));
                if widgets::flat_button(ui, vec2(30.0, 20.0), "ON", lit, 9.0).clicked()
                    && fx.kind.is_some()
                {
                    self.decks[deck].fx[slot].on = !fx.on;
                    self.send(Command::SetEffectEnabled {
                        target,
                        slot,
                        on: !fx.on,
                    });
                }
                let names = fx.kind.map_or(["", ""], EffectKind::param_names);
                let slider_w = ((width - 84.0 - 30.0 - 8.0 * 4.0) / 2.0 - 34.0).max(30.0);
                for (index, name) in names.iter().enumerate() {
                    widgets::caption(ui, if name.is_empty() { "-" } else { name });
                    ui.spacing_mut().slider_width = slider_w;
                    let value = &mut self.decks[deck].fx[slot].params[index];
                    let r = ui.add_enabled(
                        fx.kind.is_some(),
                        egui::Slider::new(value, 0.0..=1.0).show_value(false),
                    );
                    if r.changed() {
                        let value = *value;
                        self.send(Command::SetEffectParam {
                            target,
                            slot,
                            index,
                            value,
                        });
                    }
                }
            });
        }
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
        let label = if self.decks[deck].vinyl {
            theme::DECK_NAMES[deck].to_owned()
        } else {
            format!("{} CD", theme::DECK_NAMES[deck])
        };
        let jog = widgets::jog_wheel(
            ui,
            diameter,
            snap.position,
            progress,
            theme::DECK_COLORS[deck],
            &label,
            &format_time(snap.position),
        );
        let dt = f64::from(ui.input(|i| i.stable_dt)).max(1e-3);
        let has_track = self.decks[deck].track.is_some();

        if self.decks[deck].vinyl && jog.touched && has_track {
            // Hand on the record: the platter follows the hand.
            let speed = f64::from(jog.delta / TAU) * SECONDS_PER_TURN / dt;
            self.send(Command::Scratch {
                deck,
                speed: Some(speed as f32),
            });
            self.decks[deck].scratching = true;
            ui.ctx().request_repaint();
            return;
        }
        if self.decks[deck].scratching {
            self.send(Command::Scratch { deck, speed: None });
            self.decks[deck].scratching = false;
        }
        if jog.dragging {
            if snap.playing {
                // Nudge: spinning the platter speeds up / slows down.
                self.decks[deck].bend_request = (jog.delta * 2.5).clamp(-0.2, 0.2);
            } else if jog.delta != 0.0 {
                // Paused: scrub through the track.
                let seconds = f64::from(jog.delta / TAU) * SECONDS_PER_TURN;
                self.send(Command::SeekRelative { deck, seconds });
            }
        }
    }

    fn deck_pitch(&mut self, ui: &mut egui::Ui, deck: usize, height: f32) {
        widgets::caption(ui, "PITCH");
        let slider_h = (height - 80.0).max(60.0);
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
            let minus = widgets::flat_button(ui, vec2(20.0, 20.0), "-", None, 13.0);
            let plus = widgets::flat_button(ui, vec2(20.0, 20.0), "+", None, 13.0);
            if minus.is_pointer_button_down_on() {
                self.decks[deck].bend_request = -0.04;
            } else if plus.is_pointer_button_down_on() {
                self.decks[deck].bend_request = 0.04;
            }
        });
    }

    fn deck_transport(&mut self, ui: &mut egui::Ui, deck: usize) {
        let color = theme::DECK_COLORS[deck];
        let playing = self.snapshots[deck].playing;
        ui.horizontal(|ui| {
            let w = ((ui.available_width() - 18.0) / 4.0).clamp(50.0, 100.0);
            let size = vec2(w, TRANSPORT_H - 4.0);
            if deck == 1 {
                ui.add_space(ui.available_width() - w * 4.0 - 18.0);
            }
            let cue = widgets::flat_button(ui, size, "CUE", None, 14.0)
                .on_hover_text("Playing: back to cue · Paused: set cue · Held on the cue: preview");
            let (pressed, released) = edges(&cue, self.decks[deck].cue_held);
            if pressed {
                self.decks[deck].cue_held = true;
                self.send(Command::CueDown { deck });
            } else if released {
                self.decks[deck].cue_held = false;
                self.send(Command::CueUp { deck });
            }
            if widgets::play_button(ui, size, playing, color).clicked() {
                self.send(Command::TogglePlay { deck });
            }
            if widgets::flat_button(ui, size, "STOP", None, 13.0)
                .on_hover_text("Stop and return to the cue point")
                .clicked()
            {
                self.send(Command::Stop { deck });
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

/// Effect picker. Returns `Some(choice)` when the user picked something.
pub(crate) fn effect_combo(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    current: Option<EffectKind>,
    width: f32,
) -> Option<Option<EffectKind>> {
    let mut picked = None;
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .selected_text(current.map_or("No effect", EffectKind::name))
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(current.is_none(), "No effect")
                .clicked()
            {
                picked = Some(None);
            }
            for kind in EffectKind::ALL {
                if ui
                    .selectable_label(current == Some(kind), kind.name())
                    .clicked()
                {
                    picked = Some(Some(kind));
                }
            }
        });
    picked
}

pub(crate) fn beat_label(beats: f64) -> String {
    if beats >= 1.0 {
        format!("{beats:.0}")
    } else {
        format!("1/{:.0}", 1.0 / beats)
    }
}
