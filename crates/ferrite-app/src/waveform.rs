//! Overview waveform (whole track) with play head, cue/hot cue markers, loop
//! region and click-to-seek.

use eframe::egui::{self, Color32, Sense, Stroke, Vec2};

use crate::theme;

pub struct OverviewWaveform<'a> {
    pub peaks: &'a [f32],
    /// Track duration, in seconds (0 when empty).
    pub duration: f64,
    pub position: f64,
    pub cue: f64,
    pub hot_cues: &'a [Option<f64>],
    pub active_loop: Option<(f64, f64)>,
    pub color: Color32,
}

impl OverviewWaveform<'_> {
    /// Draws the waveform. Returns a seek target in seconds when clicked.
    pub fn show(self, ui: &mut egui::Ui, height: f32) -> Option<f64> {
        let size = Vec2::new(ui.available_width(), height);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, theme::BG);
        if self.duration <= 0.0 {
            return None;
        }

        let x_at =
            |secs: f64| rect.left() + (secs / self.duration).clamp(0.0, 1.0) as f32 * rect.width();

        if let Some((start, end)) = self.active_loop {
            let loop_rect = egui::Rect::from_x_y_ranges(
                x_at(start)..=x_at(end).max(x_at(start) + 2.0),
                rect.y_range(),
            );
            painter.rect_filled(
                loop_rect,
                0.0,
                Color32::from_rgba_unmultiplied(90, 220, 110, 50),
            );
        }

        let mid = rect.center().y;
        let half = rect.height() * 0.5 - 1.0;
        let progress_x = x_at(self.position);
        let count = self.peaks.len().max(1);
        let columns = rect.width().max(1.0) as usize;
        for x in 0..columns {
            let index = (x * count / columns).min(count - 1);
            let peak = self.peaks.get(index).copied().unwrap_or(0.0);
            let px = rect.left() + x as f32 + 0.5;
            let color = if px < progress_x {
                self.color.gamma_multiply(0.35)
            } else {
                self.color.gamma_multiply(0.85)
            };
            painter.vline(
                px,
                (mid - peak * half)..=(mid + peak * half),
                Stroke::new(1.0, color),
            );
        }

        for (slot, cue) in self.hot_cues.iter().enumerate() {
            if let Some(secs) = cue {
                let x = x_at(*secs);
                let color = theme::HOT_CUE_COLORS[slot % theme::HOT_CUE_COLORS.len()];
                painter.vline(x, rect.y_range(), Stroke::new(1.5, color));
            }
        }
        painter.vline(
            x_at(self.cue),
            rect.y_range(),
            Stroke::new(2.0, theme::ACCENT),
        );
        painter.vline(progress_x, rect.y_range(), Stroke::new(2.0, Color32::WHITE));

        if response.clicked() || response.dragged() {
            response.interact_pointer_pos().map(|pos| {
                f64::from(((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0)) * self.duration
            })
        } else {
            None
        }
    }
}
