//! Movement of the readouts. Everything stands still when animations are off in Windows.

use std::{f32::consts::PI, time::Duration};

use eframe::egui::{self, pos2, Color32, Id, Mesh, Painter, Rect};

/// Limits movement to about 30 frames per second instead of the rate of the screen: the fans turn
/// all the time and this laptop runs hot already. egui wakes up a sixtieth of a second earlier.
const FRAME: Duration = Duration::from_millis(50);
/// Pages draw at least once per second; a longer gap means that this one was not open.
const GAP: f64 = 1.5;

pub fn enabled(ui: &egui::Ui) -> bool {
    ui.style().animation_time > 0.0
}

pub fn next_frame(ui: &egui::Ui) {
    if !ui.input(|input| input.viewport().minimized.unwrap_or(false)) {
        ui.ctx().request_repaint_after(FRAME);
    }
}

/// Fast at first, slow at the end; `share` runs from 0 to 1.
pub fn ease_out(share: f32) -> f32 {
    1.0 - (1.0 - share.clamp(0.0, 1.0)).powi(3)
}

/// Moves a shown value towards `target`, like egui's own animation but not at full frame rate.
pub fn glide(ui: &egui::Ui, id: Id, target: f32) -> f32 {
    let now = ui.input(|input| input.time);
    let (shown, last) = ui.data(|data| data.get_temp(id)).unwrap_or((target, now));
    let left = target - shown;
    let shown = if !enabled(ui) || left.abs() < 0.002 {
        target
    } else {
        next_frame(ui);
        let passed = (now - last).min(0.05) as f32;
        shown + left * (1.0 - (-2.0 * passed / ui.style().animation_time).exp())
    };
    ui.data_mut(|data| data.insert_temp(id, (shown, now)));
    shown
}

/// From 0 to 1 during the `seconds` after `value` changed, otherwise `None`.
pub fn after_change<T>(ui: &egui::Ui, id: Id, value: T, seconds: f32) -> Option<f32>
where
    T: Clone + PartialEq + Send + Sync + 'static,
{
    let now = ui.input(|input| input.time);
    let known: Option<(T, f64)> = ui.data(|data| data.get_temp(id));
    let changed = match known {
        Some((old, changed)) if old == value => changed,
        Some(_) => now,
        None => f64::NEG_INFINITY,
    };
    ui.data_mut(|data| data.insert_temp(id, (value, changed)));
    let share = ((now - changed) / f64::from(seconds)) as f32;
    let running = enabled(ui) && share < 1.0;
    if running {
        next_frame(ui);
    }
    running.then_some(share)
}

/// Seconds since the element came into view, up to `limit`.
pub fn since_shown(ui: &egui::Ui, id: Id, limit: f32) -> f32 {
    let now = ui.input(|input| input.time);
    let (mut first, last) = ui.data(|data| data.get_temp(id)).unwrap_or((now, now));
    if now - last > GAP {
        first = now;
    }
    ui.data_mut(|data| data.insert_temp(id, (first, now)));
    let passed = (now - first) as f32;
    if !enabled(ui) || passed >= limit {
        return limit;
    }
    next_frame(ui);
    passed
}

/// A band of light that crosses `rect`, with its round corners, while `share` runs from 0 to 1.
pub fn sheen(painter: &Painter, rect: Rect, radius: impl Into<f32>, share: f32) {
    const COLUMNS: u32 = 48;
    let radius = radius.into().min(rect.height() / 2.0);
    let half = (rect.width() * 0.3).max(24.0);
    let middle = egui::lerp(rect.left() - half..=rect.right() + half, share);
    let left = (middle - half).max(rect.left());
    let right = (middle + half).min(rect.right());
    if left >= right {
        return;
    }
    let mut mesh = Mesh::default();
    for column in 0..=COLUMNS {
        let x = egui::lerp(left..=right, column as f32 / COLUMNS as f32);
        let light = 1.0 - ((x - middle) / half).abs().min(1.0);
        let color = Color32::from_white_alpha((70.0 * light * (share * PI).sin()) as u8);
        let corner = (radius - (x - rect.left()).min(rect.right() - x)).max(0.0);
        let inset = radius - (radius * radius - corner * corner).max(0.0).sqrt();
        mesh.colored_vertex(pos2(x, rect.top() + inset), color);
        mesh.colored_vertex(pos2(x, rect.bottom() - inset), color);
    }
    for first in (0..COLUMNS * 2).step_by(2) {
        mesh.add_triangle(first, first + 1, first + 2);
        mesh.add_triangle(first + 1, first + 2, first + 3);
    }
    painter.add(mesh);
}

/// The band of light, again and again while something is busy.
pub fn busy(ui: &egui::Ui, rect: Rect) {
    if enabled(ui) {
        let share = (ui.input(|input| input.time) / 0.9).fract() as f32;
        sheen(ui.painter(), rect, 3.0, share);
        next_frame(ui);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Draws frames 33 ms apart; returns the results and whether movement continues.
    pub fn frames<R>(count: u32, animation_time: f32, mut draw: impl FnMut(&mut egui::Ui, u32) -> R) -> (Vec<R>, bool) {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = animation_time);
        let mut results = Vec::new();
        let mut moving = false;
        for frame in 0..count {
            let input = egui::RawInput { time: Some(f64::from(frame) * 0.033), ..Default::default() };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| results.push(draw(ui, frame)));
            });
            moving = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay <= FRAME;
        }
        (results, moving)
    }

    #[test]
    fn a_readout_glides_to_its_value_and_then_rests() {
        let draw = |ui: &mut egui::Ui, frame| glide(ui, Id::new(1), if frame == 0 { 0.2 } else { 0.8 });
        let (shown, moving) = frames(60, 0.16, draw);
        assert_eq!(shown[0], 0.2);
        assert!(shown[1] > 0.2 && shown[1] < 0.8 && shown.is_sorted());
        assert!(shown.last() == Some(&0.8) && !moving);
        assert_eq!(frames(2, 0.0, draw).0, [0.2, 0.8], "animations are off in Windows");
    }

    #[test]
    fn a_change_plays_once() {
        let draw = |ui: &mut egui::Ui, frame| after_change(ui, Id::new(1), frame >= 5, 0.5);
        let (shares, moving) = frames(40, 0.16, draw);
        assert_eq!(shares[..5], [None; 5], "the first value is no change");
        assert_eq!(shares[5], Some(0.0));
        assert!(shares[19].is_some_and(|share| share > 0.9));
        assert!(shares[22..].iter().all(Option::is_none) && !moving);
        assert!(frames(40, 0.0, draw).0.iter().all(Option::is_none));
    }

    #[test]
    fn an_entrance_ends() {
        let draw = |ui: &mut egui::Ui, _| since_shown(ui, Id::new(1), 0.6);
        let (passed, moving) = frames(30, 0.16, draw);
        assert!(passed[0] == 0.0 && passed.is_sorted() && passed[29] == 0.6 && !moving);
        assert_eq!(frames(1, 0.0, draw).0, [0.6]);
    }
}
