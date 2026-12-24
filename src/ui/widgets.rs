//! Hand-painted controls and readouts shared by the pages.

use eframe::egui::{
    self, pos2, vec2, Align2, Button, Color32, FontId, Rect, Response, RichText, Sense, Stroke,
    StrokeKind, WidgetInfo, WidgetType,
};

use crate::theme::{self, ACCENT, HOVER, PANEL, RAISED, TEXT, TEXT_DIM, WELL};

pub mod icons {
    pub const HOME: &str = "\u{E80F}";
    pub const GAUGE: &str = "\u{EC4A}";
    pub const LAPTOP: &str = "\u{E7F8}";
    pub const TOOLS: &str = "\u{E90F}";
    pub const INFO: &str = "\u{E946}";
    pub const BATTERY: &str = "\u{E83F}";
    pub const BOLT: &str = "\u{E945}";
    pub const GAUGE_HALF: &str = "\u{EC49}";
    pub const LEAF: &str = "\u{E8BE}";
    pub const KEYBOARD: &str = "\u{E765}";
    pub const COLOR: &str = "\u{E790}";
    pub const CAMERA: &str = "\u{E8B8}";
    pub const WARNING: &str = "\u{E7BA}";
}

pub fn dim(text: impl Into<String>) -> RichText {
    RichText::new(text).size(theme::SIZE_CAPTION).color(TEXT_DIM)
}

pub fn heading(text: &str) -> RichText {
    RichText::new(text).font(theme::heading(theme::SIZE_HEADING))
}

pub fn title(text: &str) -> RichText {
    RichText::new(text).font(theme::heading(theme::SIZE_TITLE))
}

pub fn figure(text: impl Into<String>) -> RichText {
    RichText::new(text).font(theme::display(theme::SIZE_FIGURE))
}

pub fn panel<R>(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(PANEL)
        .corner_radius(theme::RADIUS)
        .inner_margin(18)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui)
        })
        .inner
}

pub fn primary(text: impl Into<String>) -> Button<'static> {
    Button::new(RichText::new(text).color(Color32::WHITE)).fill(ACCENT).min_size(vec2(0.0, 36.0))
}

pub fn secondary(text: impl Into<String>) -> Button<'static> {
    Button::new(RichText::new(text)).min_size(vec2(0.0, 36.0))
}

pub fn focus_ring(ui: &egui::Ui, response: &Response, rect: Rect) {
    if response.has_focus() {
        let ring = Stroke::new(2.0, TEXT);
        ui.painter().rect_stroke(rect, theme::RADIUS_CONTROL, ring, StrokeKind::Inside);
    }
}

/// One choice out of a few; the thumb slides to the current one. Returns a new choice.
pub fn segmented<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[(T, &str)],
    current: Option<T>,
    enabled: bool,
) -> Option<T> {
    let id = ui.id().with(id);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    let track = rect.shrink(3.0);
    let step = track.width() / options.len() as f32;
    let segment = |x: f32| {
        Rect::from_min_size(track.min + vec2(step * x, 0.0), vec2(step, track.height()))
    };
    ui.painter().rect_filled(rect, theme::RADIUS_CONTROL + 2, WELL);
    let selected = options.iter().position(|(value, _)| Some(*value) == current);
    if let Some(index) = selected {
        let time = ui.style().animation_time;
        let x = ui.ctx().animate_value_with_time(id, index as f32, time);
        ui.painter().rect_filled(segment(x), theme::RADIUS_CONTROL, HOVER);
    }
    let mut chosen = None;
    for (index, (value, name)) in options.iter().enumerate() {
        let area = segment(index as f32);
        let sense = if enabled { Sense::click() } else { Sense::hover() };
        let response = ui.interact(area, id.with(index), sense);
        let is_selected = selected == Some(index);
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::RadioButton, enabled, is_selected, *name)
        });
        let color = if is_selected || (enabled && response.hovered()) { TEXT } else { TEXT_DIM };
        let font = FontId::proportional(theme::SIZE_BODY);
        ui.painter().text(area.center(), Align2::CENTER_CENTER, *name, font, color);
        focus_ring(ui, &response, area);
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !is_selected {
            chosen = Some(*value);
        }
    }
    chosen
}

/// An on/off switch with its state in words. Returns whether it was clicked.
pub fn switch(ui: &mut egui::Ui, name: &str, on: bool, enabled: bool) -> bool {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(96.0, 36.0), sense);
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, on, name));
    let time = ui.style().animation_time;
    let share = ui.ctx().animate_bool_with_time(response.id, on, time);
    let pill = Rect::from_center_size(rect.right_center() - vec2(24.0, 0.0), vec2(44.0, 24.0));
    let off = if response.hovered() { HOVER } else { RAISED };
    let fill = off.lerp_to_gamma(ACCENT, share);
    ui.painter().rect_filled(pill, 12, fill);
    let knob = pos2(egui::lerp(pill.left() + 12.0..=pill.right() - 12.0, share), pill.center().y);
    ui.painter().circle_filled(knob, 8.5, if enabled { TEXT } else { TEXT_DIM });
    let font = FontId::proportional(theme::SIZE_BODY);
    let text = if on { "Nyala" } else { "Mati" };
    ui.painter().text(pill.left_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, text, font, TEXT_DIM);
    focus_ring(ui, &response, rect);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// A round colour choice with a ring around the current one. Returns whether it was clicked.
pub fn swatch(ui: &mut egui::Ui, name: &str, color: [u8; 3], current: bool, enabled: bool) -> bool {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(38.0, 38.0), sense);
    response.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, enabled, current, name));
    let [red, green, blue] = color;
    ui.painter().circle_filled(rect.center(), 11.0, Color32::from_rgb(red, green, blue));
    if current || response.hovered() {
        let ring = Stroke::new(2.0, if current { TEXT } else { TEXT_DIM });
        ui.painter().circle_stroke(rect.center(), 15.0, ring);
    }
    focus_ring(ui, &response, rect);
    response.on_hover_text(name).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// A rev counter: lit segments up to `share`, the last fifth in the accent colour.
pub fn tachometer(ui: &mut egui::Ui, share: f32) {
    const STEP: f32 = 8.0;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let time = ui.style().animation_time * 2.0;
    let share = ui.ctx().animate_value_with_time(response.id, share.clamp(0.0, 1.0), time);
    let count = (rect.width() / STEP).floor().max(1.0) as usize;
    let step = rect.width() / count as f32;
    for index in 0..count {
        let position = index as f32 / count as f32;
        let red = position >= 0.8;
        let color = match (position < share, red) {
            (true, true) => ACCENT,
            (true, false) => TEXT,
            (false, true) => theme::ACCENT_DEEP,
            (false, false) => WELL,
        };
        let left = rect.left() + step * index as f32;
        let bar = Rect::from_min_size(pos2(left, rect.top()), vec2(step - 3.0, rect.height()));
        ui.painter().rect_filled(bar, 1, color);
    }
}

pub fn meter(ui: &mut egui::Ui, share: f32) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    let time = ui.style().animation_time * 2.0;
    let share = ui.ctx().animate_value_with_time(response.id, share.clamp(0.0, 1.0), time);
    let color = match share {
        s if s < 0.85 => TEXT,
        s if s < 0.95 => theme::WARN,
        _ => theme::HOT,
    };
    ui.painter().rect_filled(rect, 3, WELL);
    let filled = Rect::from_min_size(rect.min, vec2(rect.width() * share, rect.height()));
    ui.painter().rect_filled(filled, 3, color);
}

/// Bytes with a decimal comma, as written in Indonesian.
pub fn bytes(value: u64) -> String {
    let mb = value as f64 / (1024.0 * 1024.0);
    if mb < 1024.0 { format!("{mb:.0} MB") } else { decimal(mb / 1024.0, 1) + " GB" }
}

pub fn decimal(value: f64, digits: usize) -> String {
    format!("{value:.digits$}").replace('.', ",")
}

/// `3609` becomes `3.609`.
pub fn thousands(value: u32) -> String {
    if value < 1000 { value.to_string() } else { format!("{}.{:03}", value / 1000, value % 1000) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_the_indonesian_way() {
        assert_eq!(thousands(980), "980");
        assert_eq!(thousands(3009), "3.009");
        assert_eq!(bytes(119 << 20), "119 MB");
        assert_eq!(bytes((3 << 30) + (1 << 29)), "3,5 GB");
    }
}
