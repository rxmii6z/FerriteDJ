//! Overview waveform widget with play head, cue marker and click-to-seek.

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};

pub struct WaveformView<'a> {
    pub peaks: &'a [f32],
    /// Play head as a fraction of the track, `0.0..=1.0`.
    pub progress: f32,
    /// Cue point as a fraction of the track, `0.0..=1.0`.
    pub cue: f32,
    pub color: Color32,
}

impl WaveformView<'_> {
    /// Draws the waveform. Returns the clicked/dragged position as a fraction
    /// of the track, if the user wants to seek.
    pub fn show(self, ui: &mut egui::Ui, height: f32) -> Option<f32> {
        let size = Vec2::new(ui.available_width(), height);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(rect);

        painter.rect_filled(rect, 4.0, Color32::from_gray(18));

        let mid = rect.center().y;
        let half = rect.height() * 0.5 - 2.0;
        let played_color = self.color.gamma_multiply(0.45);
        let count = self.peaks.len().max(1);
        let columns = rect.width().max(1.0) as usize;

        for x in 0..columns {
            let fraction = x as f32 / columns as f32;
            let index = ((fraction * count as f32) as usize).min(count - 1);
            let peak = self.peaks.get(index).copied().unwrap_or(0.0);
            let px = rect.left() + x as f32 + 0.5;
            let color = if fraction < self.progress {
                played_color
            } else {
                self.color
            };
            painter.vline(
                px,
                (mid - peak * half)..=(mid + peak * half),
                Stroke::new(1.0, color),
            );
        }

        let x_at = |fraction: f32| rect.left() + fraction.clamp(0.0, 1.0) * rect.width();
        painter.vline(
            x_at(self.cue),
            rect.y_range(),
            Stroke::new(2.0, Color32::from_rgb(255, 170, 0)),
        );
        painter.vline(
            x_at(self.progress),
            rect.y_range(),
            Stroke::new(2.0, Color32::WHITE),
        );

        if self.peaks.is_empty() {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Drop a track here",
                egui::FontId::proportional(14.0),
                Color32::GRAY,
            );
        }

        if response.clicked() || response.dragged() {
            response
                .interact_pointer_pos()
                .map(|pos| seek_fraction(rect, pos))
        } else {
            None
        }
    }
}

fn seek_fraction(rect: Rect, pos: Pos2) -> f32 {
    ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0)
}
