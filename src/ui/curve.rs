//! The draggable fan curve.

use dragon_rs::{
    decode::FanCurve,
    fan::{Fan, Profile, MAX_DUTY},
};
use eframe::egui::{self, pos2, vec2, Align2, FontId, Rect, Stroke};

use crate::theme::{self, ACCENT, LINE, PANEL, TEXT, TEXT_DIM, WELL};

/// `stock` is the factory curve in use now: it gives the thresholds and the lowest duties.
pub fn curve_editor(
    ui: &mut egui::Ui,
    draft: &mut Profile,
    fan: Fan,
    stock: &FanCurve,
    temp: Option<u8>,
    height: f32,
    dragged: &mut Option<usize>,
) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::click_and_drag());
    let plot = Rect::from_min_max(rect.min + vec2(34.0, 20.0), rect.max - vec2(4.0, 22.0));
    let steps = stock.duties.len();
    let column = plot.width() / steps as f32;
    let point = |step: usize, duty: u8| {
        pos2(
            plot.left() + column * (step as f32 + 0.5),
            plot.bottom() - plot.height() * f32::from(duty) / f32::from(MAX_DUTY),
        )
    };

    if response.is_pointer_button_down_on() {
        if let Some(pointer) = response.interact_pointer_pos() {
            // Keep the step chosen at the start, even if the pointer drifts sideways.
            let step = *dragged.get_or_insert_with(|| {
                (((pointer.x - plot.left()) / column).max(0.0) as usize).min(steps - 1)
            });
            let share = ((plot.bottom() - pointer.y) / plot.height()).clamp(0.0, 1.0);
            draft.set(fan, step, (share * f32::from(MAX_DUTY)).round() as u8);
        }
    } else {
        *dragged = None;
    }

    let painter = ui.painter_at(rect);
    let small = FontId::proportional(theme::SIZE_CAPTION);
    if let Some(temp) = temp {
        let active = stock.temps.iter().filter(|threshold| temp >= **threshold).count();
        let left = plot.left() + column * active as f32;
        let area = Rect::from_x_y_ranges(left..=left + column, plot.y_range());
        painter.rect_filled(area, 4.0, WELL);
    }
    for duty in [0, 50, 100] {
        let y = point(0, duty).y;
        painter.hline(plot.x_range(), y, Stroke::new(1.0, LINE));
        painter.text(pos2(rect.left(), y), Align2::LEFT_CENTER, format!("{duty}%"), small.clone(), TEXT_DIM);
    }
    let line = |duties: &[u8; 7]| (0..steps).map(|i| point(i, duties[i])).collect::<Vec<_>>();
    painter.line(line(&stock.duties), Stroke::new(1.5, TEXT_DIM));
    let duties = draft.duties_on(fan, stock);
    painter.line(line(&duties), Stroke::new(2.5, ACCENT));
    for (step, duty) in duties.iter().enumerate() {
        let center = point(step, *duty);
        painter.circle(center, 6.0, ACCENT, Stroke::new(2.0, PANEL));
        painter.text(center - vec2(0.0, 9.0), Align2::CENTER_BOTTOM, format!("{duty}%"), small.clone(), TEXT);
        let label = match step {
            0 => format!("<{}\u{b0}", stock.temps[0]),
            _ => format!("{}\u{b0}", stock.temps[step - 1]),
        };
        painter.text(pos2(center.x, rect.bottom()), Align2::CENTER_BOTTOM, label, small.clone(), TEXT_DIM);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Pos2;

    /// Feeds pointer events to the editor, which fills a 460 x 170 area at the top left.
    fn drag(path: &[Pos2]) -> Profile {
        let ctx = egui::Context::default();
        let mut draft = Profile::STOCK;
        let mut dragged = None;
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut frames = vec![vec![], vec![egui::Event::PointerMoved(path[0])]];
        frames.push(vec![button(path[0], true)]);
        frames.extend(path.iter().map(|pos| vec![egui::Event::PointerMoved(*pos)]));
        frames.push(vec![button(path[path.len() - 1], false)]);
        for events in frames {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(460.0, 400.0))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    curve_editor(ui, &mut draft, Fan::Cpu, Fan::Cpu.stock(), Some(60), 170.0, &mut dragged);
                });
            });
        }
        assert_eq!(dragged, None, "releasing the button ends the drag");
        draft
    }

    #[test]
    fn dragging_moves_the_chosen_step_only_within_its_limits() {
        // The plot spans x 34..456 in seven columns, and y 20 (100 %) to 148 (0 %).
        let last = pos2(430.0, 60.0);
        assert_eq!(drag(&[last, pos2(430.0, 20.0)]).cpu, [0, 40, 48, 56, 64, 72, 100]);
        assert_eq!(drag(&[last, pos2(100.0, 20.0)]).cpu, [0, 40, 48, 56, 64, 72, 100]);
        assert_eq!(drag(&[last, pos2(430.0, 180.0)]).cpu, Profile::STOCK.cpu);
    }
}
