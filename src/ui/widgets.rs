//! Hand-painted controls and readouts shared by the pages.

use std::f32::consts::{PI, TAU};

use eframe::egui::{
    self, pos2, vec2, Align2, Button, Color32, FontId, Rect, Response, RichText, Sense, Shape,
    Stroke, StrokeKind, WidgetInfo, WidgetType,
};

use super::motion;
use crate::theme::{self, ACCENT, HOVER, HOT, OK, PANEL, RAISED, TEXT, TEXT_DIM, WARN, WELL};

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
    pub const REMOVE: &str = "\u{E711}";
    pub const ADD: &str = "\u{E710}";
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

/// A small button for one entry of a list: its name, then an icon for what a click does.
pub fn chip(ui: &mut egui::Ui, name: &str, icon: &str, action: &str, enabled: bool) -> Response {
    let mut text = egui::text::LayoutJob::default();
    let format = |font, color| egui::TextFormat { font_id: font, color, valign: egui::Align::Center, ..Default::default() };
    text.append(name, 0.0, format(FontId::proportional(theme::SIZE_BODY), TEXT));
    text.append(icon, 8.0, format(theme::icon(11.0), TEXT_DIM));
    let response = ui.add_enabled(enabled, Button::new(text).min_size(vec2(0.0, 32.0)));
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, format!("{action} {name}")));
    response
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
        if let Some(share) = motion::after_change(ui, id.with("choice"), index, 0.6) {
            motion::sheen(ui.painter(), segment(x), theme::RADIUS_CONTROL, share);
        }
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

/// Full scale of the rev counters; the fans reach about 7600 RPM.
const MAX_RPM: f32 = 8000.0;
/// Turns per second of the fan symbol at full scale; the real speed would only flicker.
const MAX_TURNS: f32 = 2.5;

/// The speed of a fan: a turning fan, so the strip is not taken for a temperature, and a rev
/// counter.
pub fn fan_speed(ui: &mut egui::Ui, rpm: Option<u32>) {
    let share = rpm.map_or(0.0, |rpm| (rpm as f32 / MAX_RPM).min(1.0));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        fan(ui, share);
        tachometer(ui, share);
    });
}

fn fan(ui: &mut egui::Ui, share: f32) {
    const BLADES: usize = 5;
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
    let now = ui.input(|input| input.time);
    let (mut turn, last) = ui.data(|data| data.get_temp(response.id)).unwrap_or((0.0f32, now));
    if share > 0.0 && motion::enabled(ui) {
        // A long pause, such as another page, must not become a jump.
        let passed = (now - last).min(0.1) as f32;
        turn = (turn + passed * share * MAX_TURNS).fract();
        motion::next_frame(ui);
    }
    ui.data_mut(|data| data.insert_temp(response.id, (turn, now)));

    let color = if share > 0.0 { TEXT } else { TEXT_DIM };
    let center = rect.center();
    let radius = rect.width() / 2.0 - 1.0;
    let painter = ui.painter();
    painter.circle_stroke(center, radius, Stroke::new(1.5, TEXT_DIM));
    for blade in 0..BLADES {
        let direction = egui::emath::Rot2::from_angle((turn + blade as f32 / BLADES as f32) * TAU);
        // An ellipse beside the hub, tilted like a real blade.
        let tilt = egui::emath::Rot2::from_angle(0.6);
        let outline = (0..14).map(|index| {
            let (sin, cos) = (index as f32 / 14.0 * TAU).sin_cos();
            let point = tilt * vec2(cos * 0.36, sin * 0.19) + vec2(0.52, 0.0);
            center + direction * (point * radius)
        });
        painter.add(Shape::convex_polygon(outline.collect(), color, Stroke::NONE));
    }
    painter.circle_filled(center, radius * 0.2, color);
}

/// A rev counter: lit segments up to `share`, the last fifth in the accent colour.
fn tachometer(ui: &mut egui::Ui, share: f32) {
    const STEP: f32 = 8.0;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let share = motion::glide(ui, response.id, share.clamp(0.0, 1.0));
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

/// Colour and word of a full memory or drive.
pub fn fullness(share: f32) -> (Color32, Option<&'static str>) {
    match share {
        s if s < 0.85 => (TEXT, None),
        s if s < 0.95 => (WARN, Some("Hampir penuh")),
        _ => (HOT, Some("Penuh")),
    }
}

/// Colour and word of the capacity that a battery has left.
pub fn health(share: f32) -> (Color32, &'static str) {
    match share {
        s if s >= 0.8 => (OK, "Baik"),
        s if s >= 0.6 => (WARN, "Menurun"),
        _ => (HOT, "Lemah"),
    }
}

/// The share and colour to draw: it fills up when it comes into view, and pulses three times
/// if it is nearly full.
fn filling(ui: &egui::Ui, id: egui::Id, share: f32) -> (f32, Color32) {
    const FILL: f32 = 0.7;
    const PULSE: f32 = 1.2;
    let (color, warning) = fullness(share);
    let limit = if warning.is_some() { FILL + 3.0 * PULSE } else { FILL };
    let shown = motion::since_shown(ui, id.with("shown"), limit);
    let share = motion::glide(ui, id, share.clamp(0.0, 1.0)) * motion::ease_out(shown / FILL);
    let pulse = ((shown - FILL).max(0.0) / PULSE * PI).sin().abs();
    (share, if warning.is_some() { color.gamma_multiply(1.0 - 0.6 * pulse) } else { color })
}

/// What an action just released, as a share of the whole; it shrinks and fades away.
#[derive(Clone, Copy, Default)]
pub struct Released {
    pub share: f32,
    /// From 0 to 1.
    pub progress: f32,
}

impl Released {
    fn color(self) -> Color32 {
        OK.gamma_multiply(1.0 - self.progress * self.progress)
    }

    fn left(self) -> f32 {
        self.share * (1.0 - motion::ease_out(self.progress * 2.0 - 1.0))
    }
}

pub fn meter(ui: &mut egui::Ui, share: f32, released: Released, busy: bool) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    let (share, color) = filling(ui, response.id, share);
    let part = |share: f32| {
        Rect::from_min_size(rect.min, vec2(rect.width() * share.min(1.0), rect.height()))
    };
    ui.painter().rect_filled(rect, 3, WELL);
    if released.share > 0.0 {
        ui.painter().rect_filled(part(share + released.left()), 3, released.color());
    }
    ui.painter().rect_filled(part(share), 3, color);
    if busy {
        motion::busy(ui, rect);
    }
}

/// A bar without a warning for a full one, for a share that should be high.
pub fn bar(ui: &mut egui::Ui, share: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    ui.painter().rect_filled(rect, 3, WELL);
    let filled = Rect::from_min_size(rect.min, vec2(rect.width() * share, rect.height()));
    ui.painter().rect_filled(filled, 3, color);
}

/// A large round meter with the share in its middle.
pub fn ring(ui: &mut egui::Ui, name: &str, share: f32, released: Released, busy: bool) {
    const SIZE: f32 = 184.0;
    const WIDTH: f32 = 14.0;
    let (rect, response) = ui.allocate_exact_size(vec2(SIZE, SIZE), Sense::hover());
    let percent = format!("{:.0}%", share * 100.0);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, format!("{name}: {percent}")));
    let (share, color) = filling(ui, response.id, share);
    let center = rect.center();
    let radius = (SIZE - WIDTH) / 2.0;
    let painter = ui.painter();
    let arc = |from: f32, to: f32, color: Color32| {
        let steps = ((to - from) * 96.0).ceil().max(1.0) as usize;
        let at = |turn: f32| center + radius * egui::Vec2::angled((turn - 0.25) * TAU);
        let points = (0..=steps).map(|step| at(egui::lerp(from..=to, step as f32 / steps as f32)));
        painter.add(Shape::line(points.collect(), Stroke::new(WIDTH, color)));
    };
    arc(0.0, 1.0, WELL);
    if released.share > 0.0 {
        arc(share, (share + released.left()).min(1.0), released.color());
    }
    if share > 0.0 {
        arc(0.0, share, color);
    }
    if busy && motion::enabled(ui) {
        let turn = (ui.input(|input| input.time) / 0.9).fract() as f32;
        arc(turn, turn + 0.12, TEXT_DIM);
        motion::next_frame(ui);
    }
    painter.text(center, Align2::CENTER_CENTER, percent, theme::display(46.0), TEXT);
    let below = center + vec2(0.0, 34.0);
    painter.text(below, Align2::CENTER_CENTER, "terpakai", FontId::proportional(theme::SIZE_CAPTION), TEXT_DIM);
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

    /// How far the fan turned in one second, and whether it still moves.
    fn turned(share: f32, animation_time: f32) -> (f32, bool) {
        let (turns, moving) = motion::tests::frames(31, animation_time, |ui, _| {
            let id = ui.next_auto_id();
            fan(ui, share);
            ui.data(|data| data.get_temp::<(f32, f64)>(id)).unwrap().0
        });
        (turns[30], moving)
    }

    #[test]
    fn the_fan_turns_with_its_speed_and_rests_when_stopped() {
        for share in [0.1, 0.3] {
            let (turn, moving) = turned(share, 0.16);
            assert!((turn - share * MAX_TURNS).abs() < 0.02 && moving, "{share}: {turn}");
        }
        assert_eq!(turned(0.0, 0.16), (0.0, false));
        assert_eq!(turned(0.3, 0.0), (0.0, false), "animations are off in Windows");
    }

    #[test]
    fn only_a_nearly_full_drive_gets_a_warning() {
        assert_eq!(fullness(0.84).1, None);
        assert_eq!(fullness(0.85), (WARN, Some("Hampir penuh")));
        assert_eq!(fullness(0.95), (HOT, Some("Penuh")));
    }

    #[test]
    fn a_worn_battery_is_named() {
        assert_eq!(health(0.80), (OK, "Baik"));
        assert_eq!(health(0.73), (WARN, "Menurun"));
        assert_eq!(health(0.59), (HOT, "Lemah"));
    }

    #[test]
    fn numbers_are_written_the_indonesian_way() {
        assert_eq!(thousands(980), "980");
        assert_eq!(thousands(3009), "3.009");
        assert_eq!(bytes(119 << 20), "119 MB");
        assert_eq!(bytes((3 << 30) + (1 << 29)), "3,5 GB");
    }
}
