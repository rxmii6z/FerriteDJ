//! Custom DJ widgets: knobs, buttons, pads, VU meters and jog wheels.

use std::f32::consts::{PI, TAU};

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Vec2,
    pos2, vec2,
};

use crate::theme;

/// Points along a circular arc, angles in radians (0 = right, clockwise in
/// screen space because y points down).
fn arc_points(center: Pos2, radius: f32, from: f32, to: f32) -> Vec<Pos2> {
    let steps = ((to - from).abs() / TAU * 64.0).ceil().max(2.0) as usize;
    (0..=steps)
        .map(|i| {
            let a = from + (to - from) * i as f32 / steps as f32;
            center + radius * Vec2::angled(a)
        })
        .collect()
}

/// Rotary knob drawn at `scale` times the normal size. Drag vertically to
/// change (hold Shift for fine moves), double-click to reset. `bipolar`
/// knobs (EQ, filter) draw their arc from the centre.
#[allow(clippy::too_many_arguments)]
pub fn knob_scaled(
    ui: &mut egui::Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    default: f32,
    label: &str,
    color: Color32,
    bipolar: bool,
    scale: f32,
) -> bool {
    let size = vec2(48.0, 52.0) * scale;
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let (min, max) = (*range.start(), *range.end());
    let old = *value;

    if response.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let speed = if fine { 0.0015 } else { 0.006 };
        *value = (*value - response.drag_delta().y * speed * (max - min)).clamp(min, max);
    }
    if response.double_clicked() {
        *value = default;
    }

    let center = pos2(rect.center().x, rect.top() + 19.0 * scale);
    let radius = 15.0 * scale;
    let painter = ui.painter();
    // 270° sweep, from bottom-left to bottom-right through the top.
    let start = PI * 0.75;
    let sweep = PI * 1.5;
    let t = (*value - min) / (max - min);
    let angle = start + sweep * t;

    painter.circle_filled(center, radius + 3.0, theme::BG);
    painter.add(Shape::line(
        arc_points(center, radius + 1.0, start, start + sweep),
        Stroke::new(3.0, theme::CONTROL),
    ));
    let from = if bipolar { start + sweep * 0.5 } else { start };
    let (a, b) = if angle < from {
        (angle, from)
    } else {
        (from, angle)
    };
    if (b - a).abs() > 0.01 {
        painter.add(Shape::line(
            arc_points(center, radius + 1.0, a, b),
            Stroke::new(3.0, color),
        ));
    }
    let knob_color = if response.hovered() || response.dragged() {
        theme::PANEL_LIGHT.gamma_multiply(1.6)
    } else {
        theme::PANEL_LIGHT
    };
    painter.circle_filled(center, radius - 3.0, knob_color);
    painter.line_segment(
        [
            center + (radius - 11.0 * scale) * Vec2::angled(angle),
            center + (radius - 3.0 * scale) * Vec2::angled(angle),
        ],
        Stroke::new(2.0, theme::TEXT),
    );
    painter.text(
        pos2(rect.center().x, rect.bottom() - 6.0 * scale),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional((10.0 * scale).max(8.0)),
        theme::TEXT_DIM,
    );

    *value != old
}

/// Flat rectangular button with a coloured "lit" state.
pub fn flat_button(
    ui: &mut egui::Ui,
    size: Vec2,
    label: &str,
    lit: Option<Color32>,
    font_size: f32,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    paint_flat_button(ui, rect, &response, label, lit, font_size);
    response
}

pub fn paint_flat_button(
    ui: &egui::Ui,
    rect: Rect,
    response: &Response,
    label: &str,
    lit: Option<Color32>,
    font_size: f32,
) {
    let painter = ui.painter();
    let (fill, text) = match lit {
        Some(color) => (color, Color32::WHITE),
        None => (theme::CONTROL, theme::TEXT),
    };
    let fill = if response.is_pointer_button_down_on() {
        fill.gamma_multiply(0.7)
    } else if response.hovered() {
        fill.gamma_multiply(1.25)
    } else {
        fill
    };
    painter.rect_filled(rect, 4.0, fill);
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0, theme::BG), StrokeKind::Inside);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(font_size),
        text,
    );
}

/// Play/pause button with painted icons (emoji fonts vary between systems).
pub fn play_button(ui: &mut egui::Ui, size: Vec2, playing: bool, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    paint_flat_button(ui, rect, &response, "", playing.then_some(color), 12.0);
    let painter = ui.painter();
    let c = rect.center();
    let icon = if playing { Color32::WHITE } else { color };
    if playing {
        for dx in [-5.0, 5.0] {
            let bar = Rect::from_center_size(c + vec2(dx, 0.0), vec2(5.0, 16.0));
            painter.rect_filled(bar, 1.0, icon);
        }
    } else {
        painter.add(Shape::convex_polygon(
            vec![
                c + vec2(-6.0, -9.0),
                c + vec2(9.0, 0.0),
                c + vec2(-6.0, 9.0),
            ],
            icon,
            Stroke::NONE,
        ));
    }
    response
}

/// Pad with an outline colour when idle and a filled colour when active.
pub fn pad(
    ui: &mut egui::Ui,
    size: Vec2,
    label: &str,
    color: Color32,
    filled: bool,
    enabled: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    let pressed = response.is_pointer_button_down_on();
    let fill = if filled || pressed {
        color.gamma_multiply(if pressed { 0.6 } else { 0.85 })
    } else if response.hovered() && enabled {
        theme::PANEL_LIGHT.gamma_multiply(1.5)
    } else {
        theme::PANEL_LIGHT
    };
    painter.rect_filled(rect, 5.0, fill);
    let stroke_color = if enabled {
        color.gamma_multiply(0.8)
    } else {
        theme::BORDER
    };
    painter.rect_stroke(
        rect,
        5.0,
        Stroke::new(1.5, stroke_color),
        StrokeKind::Inside,
    );
    let text_color = if filled {
        Color32::WHITE
    } else if enabled {
        color
    } else {
        theme::TEXT_DIM
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.0),
        text_color,
    );
    response
}

/// Vertical LED-style level meter.
pub fn vu_meter(ui: &mut egui::Ui, size: Vec2, level: f32) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 2.0, theme::BG);
    let segments = 16;
    let gap = 2.0;
    let seg_h = (rect.height() - gap * (segments as f32 + 1.0)) / segments as f32;
    // Map to a rough dB scale so quiet passages still move the meter.
    let db = 20.0 * level.max(1e-5).log10();
    let lit = (((db + 36.0) / 36.0).clamp(0.0, 1.0) * segments as f32).round() as usize;
    for i in 0..segments {
        let y = rect.bottom() - gap - (i as f32 + 1.0) * (seg_h + gap) + gap;
        let seg = Rect::from_min_size(pos2(rect.left() + 2.0, y), vec2(rect.width() - 4.0, seg_h));
        let base = if i >= segments - 2 {
            Color32::from_rgb(255, 50, 50)
        } else if i >= segments - 5 {
            Color32::from_rgb(255, 200, 40)
        } else {
            Color32::from_rgb(60, 220, 110)
        };
        let color = if i < lit {
            base
        } else {
            base.gamma_multiply(0.12)
        };
        painter.rect_filled(seg, 1.0, color);
    }
}

/// Horizontal level meter for the top bar.
pub fn hmeter(ui: &mut egui::Ui, size: Vec2, level: f32) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 2.0, theme::CONTROL);
    let db = 20.0 * level.max(1e-5).log10();
    let t = ((db + 36.0) / 36.0).clamp(0.0, 1.0);
    let mut filled = rect.shrink(2.0);
    filled.set_width(filled.width() * t);
    let color = if level > 0.98 {
        Color32::from_rgb(255, 50, 50)
    } else if t > 0.8 {
        Color32::from_rgb(255, 200, 40)
    } else {
        Color32::from_rgb(60, 220, 110)
    };
    painter.rect_filled(filled, 1.0, color);
}

/// What the user did with a jog wheel this frame.
pub struct JogInput {
    /// Rotation applied by dragging, in radians (clockwise positive).
    pub delta: f32,
    pub dragging: bool,
    /// The pointer is held on the platter (even without moving).
    pub touched: bool,
}

/// Seconds of audio per platter revolution (a 33⅓ rpm record).
pub const SECONDS_PER_TURN: f64 = 1.8;

/// Jog wheel / platter. Rotates with the play head; the outer ring shows the
/// track progress.
pub fn jog_wheel(
    ui: &mut egui::Ui,
    diameter: f32,
    position_secs: f64,
    progress: f32,
    color: Color32,
    label: &str,
    time_text: &str,
) -> JogInput {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::click_and_drag());
    let center = rect.center();
    let r = diameter * 0.5;
    let painter = ui.painter();

    // Outer progress ring.
    painter.circle_filled(center, r, theme::BG);
    painter.add(Shape::line(
        arc_points(center, r - 4.0, -PI / 2.0, PI * 1.5),
        Stroke::new(5.0, theme::CONTROL),
    ));
    if progress > 0.0 {
        painter.add(Shape::line(
            arc_points(
                center,
                r - 4.0,
                -PI / 2.0,
                -PI / 2.0 + TAU * progress.min(1.0),
            ),
            Stroke::new(5.0, color),
        ));
    }

    // Platter with grooves.
    let platter_r = r - 12.0;
    let touched = response.dragged();
    painter.circle_filled(
        center,
        platter_r,
        if touched {
            theme::PANEL_LIGHT.gamma_multiply(1.3)
        } else {
            Color32::from_rgb(24, 26, 30)
        },
    );
    for i in 1..6 {
        painter.circle_stroke(
            center,
            platter_r * (0.45 + i as f32 * 0.1),
            Stroke::new(1.0, Color32::from_rgb(34, 37, 42)),
        );
    }

    // Rotating marker.
    let angle = (position_secs / SECONDS_PER_TURN * f64::from(TAU)) as f32 - PI / 2.0;
    painter.line_segment(
        [
            center + platter_r * 0.42 * Vec2::angled(angle),
            center + (platter_r - 2.0) * Vec2::angled(angle),
        ],
        Stroke::new(4.0, color),
    );

    // Centre label.
    painter.circle_filled(center, platter_r * 0.38, theme::PANEL);
    painter.circle_stroke(center, platter_r * 0.38, Stroke::new(2.0, color));
    painter.text(
        center - vec2(0.0, 9.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(20.0),
        color,
    );
    painter.text(
        center + vec2(0.0, 12.0),
        Align2::CENTER_CENTER,
        time_text,
        FontId::monospace(11.0),
        theme::TEXT_DIM,
    );

    let mut delta = 0.0;
    if response.dragged()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let prev = pos - response.drag_delta();
        let a0 = (prev - center).angle();
        let a1 = (pos - center).angle();
        delta = (a1 - a0 + PI).rem_euclid(TAU) - PI;
    }
    JogInput {
        delta,
        dragging: response.dragged(),
        touched: response.is_pointer_button_down_on(),
    }
}

/// Small caption text in the dim colour.
pub fn caption(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(10.0).color(theme::TEXT_DIM));
}

/// Runs `add` in a child ui confined to `rect`.
pub fn child<R>(
    ui: &mut egui::Ui,
    rect: Rect,
    layout: egui::Layout,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(layout), add)
        .inner
}

/// Places `widths` side by side in `rect`, separated by `gap`, from the left
/// or (when `mirrored`) from the right.
pub fn split<const N: usize>(rect: Rect, widths: [f32; N], gap: f32, mirrored: bool) -> [Rect; N] {
    let mut x = if mirrored { rect.right() } else { rect.left() };
    widths.map(|w| {
        let left = if mirrored { x - w } else { x };
        x = if mirrored { x - w - gap } else { x + w + gap };
        Rect::from_min_size(pos2(left, rect.top()), vec2(w, rect.height()))
    })
}

/// A row of flat buttons filling the available width; `items` are
/// `(label, lit colour, relative width)`.
pub fn button_row(
    ui: &mut egui::Ui,
    height: f32,
    font_size: f32,
    items: &[(&str, Option<Color32>, f32)],
) -> Vec<Response> {
    let spacing = 3.0;
    let total: f32 = items.iter().map(|item| item.2).sum();
    let free = ui.available_width() - spacing * (items.len().saturating_sub(1)) as f32;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = spacing;
        items
            .iter()
            .map(|(label, lit, weight)| {
                flat_button(
                    ui,
                    vec2(free * weight / total, height),
                    label,
                    *lit,
                    font_size,
                )
            })
            .collect()
    })
    .inner
}

/// Fader with a grip, filling `rect`. Vertical faders have their maximum at
/// the top. Drag to move (hold Shift for fine moves). Returns the response
/// and whether the value changed.
pub fn fader(
    ui: &mut egui::Ui,
    rect: Rect,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    vertical: bool,
    color: Color32,
) -> (Response, bool) {
    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    let (min, max) = (*range.start(), *range.end());
    let old = *value;
    let cap_len = if vertical { 24.0 } else { 18.0 };
    let travel = if vertical {
        rect.height()
    } else {
        rect.width()
    } - cap_len;
    if response.dragged() && travel > 0.0 {
        let fine = if ui.input(|i| i.modifiers.shift) {
            0.25
        } else {
            1.0
        };
        let delta = response.drag_delta();
        let along = if vertical { -delta.y } else { delta.x };
        *value = (*value + along / travel * (max - min) * fine).clamp(min, max);
    }

    let painter = ui.painter();
    let t = ((*value - min) / (max - min)).clamp(0.0, 1.0);
    // Track and scale.
    let (track, cap) = if vertical {
        let track = Rect::from_center_size(rect.center(), vec2(5.0, rect.height() - 8.0));
        let y = rect.bottom() - cap_len * 0.5 - t * travel;
        (
            track,
            Rect::from_center_size(
                pos2(rect.center().x, y),
                vec2(rect.width().min(40.0), cap_len),
            ),
        )
    } else {
        let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 8.0, 5.0));
        let x = rect.left() + cap_len * 0.5 + t * travel;
        (
            track,
            Rect::from_center_size(
                pos2(x, rect.center().y),
                vec2(cap_len, rect.height().min(34.0)),
            ),
        )
    };
    for i in 0..=10 {
        let f = i as f32 / 10.0;
        let stroke = Stroke::new(
            1.0,
            theme::BORDER.gamma_multiply(if i == 5 { 1.6 } else { 0.8 }),
        );
        let half = if i == 5 { 0.5 } else { 0.32 };
        if vertical {
            let y = rect.bottom() - cap_len * 0.5 - f * travel;
            let w = rect.width().min(40.0) * half;
            painter.hline((rect.center().x - w)..=(rect.center().x + w), y, stroke);
        } else {
            let x = rect.left() + cap_len * 0.5 + f * travel;
            let h = rect.height().min(34.0) * half;
            painter.vline(x, (rect.center().y - h)..=(rect.center().y + h), stroke);
        }
    }
    painter.rect_filled(track, 2.0, Color32::BLACK);
    let cap_fill = if response.dragged() || response.hovered() {
        Color32::from_rgb(92, 98, 110)
    } else {
        Color32::from_rgb(72, 77, 88)
    };
    painter.rect_filled(cap, 3.0, cap_fill);
    painter.rect_stroke(
        cap,
        3.0,
        Stroke::new(1.0, Color32::BLACK),
        StrokeKind::Inside,
    );
    if vertical {
        painter.hline(
            cap.x_range().shrink(3.0),
            cap.center().y,
            Stroke::new(2.0, color),
        );
    } else {
        painter.vline(
            cap.center().x,
            cap.y_range().shrink(3.0),
            Stroke::new(2.0, color),
        );
    }
    (response, *value != old)
}
