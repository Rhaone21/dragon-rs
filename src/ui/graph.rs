//! Temperature history: the newest sample is at the right edge.

use std::collections::VecDeque;

use dragon_rs::control::HISTORY;
use eframe::egui::{
    self, epaint::Vertex, pos2, vec2, Align2, Color32, FontId, Mesh, Pos2, Rect, Sense, Shape, Stroke,
};

use crate::theme::{self, ACCENT, HOT, LINE, PANEL, SERIES_2, TEXT, TEXT_DIM, WELL};

const LOW: f32 = 30.0;
const HIGH: f32 = 100.0;
/// Where `theme::temperature` turns to "Panas".
const LIMIT: f32 = 90.0;
/// The service takes one sample every two seconds.
const SECONDS_PER_SAMPLE: usize = 2;

pub fn show(ui: &mut egui::Ui, history: &VecDeque<[Option<u8>; 2]>, height: f32) {
    let size = vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    let plot = Rect::from_min_max(rect.min + vec2(0.0, 8.0), rect.max - vec2(34.0, 24.0));
    let y = |temp: f32| {
        plot.bottom() - plot.height() * (temp.clamp(LOW, HIGH) - LOW) / (HIGH - LOW)
    };
    let step = plot.width() / (HISTORY - 1) as f32;
    let x = |index: usize| plot.right() - step * (history.len() - 1 - index) as f32;
    let small = || FontId::proportional(theme::SIZE_CAPTION);

    for temp in [30.0, 60.0] {
        painter.hline(plot.x_range(), y(temp), Stroke::new(1.0, LINE));
    }
    let limit = [pos2(plot.left(), y(LIMIT)), pos2(plot.right(), y(LIMIT))];
    painter.extend(Shape::dashed_line(&limit, Stroke::new(1.0, HOT.gamma_multiply(0.7)), 4.0, 4.0));
    for (temp, color) in [(30.0, TEXT_DIM), (60.0, TEXT_DIM), (LIMIT, HOT)] {
        let at = pos2(rect.right(), y(temp));
        painter.text(at, Align2::RIGHT_CENTER, format!("{temp}\u{b0}"), small(), color);
    }
    painter.text(rect.left_bottom(), Align2::LEFT_BOTTOM, "5 menit lalu", small(), TEXT_DIM);
    painter.text(pos2(plot.right(), rect.bottom()), Align2::RIGHT_BOTTOM, "sekarang", small(), TEXT_DIM);

    for (series, color) in [(1, SERIES_2), (0, ACCENT)] {
        let points: Vec<Option<Pos2>> = history
            .iter()
            .enumerate()
            .map(|(index, temps)| temps[series].map(|temp| pos2(x(index), y(temp.into()))))
            .collect();
        // A missing reading breaks the line instead of joining the samples around it.
        for run in points.split(Option::is_none) {
            let run: Vec<Pos2> = run.iter().copied().flatten().collect();
            if let [point] = run[..] {
                painter.circle_filled(point, 2.0, color);
            } else if run.len() > 1 {
                if series == 0 {
                    painter.add(fade(&run, plot.bottom(), color));
                }
                painter.line(run, Stroke::new(2.0, color));
            }
        }
        if let Some(Some(last)) = points.last() {
            painter.circle(*last, 4.0, color, Stroke::new(2.0, PANEL));
        }
    }

    let Some(pointer) = response.hover_pos().filter(|_| !history.is_empty()) else { return };
    let back = ((plot.right() - pointer.x) / step).round().max(0.0) as usize;
    let Some(index) = (history.len() - 1).checked_sub(back) else { return };
    painter.vline(x(index), plot.y_range(), Stroke::new(1.0, TEXT_DIM));
    let value = |temp: Option<u8>| temp.map_or("-".into(), |temp| format!("{temp}\u{b0}"));
    let [cpu, gpu] = history[index];
    let ago = match back * SECONDS_PER_SAMPLE {
        0 => "sekarang".into(),
        seconds if seconds < 60 => format!("{seconds} detik lalu"),
        seconds => format!("{} menit {} detik lalu", seconds / 60, seconds % 60),
    };
    let text = format!("CPU {}   GPU {}   {ago}", value(cpu), value(gpu));
    let text = painter.layout_no_wrap(text, small(), TEXT);
    let size = text.size() + vec2(20.0, 12.0);
    let left = (x(index) - size.x / 2.0).clamp(rect.left(), (plot.right() - size.x).max(rect.left()));
    let label = Rect::from_min_size(pos2(left, plot.top()), size);
    painter.rect_filled(label, theme::RADIUS_CONTROL, WELL);
    painter.galley(label.min + vec2(10.0, 6.0), text, TEXT);
}

/// The area under a line, fading out towards `bottom`.
fn fade(line: &[Pos2], bottom: f32, color: Color32) -> Shape {
    let mut mesh = Mesh::default();
    let top = line.iter().fold(bottom, |top, point| top.min(point.y));
    for (index, point) in line.iter().enumerate() {
        let strength = 0.30 * (bottom - point.y) / (bottom - top).max(1.0);
        for (pos, color) in [
            (*point, color.gamma_multiply(strength)),
            (pos2(point.x, bottom), Color32::TRANSPARENT),
        ] {
            mesh.vertices.push(Vertex { pos, uv: egui::epaint::WHITE_UV, color });
        }
        if index > 0 {
            let i = 2 * index as u32;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    Shape::mesh(mesh)
}
