//! Charts over time: the newest value is at the right edge.

use std::collections::VecDeque;

use dragon_rs::{
    battery::Past,
    control::HISTORY,
    history::{Record, DAY, SLOT},
};
use eframe::egui::{
    self, epaint::Vertex, pos2, vec2, Align2, Color32, FontId, Mesh, Pos2, Rect, Sense, Shape, Stroke,
};

use crate::theme::{self, ACCENT, HOT, LINE, PANEL, SERIES_2, TEXT, TEXT_DIM, WELL};

/// Where `theme::temperature` turns to "Panas".
const LIMIT: f32 = 90.0;
/// The service takes one sample every two seconds.
const SECONDS_PER_SAMPLE: usize = 2;
/// Points in the battery chart; more would not fit in its narrow panel.
pub const BATTERY_POINTS: usize = 60;

struct Scale<'a> {
    low: f32,
    high: f32,
    grid: &'a [f32],
    /// A dashed line for a value that should not be reached.
    limit: Option<f32>,
    unit: &'a str,
    left: &'a str,
}

const TEMPERATURE: Scale =
    Scale { low: 30.0, high: 100.0, grid: &[30.0, 60.0], limit: Some(LIMIT), unit: "\u{b0}", left: "" };

fn degrees(temp: Option<u8>) -> String {
    temp.map_or("-".into(), |temp| format!("{temp}\u{b0}"))
}

pub fn show(ui: &mut egui::Ui, history: &VecDeque<[Option<u8>; 2]>, height: f32) {
    let values: Vec<_> = history.iter().map(|temps| temps.map(|temp| temp.map(f32::from))).collect();
    let scale = Scale { left: "5 menit lalu", ..TEMPERATURE };
    chart(ui, height, &scale, HISTORY, &values, |index| {
        let [cpu, gpu] = history[index];
        let ago = match (history.len() - 1 - index) * SECONDS_PER_SAMPLE {
            0 => "sekarang".into(),
            seconds if seconds < 60 => format!("{seconds} detik lalu"),
            seconds => format!("{} menit {} detik lalu", seconds / 60, seconds % 60),
        };
        format!("CPU {}   GPU {}   {ago}", degrees(cpu), degrees(gpu))
    });
}

/// Highest and average CPU temperature per step of `SLOT` or `DAY` minutes.
pub fn records(ui: &mut egui::Ui, records: &[Option<Record>], step: u64, height: f32) {
    let values: Vec<_> = records
        .iter()
        .map(|record| [record.map(|r| f32::from(r.cpu_max)), record.map(|r| f32::from(r.cpu))])
        .collect();
    let left = if step == DAY { "30 hari lalu" } else { "24 jam lalu" };
    chart(ui, height, &Scale { left, ..TEMPERATURE }, records.len(), &values, |index| {
        let back = records.len() - 1 - index;
        let ago = match (step, back) {
            (DAY, 0) => "hari ini".into(),
            (DAY, days) => format!("{days} hari lalu"),
            (_, slots) => {
                let minutes = slots as u64 * SLOT;
                format!("{} jam {} menit lalu", minutes / 60, minutes % 60)
            }
        };
        match records[index] {
            Some(r) => format!(
                "Tertinggi {}\u{b0}   Rata-rata {}\u{b0}   GPU {}   Beban {}%   {ago}",
                r.cpu_max,
                r.cpu,
                degrees(r.gpu_max),
                r.load
            ),
            None => format!("Tidak ada catatan   {ago}"),
        }
    });
}

pub fn battery(ui: &mut egui::Ui, points: &[Past], height: f32) {
    let Some(first) = points.first() else { return };
    let values: Vec<_> = points.iter().map(|past| [Some(past.health * 100.0), None]).collect();
    // A closer view while nothing is below it.
    let low = if points.iter().all(|past| past.health >= 0.5) { 50.0 } else { 0.0 };
    let left = first.date.get(..7).unwrap_or_default();
    let grid = [low, (low + 100.0) / 2.0, 100.0];
    let scale = Scale { low, high: 100.0, grid: &grid, limit: None, unit: "%", left };
    chart(ui, height, &scale, points.len(), &values, |index| {
        format!("{:.0}%   {}", points[index].health * 100.0, points[index].date)
    });
}

/// Two series; the first one is the main one. `slots` is the number of values over the full width.
fn chart(
    ui: &mut egui::Ui,
    height: f32,
    scale: &Scale,
    slots: usize,
    values: &[[Option<f32>; 2]],
    describe: impl Fn(usize) -> String,
) {
    let size = vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    let plot = Rect::from_min_max(rect.min + vec2(0.0, 8.0), rect.max - vec2(34.0, 24.0));
    let y = |value: f32| {
        let share = (value.clamp(scale.low, scale.high) - scale.low) / (scale.high - scale.low);
        plot.bottom() - plot.height() * share
    };
    let step = plot.width() / slots.saturating_sub(1).max(1) as f32;
    let x = |index: usize| plot.right() - step * (values.len() - 1 - index) as f32;
    let small = || FontId::proportional(theme::SIZE_CAPTION);

    for value in scale.grid {
        painter.hline(plot.x_range(), y(*value), Stroke::new(1.0, LINE));
    }
    if let Some(limit) = scale.limit {
        let line = [pos2(plot.left(), y(limit)), pos2(plot.right(), y(limit))];
        painter.extend(Shape::dashed_line(&line, Stroke::new(1.0, HOT.gamma_multiply(0.7)), 4.0, 4.0));
    }
    let labels = scale.grid.iter().map(|value| (*value, TEXT_DIM));
    for (value, color) in labels.chain(scale.limit.map(|limit| (limit, HOT))) {
        let at = pos2(rect.right(), y(value));
        painter.text(at, Align2::RIGHT_CENTER, format!("{value}{}", scale.unit), small(), color);
    }
    painter.text(rect.left_bottom(), Align2::LEFT_BOTTOM, scale.left, small(), TEXT_DIM);
    painter.text(pos2(plot.right(), rect.bottom()), Align2::RIGHT_BOTTOM, "sekarang", small(), TEXT_DIM);

    if values.iter().flatten().all(Option::is_none) {
        let text = "Belum ada catatan. Yang pertama muncul sekitar 10 menit setelah service jalan.";
        let font = FontId::proportional(theme::SIZE_BODY);
        painter.text(plot.center(), Align2::CENTER_CENTER, text, font, TEXT_DIM);
        return;
    }
    for (series, color) in [(1, SERIES_2), (0, ACCENT)] {
        let points: Vec<Option<Pos2>> = values
            .iter()
            .enumerate()
            .map(|(index, pair)| pair[series].map(|value| pos2(x(index), y(value))))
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

    let Some(pointer) = response.hover_pos().filter(|_| !values.is_empty()) else { return };
    let back = ((plot.right() - pointer.x) / step).round().max(0.0) as usize;
    let Some(index) = (values.len() - 1).checked_sub(back) else { return };
    painter.vline(x(index), plot.y_range(), Stroke::new(1.0, TEXT_DIM));
    let text = painter.layout_no_wrap(describe(index), small(), TEXT);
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
