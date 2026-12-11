//! Decks. Each deck has an info panel in the band above the rhythm view
//! (cover, title, BPM, key, time, beat counter, overview waveform) and a
//! body laid out like a controller, deck B being the mirror image of deck A:
//!
//! ```text
//! ┌──────────── effects (3 slots) ────────────┐
//! │ pitch │      jog wheel      │  key / modes │
//! │       │                     │  grid / loop │
//! ├ transport ┬───────── pads ────────────────┤
//! └───────────┴───────────────────────────────┘
//! ```

use std::f32::consts::TAU;

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Rect, Response, RichText, Sense, Stroke,
    StrokeKind, pos2, vec2,
};
use ferrite_core::{BeatGrid, Command, EffectKind, FX_SLOTS, FxTarget, HOT_CUES, KeyMatch};

use crate::app::{
    DraggedTrack, FerriteApp, JUMP_SIZES, KEYCUE_SHIFTS, LOOP_PAD_SIZES, PITCH_RANGES, PadPage,
    ROLL_SIZES, format_time,
};
use crate::theme;
use crate::waveform::OverviewWaveform;
use crate::widgets::{self, SECONDS_PER_TURN, child};

const LOOP_GREEN: Color32 = Color32::from_rgb(60, 170, 90);
const MATCH_GREEN: Color32 = Color32::from_rgb(90, 220, 110);
const CLASH_RED: Color32 = Color32::from_rgb(255, 110, 90);
const ROW_H: f32 = 22.0;

/// Press / release edges of a held control.
fn edges(response: &Response, held: bool) -> (bool, bool) {
    let down = response.is_pointer_button_down_on();
    (down && !held, !down && held)
}

impl FerriteApp {
    // ------------------------------------------------------------ deck body

    pub(crate) fn deck_view(&mut self, ui: &mut egui::Ui, deck: usize, rect: Rect) {
        let mirrored = deck == 1;
        let gap = 8.0;
        let fx_h = 66.0;
        let bottom_h = (rect.height() * 0.3).clamp(96.0, 130.0);

        let fx = Rect::from_min_size(rect.min, vec2(rect.width(), fx_h));
        let bottom = Rect::from_min_max(pos2(rect.left(), rect.bottom() - bottom_h), rect.max);
        let middle = Rect::from_min_max(
            pos2(rect.left(), fx.bottom() + gap),
            pos2(rect.right(), bottom.top() - gap),
        );

        self.deck_fx(ui, deck, fx);

        let pitch_w = 58.0;
        let controls_w = (middle.width() * 0.42).clamp(210.0, 290.0);
        let jog_w = (middle.width() - pitch_w - controls_w - 2.0 * gap).max(60.0);
        let [pitch, jog, controls] =
            widgets::split(middle, [pitch_w, jog_w, controls_w], gap, mirrored);
        self.deck_pitch(ui, deck, pitch);
        let diameter = jog.width().min(jog.height());
        let jog_rect = Rect::from_center_size(jog.center(), egui::Vec2::splat(diameter));
        child(ui, jog_rect, Layout::top_down(Align::Center), |ui| {
            self.deck_jog(ui, deck, diameter);
        });
        self.deck_controls(ui, deck, controls);

        let transport_w = (bottom.width() * 0.24).clamp(96.0, 140.0);
        let [transport, pads] = widgets::split(
            bottom,
            [transport_w, bottom.width() - transport_w - gap],
            gap,
            mirrored,
        );
        self.deck_transport(ui, deck, transport);
        self.deck_pads(ui, deck, pads);

        self.deck_drop_zone(ui, deck, rect.expand(8.0), "body");
    }

    /// Three effect slots side by side: effect, on/off and two knobs.
    fn deck_fx(&mut self, ui: &mut egui::Ui, deck: usize, rect: Rect) {
        let color = theme::DECK_COLORS[deck];
        let gap = 6.0;
        let slot_w = (rect.width() - gap * (FX_SLOTS as f32 - 1.0)) / FX_SLOTS as f32;
        for slot in 0..FX_SLOTS {
            let slot_rect = Rect::from_min_size(
                pos2(rect.left() + slot as f32 * (slot_w + gap), rect.top()),
                vec2(slot_w, rect.height()),
            );
            let fx = self.decks[deck].fx[slot];
            ui.painter().rect_filled(
                slot_rect,
                5.0,
                if fx.on {
                    color.gamma_multiply(0.18)
                } else {
                    theme::PANEL_LIGHT
                },
            );
            let target = FxTarget::Deck(deck);
            child(
                ui,
                slot_rect.shrink(4.0),
                Layout::top_down(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
                    let width = ui.available_width();
                    ui.horizontal(|ui| {
                        if let Some(kind) =
                            effect_combo(ui, ("fx", deck, slot), fx.kind, width - 46.0)
                        {
                            self.set_fx_kind(target, slot, kind);
                        }
                        let lit = fx.on.then_some(color.gamma_multiply(0.8));
                        if widgets::flat_button(ui, vec2(32.0, 20.0), "ON", lit, 9.0).clicked()
                            && fx.kind.is_some()
                        {
                            self.decks[deck].fx[slot].on = !fx.on;
                            self.send(Command::SetEffectEnabled {
                                target,
                                slot,
                                on: !fx.on,
                            });
                        }
                    });
                    if fx.kind.is_none() {
                        // Empty slot: a quiet placeholder instead of dead knobs.
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!("FX {}", slot + 1))
                                .size(15.0)
                                .strong()
                                .color(theme::BORDER),
                        );
                        return;
                    }
                    let names = fx.kind.map_or(["", ""], EffectKind::param_names);
                    let defaults = fx.kind.map_or([0.5, 0.5], EffectKind::defaults);
                    let scale = 0.62;
                    crate::mixer_view::centered_row(ui, 2.0 * 48.0 * scale + 16.0, |ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        for (index, name) in names.iter().enumerate() {
                            let value = &mut self.decks[deck].fx[slot].params[index];
                            let knob_color = if fx.kind.is_some() {
                                color
                            } else {
                                theme::CONTROL
                            };
                            let label = if name.is_empty() { "-" } else { name };
                            if widgets::knob_scaled(
                                ui,
                                value,
                                0.0..=1.0,
                                defaults[index],
                                label,
                                knob_color,
                                false,
                                scale,
                            ) && fx.kind.is_some()
                            {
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
                },
            );
        }
    }

    fn deck_pitch(&mut self, ui: &mut egui::Ui, deck: usize, rect: Rect) {
        let color = theme::DECK_COLORS[deck];
        let top_h = 40.0;
        let bottom_h = 24.0;
        child(
            ui,
            Rect::from_min_size(rect.min, vec2(rect.width(), top_h)),
            Layout::top_down(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let range = self.decks[deck].pitch_range;
                if widgets::flat_button(
                    ui,
                    vec2(rect.width() - 6.0, 18.0),
                    &format!("±{:.0}%", range * 100.0),
                    None,
                    10.0,
                )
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
                        .size(11.0)
                        .color(theme::TEXT),
                );
            },
        );
        let fader = Rect::from_min_max(
            pos2(rect.left(), rect.top() + top_h + 2.0),
            pos2(rect.right(), rect.bottom() - bottom_h - 4.0),
        );
        let (response, changed) = widgets::fader(
            ui,
            fader,
            &mut self.decks[deck].pitch_fader,
            -1.0..=1.0,
            true,
            color,
        );
        let response = response.on_hover_text("Pitch · double-click to reset");
        if response.double_clicked() {
            self.set_pitch(deck, 0.0);
        } else if changed {
            let pitch = self.pitch(deck);
            self.send(Command::SetPitch { deck, pitch });
        }
        // Pitch bend, active while held.
        child(
            ui,
            Rect::from_min_max(pos2(rect.left(), rect.bottom() - bottom_h), rect.max),
            Layout::left_to_right(Align::Center),
            |ui| {
                let buttons = widgets::button_row(
                    ui,
                    bottom_h - 2.0,
                    13.0,
                    &[("-", None, 1.0), ("+", None, 1.0)],
                );
                if buttons[0].is_pointer_button_down_on() {
                    self.decks[deck].bend_request = -0.04;
                } else if buttons[1].is_pointer_button_down_on() {
                    self.decks[deck].bend_request = 0.04;
                }
            },
        );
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

    /// Key, play modes, beat grid and loop controls, vertically centred.
    fn deck_controls(&mut self, ui: &mut egui::Ui, deck: usize, rect: Rect) {
        let spacing = 5.0;
        let rows = 5.0 * ROW_H + 34.0 + 3.0 * 12.0 + 7.0 * spacing;
        let block =
            Rect::from_center_size(rect.center(), vec2(rect.width(), rows.min(rect.height())));
        child(ui, block, Layout::top_down(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.y = spacing;
            self.key_row(ui, deck);
            self.mode_row(ui, deck);
            section_caption(ui, "BEAT GRID");
            self.grid_row(ui, deck);
            section_caption(ui, "LOOP");
            self.loop_rows(ui, deck);
        });
    }

    fn key_row(&mut self, ui: &mut egui::Ui, deck: usize) {
        let color = theme::DECK_COLORS[deck];
        let lit = |on: bool| on.then_some(color.gamma_multiply(0.75));
        let d = &self.decks[deck];
        let (keylock, shift) = (d.keylock, d.key_shift);
        let key_label = if shift == 0 {
            "KEY".to_owned()
        } else {
            format!("{shift:+}")
        };
        let r = widgets::button_row(
            ui,
            ROW_H,
            9.0,
            &[
                ("KEYLOCK", lit(keylock), 1.6),
                ("-", None, 0.6),
                (&key_label, lit(shift != 0), 0.9),
                ("+", None, 0.6),
                ("MATCH", None, 1.3),
            ],
        );
        if r[0]
            .clone()
            .on_hover_text("Keep the key when the tempo changes")
            .clicked()
        {
            self.decks[deck].keylock = !keylock;
            self.send(Command::SetKeylock { deck, on: !keylock });
        }
        if r[1].clone().on_hover_text("Key down a semitone").clicked() {
            self.set_key_shift(deck, shift - 1);
        }
        let key = r[2]
            .clone()
            .on_hover_text("Click: reset the key · Right-click: match the other deck");
        if key.clicked() {
            self.set_key_shift(deck, 0);
        }
        if key.secondary_clicked() {
            self.match_key(deck);
        }
        if r[3].clone().on_hover_text("Key up a semitone").clicked() {
            self.set_key_shift(deck, shift + 1);
        }
        if r[4]
            .clone()
            .on_hover_text("Shift the key to match the other deck")
            .clicked()
        {
            self.match_key(deck);
        }
    }

    fn mode_row(&mut self, ui: &mut egui::Ui, deck: usize) {
        let color = theme::DECK_COLORS[deck];
        let lit = |on: bool| on.then_some(color.gamma_multiply(0.75));
        let d = &self.decks[deck];
        let (slip, vinyl, quantize) = (d.slip, d.vinyl, d.quantize);
        let reverse = self.snapshots[deck].reverse;
        let r = widgets::button_row(
            ui,
            ROW_H,
            9.0,
            &[
                ("SLIP", lit(slip), 1.0),
                ("VINYL", lit(vinyl), 1.15),
                ("REV", lit(reverse), 0.9),
                ("BRAKE", None, 1.15),
                ("Q", lit(quantize), 0.6),
            ],
        );
        if r[0]
            .clone()
            .on_hover_text("Scratches, loops and reverse return to where the track would be")
            .clicked()
        {
            self.decks[deck].slip = !slip;
            self.send(Command::SetSlip { deck, on: !slip });
        }
        if r[1]
            .clone()
            .on_hover_text("Jog wheel: scratch (on) or nudge (off)")
            .clicked()
        {
            self.decks[deck].vinyl = !vinyl;
        }
        if r[2].clone().on_hover_text("Play backwards").clicked() {
            self.send(Command::SetReverse { deck, on: !reverse });
        }
        if r[3]
            .clone()
            .on_hover_text("Slow down to a stop like a turntable")
            .clicked()
        {
            self.send(Command::Brake { deck });
        }
        if r[4]
            .clone()
            .on_hover_text("Quantize: cues, loops and jumps stay on the beat")
            .clicked()
        {
            self.decks[deck].quantize = !quantize;
            self.send(Command::SetQuantize {
                deck,
                on: !quantize,
            });
        }
    }

    fn grid_row(&mut self, ui: &mut egui::Ui, deck: usize) {
        let grid = self.decks[deck].grid;
        let position = self.snapshots[deck].position;
        let tapping = self.decks[deck].taps.len();
        let tap_lit = (tapping > 0).then_some(theme::ACCENT.gamma_multiply(0.7));
        let r = widgets::button_row(
            ui,
            ROW_H,
            9.0,
            &[
                ("<", None, 0.7),
                ("SET", None, 1.0),
                (">", None, 0.7),
                ("/2", None, 0.8),
                ("x2", None, 0.8),
                ("TAP", tap_lit, 1.1),
            ],
        );
        let tap = r[5]
            .clone()
            .on_hover_text("Tap along with the beat (4 taps or more) to set the BPM");
        if tap.clicked() {
            self.tap_tempo(deck);
        }
        let Some(grid) = grid else { return };
        let mut new = None;
        if r[0]
            .clone()
            .on_hover_text("Move the beat grid earlier (10 ms)")
            .clicked()
        {
            new = Some(BeatGrid {
                first_beat_secs: grid.first_beat_secs - 0.01,
                ..grid
            });
        }
        if r[1]
            .clone()
            .on_hover_text("Put a downbeat at the play head")
            .clicked()
        {
            let beat = grid.beat_secs();
            new = Some(BeatGrid {
                first_beat_secs: position.rem_euclid(beat * 4.0),
                ..grid
            });
        }
        if r[2]
            .clone()
            .on_hover_text("Move the beat grid later (10 ms)")
            .clicked()
        {
            new = Some(BeatGrid {
                first_beat_secs: grid.first_beat_secs + 0.01,
                ..grid
            });
        }
        if r[3].clone().on_hover_text("Halve the BPM").clicked() {
            new = Some(BeatGrid {
                bpm: grid.bpm / 2.0,
                ..grid
            });
        }
        if r[4].clone().on_hover_text("Double the BPM").clicked() {
            new = Some(BeatGrid {
                bpm: grid.bpm * 2.0,
                ..grid
            });
        }
        if let Some(grid) = new
            && (40.0..=300.0).contains(&grid.bpm)
        {
            self.set_grid(deck, grid);
        }
    }

    fn loop_rows(&mut self, ui: &mut egui::Ui, deck: usize) {
        let snap = self.snapshots[deck];
        let looping = snap.active_loop.is_some();
        let beats = self.decks[deck].loop_beats;

        // Loop size: halve, auto loop on/off, double.
        let size_label = format!("{} BEATS", beat_label(beats));
        let r = widgets::button_row(
            ui,
            34.0,
            13.0,
            &[
                ("/2", None, 0.8),
                (&size_label, looping.then_some(LOOP_GREEN), 2.0),
                ("x2", None, 0.8),
            ],
        );
        if r[0].clicked() {
            self.resize_loop(deck, (beats / 2.0).max(1.0 / 32.0));
        }
        if r[1].clone().on_hover_text("Auto loop on / off").clicked() {
            if looping {
                self.send(Command::ExitLoop { deck });
            } else {
                self.send(Command::AutoLoop { deck, beats });
            }
        }
        if r[2].clicked() {
            self.resize_loop(deck, (beats * 2.0).min(64.0));
        }

        let r = widgets::button_row(
            ui,
            ROW_H,
            9.0,
            &[
                ("IN", None, 0.8),
                ("OUT", looping.then_some(LOOP_GREEN), 0.8),
                ("RELOOP", None, 1.3),
                ("<MOVE", None, 1.1),
                ("MOVE>", None, 1.1),
            ],
        );
        if r[0].clone().on_hover_text("Loop start").clicked() {
            self.send(Command::LoopIn { deck });
        }
        if r[1].clone().on_hover_text("Loop end / exit").clicked() {
            self.send(Command::LoopOut { deck });
        }
        if r[2]
            .clone()
            .on_hover_text("Restart the last loop")
            .clicked()
        {
            self.send(Command::Reloop { deck });
        }
        if r[3]
            .clone()
            .on_hover_text("Move the loop back one beat")
            .clicked()
        {
            self.send(Command::MoveLoop { deck, beats: -1.0 });
        }
        if r[4]
            .clone()
            .on_hover_text("Move the loop forward one beat")
            .clicked()
        {
            self.send(Command::MoveLoop { deck, beats: 1.0 });
        }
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

    /// CUE, PLAY and SYNC stacked, with STOP beside CUE.
    fn deck_transport(&mut self, ui: &mut egui::Ui, deck: usize, rect: Rect) {
        let color = theme::DECK_COLORS[deck];
        let playing = self.snapshots[deck].playing;
        let gap = 5.0;
        let h = (rect.height() - 2.0 * gap) / 3.0;
        let row = |i: f32| {
            Rect::from_min_size(
                pos2(rect.left(), rect.top() + i * (h + gap)),
                vec2(rect.width(), h),
            )
        };

        child(ui, row(0.0), Layout::left_to_right(Align::Center), |ui| {
            let r = widgets::button_row(ui, h, 12.0, &[("SYNC", None, 1.6), ("STOP", None, 1.0)]);
            if r[0]
                .clone()
                .on_hover_text("Match tempo and beats to the other deck")
                .clicked()
            {
                self.sync(deck);
            }
            if r[1]
                .clone()
                .on_hover_text("Stop and return to the cue point")
                .clicked()
            {
                self.send(Command::Stop { deck });
            }
        });

        let cue_rect = row(1.0);
        let cue = ui
            .allocate_rect(cue_rect, Sense::click())
            .on_hover_text("Playing: back to cue · Paused: set cue · Held on the cue: preview");
        let cue_lit = self.decks[deck]
            .cue_held
            .then_some(theme::ACCENT.gamma_multiply(0.8));
        widgets::paint_flat_button(ui, cue_rect, &cue, "CUE", cue_lit, 15.0);
        let (pressed, released) = edges(&cue, self.decks[deck].cue_held);
        if pressed {
            self.decks[deck].cue_held = true;
            self.send(Command::CueDown { deck });
        } else if released {
            self.decks[deck].cue_held = false;
            self.send(Command::CueUp { deck });
        }

        child(ui, row(2.0), Layout::left_to_right(Align::Center), |ui| {
            if widgets::play_button(ui, vec2(rect.width(), h), playing, color).clicked() {
                self.send(Command::TogglePlay { deck });
            }
        });
    }

    fn deck_pads(&mut self, ui: &mut egui::Ui, deck: usize, rect: Rect) {
        let spacing = 5.0;
        let color = theme::DECK_COLORS[deck];
        let tabs_h = 20.0;
        let pad_w = (rect.width() - spacing * 3.0) / 4.0;
        let pad_h = (rect.height() - tabs_h - 2.0 * spacing) / 2.0;

        child(
            ui,
            Rect::from_min_size(rect.min, vec2(rect.width(), tabs_h)),
            Layout::left_to_right(Align::Center),
            |ui| {
                let items: Vec<(&str, Option<Color32>, f32)> = PadPage::ALL
                    .iter()
                    .map(|page| {
                        let active = self.decks[deck].pad_page == *page;
                        (
                            page.label(),
                            active.then_some(color.gamma_multiply(0.7)),
                            1.0,
                        )
                    })
                    .collect();
                let r = widgets::button_row(ui, tabs_h, 9.0, &items);
                for (page, response) in PadPage::ALL.iter().zip(r) {
                    if response.clicked() {
                        self.decks[deck].pad_page = *page;
                    }
                }
            },
        );

        let has_track = self.decks[deck].track.is_some();
        for slot in 0..8 {
            let (row, col) = (slot / 4, slot % 4);
            let pad_rect = Rect::from_min_size(
                pos2(
                    rect.left() + col as f32 * (pad_w + spacing),
                    rect.top() + tabs_h + spacing + row as f32 * (pad_h + spacing),
                ),
                vec2(pad_w, pad_h),
            );
            child(ui, pad_rect, Layout::left_to_right(Align::Min), |ui| {
                self.pad(ui, deck, slot, vec2(pad_w, pad_h), has_track);
            });
        }
    }

    fn pad(
        &mut self,
        ui: &mut egui::Ui,
        deck: usize,
        slot: usize,
        size: egui::Vec2,
        has_track: bool,
    ) {
        let snap = self.snapshots[deck];
        match self.decks[deck].pad_page {
            PadPage::HotCues => {
                let color = theme::HOT_CUE_COLORS[slot % HOT_CUES];
                let set = snap.hot_cues[slot].is_some();
                let label = match snap.hot_cues[slot] {
                    Some(t) => format!("{}  {}", slot + 1, crate::app::format_length(t)),
                    None => format!("Cue {}", slot + 1),
                };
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
                let r = widgets::pad(ui, size, &beat_label(beats), MATCH_GREEN, active, has_track);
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

    /// Accepts tracks dragged from the browser.
    fn deck_drop_zone(&mut self, ui: &mut egui::Ui, deck: usize, rect: Rect, place: &str) {
        if !egui::DragAndDrop::has_payload_of_type::<DraggedTrack>(ui.ctx()) {
            return;
        }
        let response = ui.interact(
            rect,
            egui::Id::unique(("deck_drop", deck, place)),
            Sense::hover(),
        );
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

    // ------------------------------------------------------------ info band

    /// Cover, title / artist, overview waveform, BPM, key, time and beat
    /// counter of one deck (mirrored for deck B).
    pub(crate) fn deck_info(&mut self, ui: &mut egui::Ui, deck: usize, rect: Rect) {
        let color = theme::DECK_COLORS[deck];
        let mirrored = deck == 1;
        ui.painter().rect_filled(rect, 6.0, theme::PANEL);
        let inner = rect.shrink(6.0);
        let cover_w = inner.height();
        let stats_w = 196.0_f32.min(inner.width() * 0.4);
        let text_w = (inner.width() - cover_w - stats_w - 16.0).max(40.0);
        let [cover, text, stats] = widgets::split(inner, [cover_w, text_w, stats_w], 8.0, mirrored);

        self.deck_cover(ui, deck, cover);

        // Title, artist and overview waveform.
        let wave_h = 28.0;
        child(
            ui,
            Rect::from_min_max(text.min, pos2(text.right(), text.bottom() - wave_h - 4.0)),
            Layout::top_down(Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let d = &self.decks[deck];
                match (&d.loading, &d.track) {
                    (Some(path), _) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(format!("Loading {}…", crate::app::file_name(path)));
                        });
                    }
                    (None, Some(track)) => {
                        let title = track.title.clone();
                        let artist = track.artist.clone().unwrap_or_default();
                        ui.horizontal(|ui| {
                            let paused = !self.snapshots[deck].playing;
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if paused
                                    && widgets::flat_button(
                                        ui,
                                        vec2(40.0, 16.0),
                                        "EJECT",
                                        None,
                                        8.0,
                                    )
                                    .on_hover_text("Unload the track")
                                    .clicked()
                                {
                                    self.eject(deck);
                                }
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(title)
                                                .strong()
                                                .size(16.0)
                                                .color(theme::TEXT),
                                        )
                                        .truncate(),
                                    );
                                });
                            });
                        });
                        ui.add(
                            egui::Label::new(
                                RichText::new(artist).size(13.0).color(theme::TEXT_DIM),
                            )
                            .truncate(),
                        );
                    }
                    (None, None) => {
                        ui.label(
                            RichText::new("No track")
                                .strong()
                                .size(16.0)
                                .color(theme::TEXT_DIM),
                        );
                        ui.label(
                            RichText::new("Drop a track here, or click the cover to browse")
                                .size(12.0)
                                .color(theme::TEXT_DIM),
                        );
                    }
                }
            },
        );
        let snap = self.snapshots[deck];
        let duration = self.decks[deck]
            .track
            .as_ref()
            .map_or(0.0, |t| t.duration_secs());
        let wave = Rect::from_min_max(pos2(text.left(), text.bottom() - wave_h), text.max);
        let seek = child(ui, wave, Layout::top_down(Align::Min), |ui| {
            let peaks = self.decks[deck]
                .track
                .as_ref()
                .map_or(&[][..], |t| t.waveform());
            OverviewWaveform {
                peaks,
                duration,
                position: snap.position,
                cue: snap.cue,
                hot_cues: &snap.hot_cues,
                active_loop: snap.active_loop,
                color,
            }
            .show(ui, wave_h)
        });
        if let Some(seconds) = seek {
            self.send(Command::Seek { deck, seconds });
        }

        self.deck_stats(ui, deck, stats, duration);
        self.deck_drop_zone(ui, deck, rect, "info");
    }

    fn deck_cover(&mut self, ui: &mut egui::Ui, deck: usize, rect: Rect) {
        let color = theme::DECK_COLORS[deck];
        if let Some(image) = self.decks[deck].pending_cover.take() {
            self.decks[deck].cover = Some(ui.ctx().load_texture(
                format!("cover-{deck}"),
                image,
                egui::TextureOptions::LINEAR,
            ));
        }
        let response = ui
            .allocate_rect(rect, Sense::click())
            .on_hover_text("Load a track…");
        let painter = ui.painter();
        match &self.decks[deck].cover {
            Some(texture) => {
                egui::Image::new(texture)
                    .corner_radius(4.0)
                    .paint_at(ui, rect);
            }
            None => {
                painter.rect_filled(rect, 4.0, color.gamma_multiply(0.22));
                painter.circle_stroke(
                    rect.center(),
                    rect.width() * 0.36,
                    Stroke::new(2.0, color.gamma_multiply(0.6)),
                );
                painter.circle_filled(
                    rect.center(),
                    rect.width() * 0.08,
                    color.gamma_multiply(0.6),
                );
            }
        }
        // Deck letter badge on top of the cover.
        {
            let badge = Rect::from_min_size(rect.left_top() + vec2(3.0, 3.0), vec2(18.0, 18.0));
            painter.rect_filled(badge, 3.0, color);
            painter.text(
                badge.center(),
                Align2::CENTER_CENTER,
                theme::DECK_NAMES[deck],
                FontId::proportional(12.0),
                Color32::WHITE,
            );
        }
        if response.hovered() {
            painter.rect_stroke(rect, 4.0, Stroke::new(1.5, color), StrokeKind::Inside);
        }
        if response.clicked() {
            let ctx = ui.ctx().clone();
            self.open_file_dialog(deck, &ctx);
        }
    }

    /// BPM, key, pitch, time and beat counter.
    fn deck_stats(&mut self, ui: &mut egui::Ui, deck: usize, rect: Rect, duration: f64) {
        let color = theme::DECK_COLORS[deck];
        let snap = self.snapshots[deck];
        let painter = ui.painter().clone();
        let row_h = rect.height() / 3.0;
        let mid_x = rect.left() + rect.width() * 0.56;
        let row_y = |i: f32| rect.top() + row_h * (i + 0.5);

        // Row 1: BPM and key.
        let bpm = self
            .effective_bpm(deck)
            .map_or("---.--".to_owned(), |b| format!("{b:.2}"));
        let bpm_galley = painter.layout_no_wrap(bpm, FontId::proportional(24.0), color);
        let bpm_w = bpm_galley.size().x;
        painter.galley(
            pos2(rect.left(), row_y(0.0) - bpm_galley.size().y * 0.5),
            bpm_galley,
            color,
        );
        painter.text(
            pos2(rect.left() + bpm_w + 4.0, row_y(0.0) + 4.0),
            Align2::LEFT_CENTER,
            "BPM",
            FontId::proportional(9.0),
            theme::TEXT_DIM,
        );
        let (key_text, key_color, key_hover) = match self.current_key(deck) {
            Some(key) => {
                let fit = self.current_key(1 - deck).map(|other| key.matches(other));
                let key_color = match fit {
                    Some(KeyMatch::Same | KeyMatch::Compatible) => MATCH_GREEN,
                    Some(KeyMatch::Clash) => CLASH_RED,
                    None => theme::TEXT,
                };
                let hover = format!(
                    "Key {} ({}){}",
                    key.name(),
                    key.camelot(),
                    match fit {
                        Some(KeyMatch::Same) => " — same key as the other deck",
                        Some(KeyMatch::Compatible) => " — compatible with the other deck",
                        Some(KeyMatch::Clash) => " — clashes with the other deck",
                        None => "",
                    }
                );
                (self.key_text(key), key_color, hover)
            }
            None => (
                "--".to_owned(),
                theme::TEXT_DIM,
                "Key not detected".to_owned(),
            ),
        };
        let key_rect = Rect::from_min_size(
            pos2(mid_x, row_y(0.0) - 11.0),
            vec2(rect.right() - mid_x, 22.0),
        );
        painter.rect_filled(key_rect, 4.0, theme::BG);
        painter.text(
            key_rect.center(),
            Align2::CENTER_CENTER,
            format!("KEY {key_text}"),
            FontId::proportional(15.0),
            key_color,
        );
        ui.allocate_rect(key_rect, Sense::hover())
            .on_hover_text(key_hover);

        // Row 2: time (click to toggle) and pitch.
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
        let time_rect = Rect::from_min_size(
            pos2(rect.left(), row_y(1.0) - 10.0),
            vec2(mid_x - rect.left(), 20.0),
        );
        painter.text(
            pos2(time_rect.left(), row_y(1.0)),
            Align2::LEFT_CENTER,
            main,
            FontId::monospace(16.0),
            theme::TEXT,
        );
        if ui
            .allocate_rect(time_rect, Sense::click())
            .on_hover_text("Click: elapsed / remaining")
            .clicked()
        {
            self.settings.show_remaining = !remaining;
        }
        painter.text(
            pos2(mid_x, row_y(1.0)),
            Align2::LEFT_CENTER,
            other,
            FontId::monospace(11.0),
            theme::TEXT_DIM,
        );

        // Row 3: beat counter (4 beat lights + bar.beat) or slip time.
        let beat = self.beat_position(deck);
        let lights_y = row_y(2.0);
        let light = vec2(16.0, 8.0);
        for i in 0..4 {
            let r = Rect::from_center_size(
                pos2(
                    rect.left() + light.x * 0.5 + i as f32 * (light.x + 4.0),
                    lights_y,
                ),
                light,
            );
            let on = beat.is_some_and(|(n, _)| n.rem_euclid(4) == i);
            let fill = if on {
                if i == 0 { theme::ACCENT } else { color }
            } else {
                theme::CONTROL
            };
            painter.rect_filled(r, 2.0, fill);
        }
        let counter = match (snap.slip, beat) {
            (Some(slip), _) => format!("SLIP {}", format_time(slip)),
            (None, Some((n, _))) if n >= 0 => format!("BAR {}.{}", n / 4 + 1, n % 4 + 1),
            _ => String::new(),
        };
        painter.text(
            pos2(mid_x, lights_y),
            Align2::LEFT_CENTER,
            counter,
            FontId::monospace(11.0),
            if snap.slip.is_some() {
                theme::ACCENT
            } else {
                theme::TEXT_DIM
            },
        );
    }

    /// Between the two deck panels: beat phase, tempo difference and key
    /// compatibility, to help beatmatching.
    pub(crate) fn center_info(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, 6.0, theme::PANEL);
        let inner = rect.shrink(8.0);

        painter.text(
            pos2(inner.center().x, inner.top() + 6.0),
            Align2::CENTER_CENTER,
            "BEAT PHASE",
            FontId::proportional(9.0),
            theme::TEXT_DIM,
        );
        let bar = Rect::from_center_size(
            pos2(inner.center().x, inner.top() + 24.0),
            vec2(inner.width() - 20.0, 14.0),
        );
        painter.rect_filled(bar, 3.0, theme::BG);
        painter.vline(
            bar.center().x,
            bar.y_range(),
            Stroke::new(1.0, theme::BORDER),
        );
        let phase = match (self.beat_position(0), self.beat_position(1)) {
            (Some((_, a)), Some((_, b))) => Some((b - a + 0.5).rem_euclid(1.0) - 0.5),
            _ => None,
        };
        if let Some(diff) = phase {
            let x = bar.center().x + diff as f32 * bar.width();
            let in_phase = diff.abs() < 0.03;
            let fill = if in_phase { MATCH_GREEN } else { theme::ACCENT };
            painter.rect_filled(
                Rect::from_center_size(pos2(x, bar.center().y), vec2(8.0, bar.height() - 2.0)),
                2.0,
                fill,
            );
        }
        painter.text(
            pos2(bar.left(), bar.bottom() + 8.0),
            Align2::LEFT_CENTER,
            "A ahead",
            FontId::proportional(8.0),
            theme::TEXT_DIM,
        );
        painter.text(
            pos2(bar.right(), bar.bottom() + 8.0),
            Align2::RIGHT_CENTER,
            "B ahead",
            FontId::proportional(8.0),
            theme::TEXT_DIM,
        );

        // Tempo difference and key fit.
        let y = inner.bottom() - 12.0;
        let tempo = match (self.effective_bpm(0), self.effective_bpm(1)) {
            (Some(a), Some(b)) => {
                let diff = b - a;
                let color = if diff.abs() < 0.05 {
                    MATCH_GREEN
                } else {
                    theme::TEXT
                };
                (format!("TEMPO {diff:+.2}"), color)
            }
            _ => ("TEMPO --".to_owned(), theme::TEXT_DIM),
        };
        painter.text(
            pos2(inner.left() + inner.width() * 0.27, y),
            Align2::CENTER_CENTER,
            tempo.0,
            FontId::monospace(12.0),
            tempo.1,
        );
        let key = match (self.current_key(0), self.current_key(1)) {
            (Some(a), Some(b)) => match a.matches(b) {
                KeyMatch::Same => ("KEY SAME", MATCH_GREEN),
                KeyMatch::Compatible => ("KEY OK", MATCH_GREEN),
                KeyMatch::Clash => ("KEY CLASH", CLASH_RED),
            },
            _ => ("KEY --", theme::TEXT_DIM),
        };
        painter.text(
            pos2(inner.left() + inner.width() * 0.73, y),
            Align2::CENTER_CENTER,
            key.0,
            FontId::monospace(12.0),
            key.1,
        );
    }
}

fn section_caption(ui: &mut egui::Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
    let painter = ui.painter();
    let galley =
        painter.layout_no_wrap(text.to_owned(), FontId::proportional(9.0), theme::TEXT_DIM);
    let text_w = galley.size().x;
    painter.galley(
        pos2(
            rect.center().x - text_w * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        theme::TEXT_DIM,
    );
    let stroke = Stroke::new(1.0, theme::BORDER);
    painter.hline(
        rect.left()..=rect.center().x - text_w * 0.5 - 6.0,
        rect.center().y,
        stroke,
    );
    painter.hline(
        rect.center().x + text_w * 0.5 + 6.0..=rect.right(),
        rect.center().y,
        stroke,
    );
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
