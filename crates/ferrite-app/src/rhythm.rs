//! "Rhythm" view: zoomed, scrolling waveforms of both decks stacked on top of
//! each other, with beat markers, so the DJ can beatmatch by eye.
//!
//! The waveforms can be grabbed with the mouse: dragging a paused track moves
//! it, dragging a playing track scratches it like a record. The mouse wheel
//! zooms.

use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};
use ferrite_core::Command;
use ferrite_core::analysis::DETAIL_RATE;

use crate::app::{FerriteApp, format_time};
use crate::theme;

impl FerriteApp {
    pub(crate) fn rhythm_view(&mut self, ui: &mut egui::Ui) {
        let full = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(full, Sense::hover());
        // Mouse wheel zooms in and out.
        if response.contains_pointer() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.rhythm_secs =
                    (self.rhythm_secs * f64::from(1.0 - scroll * 0.002)).clamp(2.0, 30.0);
            }
        }
        let lane_h = (full.height() - 2.0) / 2.0;
        for deck in 0..2 {
            let top = full.top() + deck as f32 * (lane_h + 2.0);
            let lane = Rect::from_min_size(pos2(full.left(), top), vec2(full.width(), lane_h));
            self.rhythm_drag(ui, lane, deck);
            self.rhythm_lane(ui, lane, deck);
        }
        // Shared play head, with small arrows at both ends.
        let painter = ui.painter();
        let x = full.center().x;
        painter.vline(
            x,
            full.y_range(),
            Stroke::new(2.0, Color32::WHITE.gamma_multiply(0.9)),
        );
        for (y, dir) in [(full.top(), 1.0), (full.bottom(), -1.0)] {
            painter.add(egui::Shape::convex_polygon(
                vec![pos2(x - 6.0, y), pos2(x + 6.0, y), pos2(x, y + 7.0 * dir)],
                Color32::WHITE,
                Stroke::NONE,
            ));
        }
    }

    /// Track seconds shown per pixel on `deck`'s lane. Faster decks scroll
    /// faster, so the beats of matched decks line up on screen.
    fn secs_per_px(&self, deck: usize, width: f32) -> f64 {
        let speed = 1.0 + f64::from(self.pitch(deck));
        self.rhythm_secs * speed / f64::from(width.max(1.0))
    }

    /// Grabbing the waveform: moves a paused track, scratches a playing one.
    fn rhythm_drag(&mut self, ui: &mut egui::Ui, rect: Rect, deck: usize) {
        let response = ui
            .interact(rect, egui::Id::unique(("rhythm_lane", deck)), Sense::drag())
            .on_hover_text("Drag: move the track (scratch while playing) · Wheel: zoom");
        let has_track = self.decks[deck].track.is_some();
        if has_track && (response.hovered() || response.dragged()) {
            ui.ctx().set_cursor_icon(if response.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            });
        }
        let secs_per_px = self.secs_per_px(deck, rect.width());
        // Dragging to the left brings later music under the play head.
        let moved = -f64::from(response.drag_delta().x) * secs_per_px;
        let playing = self.snapshots[deck].playing || self.decks[deck].wave_scratch;

        if has_track && response.dragged() {
            if playing {
                let dt = f64::from(ui.input(|i| i.stable_dt)).max(1e-3);
                self.send(Command::Scratch {
                    deck,
                    speed: Some((moved / dt) as f32),
                });
                self.decks[deck].wave_scratch = true;
                ui.ctx().request_repaint();
            } else if moved != 0.0 {
                self.send(Command::SeekRelative {
                    deck,
                    seconds: moved,
                });
            }
        } else if self.decks[deck].wave_scratch {
            // Let go of the record: playback carries on.
            self.send(Command::Scratch { deck, speed: None });
            self.decks[deck].wave_scratch = false;
        }
    }

    fn rhythm_lane(&self, ui: &egui::Ui, rect: Rect, deck: usize) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, theme::BG);
        let color = theme::DECK_COLORS[deck];
        let Some(track) = &self.decks[deck].track else {
            painter.text(
                pos2(rect.left() + rect.width() * 0.25, rect.center().y),
                Align2::CENTER_CENTER,
                format!("Deck {} — empty", theme::DECK_NAMES[deck]),
                FontId::proportional(13.0),
                theme::TEXT_DIM,
            );
            return;
        };
        let snap = &self.snapshots[deck];
        let secs_per_px = self.secs_per_px(deck, rect.width());
        let center_x = rect.center().x;
        let t_at = |x: f32| snap.position + f64::from(x - center_x) * secs_per_px;
        let x_at = |t: f64| center_x + ((t - snap.position) / secs_per_px) as f32;

        // Loop region.
        if let Some((start, end)) = snap.active_loop {
            let r = Rect::from_x_y_ranges(x_at(start)..=x_at(end), rect.y_range());
            painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(90, 220, 110, 40));
        }

        // Waveform: one vertical line per pixel column, aggregating the
        // detailed points the column covers.
        let detail = track.detail();
        let mid = rect.center().y;
        let half = rect.height() * 0.5 - 3.0;
        let high_color = Color32::from_rgb(
            ((u16::from(color.r()) + 255) / 2) as u8,
            ((u16::from(color.g()) + 255) / 2) as u8,
            ((u16::from(color.b()) + 255) / 2) as u8,
        )
        .gamma_multiply(0.75);
        let points_per_px = secs_per_px * DETAIL_RATE;
        for x in 0..rect.width() as usize {
            let px = rect.left() + x as f32;
            let t = t_at(px);
            if t < 0.0 {
                continue;
            }
            let first = (t * DETAIL_RATE) as usize;
            if first >= detail.len() {
                break;
            }
            let last = ((first as f64 + points_per_px.max(1.0)) as usize).min(detail.len());
            let (low, high) = detail[first..last]
                .iter()
                .fold((0.0_f32, 0.0_f32), |(l, h), p| {
                    (l.max(p.low), h.max(p.high))
                });
            let played = px < center_x;
            let dim = if played { 0.55 } else { 1.0 };
            let total = (low + high).min(1.0);
            painter.vline(
                px + 0.5,
                (mid - total * half)..=(mid + total * half),
                Stroke::new(1.0, high_color.gamma_multiply(dim)),
            );
            painter.vline(
                px + 0.5,
                (mid - low * half)..=(mid + low * half),
                Stroke::new(1.0, color.gamma_multiply(dim)),
            );
        }

        // Beat grid: small ticks, bigger on every bar (4 beats).
        if let Some(grid) = self.decks[deck].grid {
            let beat = grid.beat_secs();
            let first_visible = t_at(rect.left());
            let mut n = ((first_visible - grid.first_beat_secs) / beat).floor() as i64;
            loop {
                let t = grid.first_beat_secs + n as f64 * beat;
                let x = x_at(t);
                if x > rect.right() {
                    break;
                }
                if t >= 0.0 && x >= rect.left() {
                    let bar = n.rem_euclid(4) == 0;
                    if bar {
                        painter.vline(
                            x,
                            rect.y_range(),
                            Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.07)),
                        );
                    }
                    let len = if bar { 10.0 } else { 5.0 };
                    let stroke = Stroke::new(
                        if bar { 2.0 } else { 1.0 },
                        Color32::WHITE.gamma_multiply(if bar { 0.8 } else { 0.4 }),
                    );
                    painter.vline(x, rect.top()..=rect.top() + len, stroke);
                    painter.vline(x, rect.bottom() - len..=rect.bottom(), stroke);
                }
                n += 1;
            }
        }

        // Cue and hot cue markers.
        let marker = |t: f64, c: Color32, label: &str| {
            let x = x_at(t);
            if x < rect.left() || x > rect.right() {
                return;
            }
            painter.vline(x, rect.y_range(), Stroke::new(1.5, c));
            painter.text(
                pos2(x + 3.0, rect.top() + 2.0),
                Align2::LEFT_TOP,
                label,
                FontId::proportional(10.0),
                c,
            );
        };
        marker(snap.cue, theme::ACCENT, "CUE");
        for (slot, cue) in snap.hot_cues.iter().enumerate() {
            if let Some(t) = cue {
                marker(*t, theme::HOT_CUE_COLORS[slot], &(slot + 1).to_string());
            }
        }

        // Lane label: deck, title and time left.
        let label = format!(
            "{}   {}   -{}",
            theme::DECK_NAMES[deck],
            track.title,
            format_time(track.duration_secs() - snap.position)
        );
        let galley = painter.layout_no_wrap(label, FontId::proportional(11.0), color);
        let bg = Rect::from_min_size(
            rect.left_top() + vec2(4.0, 3.0),
            galley.size() + vec2(10.0, 4.0),
        );
        painter.rect_filled(bg, 3.0, theme::BG.gamma_multiply(0.85));
        painter.galley(bg.min + vec2(5.0, 2.0), galley, color);
    }
}
