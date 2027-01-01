//! The five pages of the window.

use dragon_rs::{
    control::{Options, Request, Status},
    device::{webcam_on, PowerMode},
    fan::{Fan, Profile, MAX_DUTY},
    games,
    history::{self, DAY, SLOT},
    keyboard::Light,
    sensors::Snapshot,
    tools::Junk,
};
use eframe::egui::{
    self, vec2, Align, Align2, FontId, Layout, Rect, RichText, Sense, Stroke, WidgetInfo, WidgetType,
};

use super::{
    curve::curve_editor,
    graph, motion,
    widgets::{
        bar, bytes, chip, decimal, dim, fan_speed, figure, focus_ring, fullness, heading, health, icons,
        meter, panel, primary, ring, secondary, segmented, swatch, switch, thousands, title, Released,
    },
};
use crate::{
    local::Job,
    theme::{self, ACCENT, ACCENT_DEEP, GAP, HOT, LINE, OK, PANEL, SERIES_2, TEXT, TEXT_DIM, WARN, WELL},
    ui::Range,
    App,
};

const SIDE: f32 = 272.0;
/// Heights on the first page: its mode panel, the panels at the right, and the left panel
/// without the graph.
const MODE_STRIP: f32 = 112.0;
const SIDE_HEIGHT: f32 = 526.0;
const READOUTS: f32 = 257.0;

struct Mode {
    name: &'static str,
    hint: &'static str,
    icon: &'static str,
}

fn mode(mode: PowerMode) -> Mode {
    let (name, hint, icon) = match mode {
        PowerMode::Extreme => ("Ekstrem", "Tenaga penuh untuk game berat. Paling panas.", icons::BOLT),
        PowerMode::Sport => ("Sport", "Tenaga tinggi untuk kerja berat.", icons::GAUGE),
        PowerMode::Balanced => ("Seimbang", "Tenaga dan panas seimbang untuk harian.", icons::GAUGE_HALF),
        PowerMode::Eco => ("Super hemat", "Paling irit. CPU bisa turun ke 0,8 GHz, jadi lemot.", icons::LEAF),
    };
    Mode { name, hint, icon }
}

/// The service's status, or a spinner while there is none yet.
fn hardware(ui: &mut egui::Ui, app: &App) -> Option<Status> {
    if app.status.is_none() && app.problem.is_none() {
        ui.vertical_centered(|ui| ui.spinner());
    }
    app.status.clone()
}

/// A wide column and a fixed one at its right, both starting at the top. The second one also
/// gets the bottom edge of the first.
fn split(
    ui: &mut egui::Ui,
    app: &mut App,
    main: impl FnOnce(&mut egui::Ui, &mut App),
    side: impl FnOnce(&mut egui::Ui, &mut App, f32),
) {
    let width = ui.available_width() - SIDE - GAP;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        let column = |ui: &mut egui::Ui, width: f32| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        };
        let bottom = ui
            .vertical(|ui| {
                column(ui, width);
                main(ui, app);
            })
            .response
            .rect
            .bottom();
        ui.vertical(|ui| {
            column(ui, SIDE);
            side(ui, app, bottom);
        });
    });
}

fn right(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    ui.with_layout(Layout::right_to_left(Align::Center), content);
}

pub fn home(ui: &mut egui::Ui, app: &mut App) {
    let Some(status) = hardware(ui, app) else {
        split(ui, app, memory_panel, |ui, app, _| storage_panel(ui, app, 0.0));
        return;
    };
    // The left panel ends above the mode panel, but never before the panels at its right do.
    let left = (ui.available_height() - MODE_STRIP - GAP).max(SIDE_HEIGHT);
    let graph = left - READOUTS;
    split(
        ui,
        app,
        |ui, app| {
            panel(ui, |ui| {
                if let Some(snapshot) = &status.snapshot {
                    readouts(ui, snapshot);
                    ui.add_space(GAP);
                }
                legend(ui, &mut app.range);
                let step = match app.range {
                    Range::Live => return graph::show(ui, &status.history, graph),
                    Range::Day => SLOT,
                    Range::Month => DAY,
                };
                let count = if step == DAY { 30 } else { (DAY / SLOT) as usize };
                let now = history::now();
                let steps = history::steps(&app.local.records, now, history::local_offset(), step, count);
                graph::records(ui, &steps, step, graph);
            });
        },
        |ui, app, bottom| {
            memory_panel(ui, app);
            storage_panel(ui, app, bottom);
        },
    );
    mode_strip(ui, app, &status);
}

fn readouts(ui: &mut egui::Ui, s: &Snapshot) {
    ui.spacing_mut().item_spacing.x = 36.0;
    ui.columns(2, |columns| {
        let load = s.cpu_load.map_or("N/A".into(), |v| format!("{v:.0}%"));
        let clock = s.cpu_mhz.map_or("N/A".into(), |v| decimal(v / 1000.0, 2) + " GHz");
        readout(&mut columns[0], "CPU", s.cpu_temp, "N/A", s.cpu_rpm, &format!("Beban {load}, {clock}"));
        let missing = if s.gpu_asleep { "Tidur" } else { "N/A" };
        let state = if s.gpu_asleep { "Hemat daya" } else { "Aktif" };
        readout(&mut columns[1], "GPU", s.gpu_temp, missing, s.gpu_rpm, state);
    });
}

fn readout(ui: &mut egui::Ui, name: &str, temp: Option<u8>, missing: &str, rpm: Option<u32>, extra: &str) {
    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 82.0), Sense::hover());
    let spoken = temp.map_or(missing.to_string(), |t| format!("{t} derajat"));
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, format!("Suhu {name}: {spoken}")));
    let painter = ui.painter();
    // Aligned on the cap height of the figures instead of on their line box.
    let base = rect.bottom() + 8.0;
    let left = egui::pos2(rect.left() - 3.0, base);
    let end = match temp {
        Some(t) => {
            let size = theme::display(theme::SIZE_READOUT);
            let number = painter.text(left, Align2::LEFT_BOTTOM, t, size, TEXT);
            let top = number.right_top() + vec2(4.0, 13.0);
            painter.text(top, Align2::LEFT_TOP, "\u{b0}C", theme::display(24.0), TEXT_DIM);
            number.right() + 44.0
        }
        None => {
            let size = theme::display(44.0);
            painter.text(left - vec2(0.0, 14.0), Align2::LEFT_BOTTOM, missing, size, TEXT_DIM).right() + 12.0
        }
    };
    let name_at = egui::pos2(end, rect.bottom() - 28.0);
    painter.text(name_at, Align2::LEFT_BOTTOM, name, theme::heading(theme::SIZE_HEADING), TEXT);
    if let Some((color, word)) = temp.map(theme::temperature) {
        let at = egui::pos2(end, rect.bottom() - 9.0);
        painter.text(at, Align2::LEFT_BOTTOM, word, FontId::proportional(theme::SIZE_BODY), color);
    }
    fan_speed(ui, rpm);
    ui.horizontal(|ui| {
        ui.label(dim("Kipas"));
        let rpm = rpm.map_or("N/A".into(), thousands);
        ui.label(RichText::new(rpm).font(theme::display(17.0)));
        ui.label(dim("RPM"));
        right(ui, |ui| {
            ui.label(dim(extra));
        });
    });
}

fn legend(ui: &mut egui::Ui, range: &mut Range) {
    // As high as the choices, so the text beside them is centred on them.
    ui.spacing_mut().interact_size.y = 40.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(heading("Riwayat suhu"));
        ui.add_space(8.0);
        let names = if *range == Range::Live { ["CPU", "GPU"] } else { ["CPU tertinggi", "Rata-rata"] };
        for (name, color) in names.into_iter().zip([ACCENT, SERIES_2]) {
            let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 4.0, color);
            ui.label(dim(name));
        }
        right(ui, |ui| {
            let options = [(Range::Live, "5 menit"), (Range::Day, "24 jam"), (Range::Month, "30 hari")];
            if let Some(chosen) = segmented(ui, "range", 228.0, &options, Some(*range), true) {
                *range = chosen;
            }
        });
    });
}

fn mode_strip(ui: &mut egui::Ui, app: &mut App, status: &Status) {
    let current = status.snapshot.as_ref().and_then(|s| s.power_mode);
    panel(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(heading("Mode performa"));
            right(ui, |ui| {
                ui.label(dim(current.map_or("Mode tidak dikenal", |current| mode(current).hint)));
            });
        });
        let options = PowerMode::ALL.map(|value| (value, mode(value).name));
        let width = ui.available_width();
        if let Some(value) = segmented(ui, "mode", width, &options, current, !app.busy) {
            app.send(Request::Power(value));
        }
    });
}

fn memory_panel(ui: &mut egui::Ui, app: &mut App) {
    panel(ui, |ui| {
        ui.label(heading("Memori"));
        let released = released(ui, app);
        memory_usage(ui, app, released);
        ui.add_space(4.0);
        ui.horizontal(|ui| free_memory(ui, app, secondary("Bebaskan"), released));
    });
}

/// The memory that was just freed, while its animation runs.
fn released(ui: &egui::Ui, app: &App) -> Released {
    let freed = match app.local.freed {
        Some(Ok(freed)) => Some(freed),
        _ => None,
    };
    let progress = motion::after_change(ui, egui::Id::new("freed"), freed, 2.0);
    match (freed, app.local.memory, progress) {
        (Some(freed), Some(memory), Some(progress)) if memory.total > 0 => {
            Released { share: freed as f32 / memory.total as f32, progress }
        }
        _ => Released { share: 0.0, progress: 1.0 },
    }
}

/// The large version on the tools page.
fn memory_hero(ui: &mut egui::Ui, app: &mut App) {
    panel(ui, |ui| {
        let released = released(ui, app);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 32.0;
            let share = app.local.memory.map_or(0.0, |memory| memory.share());
            ring(ui, "Memori terpakai", share, released, app.local.busy && app.local.freeing);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                ui.add_space(8.0);
                ui.label(heading("Bebaskan memori"));
                match app.local.memory {
                    Some(memory) => ui.horizontal(|ui| {
                        ui.label(figure(bytes(memory.total - memory.used)));
                        ui.label(dim(format!("kosong dari {}", bytes(memory.total))));
                    }),
                    None => ui.horizontal(|ui| {
                        ui.label(figure("N/A"));
                    }),
                };
                let note = "Program yang butuh memori akan mengambilnya lagi, jadi angkanya bisa naik pelan-pelan.";
                ui.label(dim(note));
                ui.add_space(8.0);
                let button = primary("Bebaskan memori").min_size(vec2(200.0, 44.0));
                ui.horizontal(|ui| free_memory(ui, app, button, released));
            });
        });
    });
}

fn memory_usage(ui: &mut egui::Ui, app: &App, released: Released) {
    let Some(memory) = app.local.memory else {
        ui.label(figure("N/A"));
        return;
    };
    ui.horizontal(|ui| {
        ui.label(figure(format!("{:.0}%", memory.share() * 100.0)));
        ui.label(dim(format!("{} dari {}", bytes(memory.used), bytes(memory.total))));
    });
    meter(ui, memory.share(), released, app.local.busy && app.local.freeing);
}

fn free_memory(ui: &mut egui::Ui, app: &mut App, button: egui::Button, released: Released) {
    if ui.add_enabled(!app.local.busy, button).clicked() {
        app.local.freed = None;
        app.start(Job::FreeMemory);
    }
    match &app.local.freed {
        Some(Ok(freed)) => ui.colored_label(OK, format!("{} lega", counted(*freed, released.progress))),
        Some(Err(error)) => ui.colored_label(HOT, error),
        None => ui.label(""),
    };
}

/// Counts up to `value` in the first half of `progress`.
fn counted(value: u64, progress: f32) -> String {
    bytes((value as f64 * f64::from(motion::ease_out(progress * 2.0))) as u64)
}

/// Reaches down to `bottom` if its content is shorter.
fn storage_panel(ui: &mut egui::Ui, app: &mut App, bottom: f32) {
    panel(ui, |ui| {
        ui.set_min_height((bottom - ui.max_rect().top() - 18.0).max(0.0));
        ui.label(heading("Penyimpanan"));
        for (letter, usage) in &app.local.volumes {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(format!("{letter}:"));
                if let (color, Some(word)) = fullness(usage.share()) {
                    ui.label(RichText::new(icons::WARNING).font(theme::icon(14.0)).color(color));
                    ui.label(dim(word).color(color));
                }
                right(ui, |ui| {
                    ui.label(dim(format!("{} kosong", bytes(usage.total - usage.used))));
                });
            });
            meter(ui, usage.share(), Released::default(), false);
            ui.label(dim(format!("{} dari {}", bytes(usage.used), bytes(usage.total))));
        }
    });
}

pub fn performance(ui: &mut egui::Ui, app: &mut App) {
    ui.label(title("Performa"));
    let Some(status) = hardware(ui, app) else { return };
    let current = status.snapshot.as_ref().and_then(|s| s.power_mode);
    ui.columns(PowerMode::ALL.len(), |columns| {
        for (ui, value) in columns.iter_mut().zip(PowerMode::ALL) {
            if mode_tile(ui, &mode(value), current == Some(value), !app.busy) && current != Some(value) {
                app.send(Request::Power(value));
            }
        }
    });
    if status.snapshot.is_some() && current.is_none() {
        ui.colored_label(WARN, "Laptop melaporkan mode yang tidak dikenal.");
    }
    let height = ui.available_height();
    split(
        ui,
        app,
        |ui, app| fan_curve(ui, app, &status, (height - 176.0).clamp(190.0, 420.0)),
        |ui, _, _| {
            if let Some(snapshot) = &status.snapshot {
                panel(ui, |ui| {
                    ui.label(heading("Putaran kipas"));
                    for (name, rpm) in [("CPU", snapshot.cpu_rpm), ("GPU", snapshot.gpu_rpm)] {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(name);
                            right(ui, |ui| {
                                ui.label(dim("RPM"));
                                let rpm = rpm.map_or("N/A".into(), thousands);
                                ui.label(RichText::new(rpm).font(theme::display(17.0)));
                            });
                        });
                        fan_speed(ui, rpm);
                    }
                });
            }
        },
    );
    game_panel(ui, app, &status);
}

/// Lets the user list the games that get speed and cooling by themselves.
fn game_panel(ui: &mut egui::Ui, app: &mut App, status: &Status) {
    let options = &status.options;
    let mut wanted = options.clone();
    panel(ui, |ui| {
        ui.spacing_mut().interact_size.y = 36.0;
        ui.horizontal(|ui| {
            ui.label(heading("Profil game"));
            match &status.game {
                Some(game) => ui.colored_label(OK, format!("Aktif: {}", games::title(game))),
                None => ui.label(dim(if options.games_off { "Mati" } else { "Menunggu game" })),
            };
            right(ui, |ui| {
                if switch(ui, "Profil game", !options.games_off, !app.busy) {
                    wanted.games_off = !options.games_off;
                }
            });
        });
        ui.label(dim("Game di daftar ini otomatis dapat mode Sport dan kipas Dingin. Selesai main, setelanmu kembali."));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for game in &options.games {
                if chip(ui, games::title(game), icons::REMOVE, "Hapus", !app.busy).clicked() {
                    wanted.games.retain(|other| other != game);
                }
            }
            let name = if app.choose_games { "Tutup daftar" } else { "Tambah game" };
            if ui.add(secondary(name)).clicked() {
                app.choose_games = !app.choose_games;
                if app.choose_games {
                    app.ask(Job::Games);
                }
            }
        });
        if !app.choose_games {
            return;
        }
        ui.label(dim("Dari catatan game Windows dan program yang sedang terbuka:"));
        let Some(candidates) = &app.local.games else {
            ui.spinner();
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for game in candidates.iter().filter(|game| !options.games.contains(&game.program)) {
                let response = chip(ui, games::title(&game.program), icons::ADD, "Tambah", !app.busy);
                if response.on_hover_text(&game.path).clicked() {
                    wanted.games.push(game.program.clone());
                }
            }
        });
    });
    if wanted != *options {
        app.send(Request::SetOptions(wanted));
    }
}

fn mode_tile(ui: &mut egui::Ui, mode: &Mode, current: bool, enabled: bool) -> bool {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 128.0), sense);
    response.widget_info(|| {
        WidgetInfo::selected(WidgetType::RadioButton, enabled, current, mode.name)
    });
    let time = ui.style().animation_time;
    let selected = ui.ctx().animate_bool_with_time(response.id, current, time);
    let idle = if response.hovered() { WELL } else { PANEL };
    ui.painter().rect_filled(rect, theme::RADIUS, idle.lerp_to_gamma(ACCENT_DEEP, selected));
    let inner = rect.shrink(16.0);
    let color = if current { TEXT } else { TEXT_DIM };
    ui.painter().text(inner.left_top(), Align2::LEFT_TOP, mode.icon, theme::icon(22.0), color);
    if current {
        let font = FontId::proportional(theme::SIZE_CAPTION);
        ui.painter().text(inner.right_top(), Align2::RIGHT_TOP, "Aktif", font, TEXT);
    }
    // The layout of the columns would justify the text.
    let area = Rect::from_min_max(inner.min + vec2(0.0, 34.0), inner.max);
    let area = egui::UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min));
    ui.scope_builder(area, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.add(egui::Label::new(heading(mode.name)).selectable(false));
        let hint = dim(mode.hint).color(color);
        ui.add(egui::Label::new(hint).selectable(false).wrap());
    });
    let changed = motion::after_change(ui, response.id.with("mode"), current, 0.8);
    if let Some(share) = changed.filter(|_| current) {
        motion::sheen(ui.painter(), rect, theme::RADIUS, share);
        // A wave from the icon, clipped to the tile.
        let icon = inner.left_top() + vec2(11.0, 11.0);
        let light = TEXT.gamma_multiply(0.5 * (1.0 - share));
        let radius = 12.0 + 60.0 * motion::ease_out(share);
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        painter.circle_stroke(icon, radius, Stroke::new(2.0, light));
    }
    focus_ring(ui, &response, rect);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn fan_curve(ui: &mut egui::Ui, app: &mut App, status: &Status, height: f32) {
    panel(ui, |ui| {
        // As high as the choices, so the labels beside them are centred on them.
        ui.spacing_mut().interact_size.y = 40.0;
        ui.horizontal(|ui| {
            ui.label(heading("Kurva kipas"));
            match &status.profile {
                Some(_) => ui.colored_label(OK, "Kustom aktif"),
                None => ui.label(dim("Otomatis")),
            };
            right(ui, |ui| {
                let options = [(Fan::Cpu, "CPU"), (Fan::Gpu, "GPU")];
                if let Some(fan) = segmented(ui, "fan", 148.0, &options, Some(app.fan), true) {
                    app.fan = fan;
                }
            });
        });
        let fan = app.fan;
        let temp = status.snapshot.as_ref().and_then(|s| match fan {
            Fan::Cpu => s.cpu_temp,
            Fan::Gpu => s.gpu_temp,
        });
        let mut draft = app.draft.clone().unwrap_or(Profile::STOCK);
        let stock = status
            .snapshot
            .as_ref()
            .and_then(|s| fan.factory(&s.curve(fan)?.temps))
            .unwrap_or(fan.stock());
        curve_editor(ui, &mut draft, fan, stock, temp, height, &mut app.dragged_step);
        ui.label(dim("Geser titik untuk mengatur kipas. Garis abu-abu adalah batas terendah."));
        ui.horizontal(|ui| {
            let presets = [
                (0, "Bawaan", Profile::STOCK),
                (1, "Dingin", Profile::boosted(15)),
                (2, "Maksimal", Profile::boosted(MAX_DUTY)),
            ];
            let options = presets.each_ref().map(|(index, name, _)| (*index, *name));
            let current = presets.iter().position(|(_, _, preset)| *preset == draft);
            if let Some(index) = segmented(ui, "preset", 288.0, &options, current, true) {
                draft = presets[index].2.clone();
            }
            // The stock curve is what automatic mode already uses.
            let wanted = Some(draft.clone()).filter(|d| *d != Profile::STOCK);
            let changed = wanted != status.profile;
            right(ui, |ui| {
                if !changed {
                    ui.label(dim("Sudah terpasang"));
                } else if ui.add_enabled(!app.busy, primary("Terapkan")).clicked() {
                    app.send(wanted.map_or(Request::Automatic, Request::SetProfile));
                }
            });
        });
        app.draft = Some(draft);
    });
}

pub fn device(ui: &mut egui::Ui, app: &mut App) {
    ui.label(title("Perangkat"));
    let Some(status) = hardware(ui, app) else { return };
    panel(ui, |ui| {
        light_settings(ui, app, status.light);
        divider(ui);
        let webcam = status.snapshot.as_ref().and_then(|s| s.devices).map(webcam_on);
        setting(ui, icons::CAMERA, "Webcam", "Kalau mati, kamera hilang dari semua aplikasi.", |ui| {
            match webcam {
                Some(on) if switch(ui, "Webcam", on, !app.busy) => app.send(Request::Webcam(!on)),
                Some(_) => {}
                None => {
                    ui.label(dim("Tidak terbaca"));
                }
            }
        });
        divider(ui);
        let hint = "Notifikasi kalau suhu 90\u{b0} ke atas sekitar 3 menit, selama aplikasi ini terbuka.";
        setting(ui, icons::WARNING, "Peringatan panas", hint, |ui| {
            let off = status.options.heat_warning_off;
            if switch(ui, "Peringatan panas", !off, !app.busy) {
                let options = Options { heat_warning_off: !off, ..status.options.clone() };
                app.send(Request::SetOptions(options));
            }
        });
    });
}

/// Colours for the keyboard, as strong as its lamps show them.
const COLORS: [(&str, [u8; 3]); 7] = [
    ("Putih", [255, 255, 255]),
    ("Merah", [255, 0, 0]),
    ("Oranye", [255, 90, 0]),
    ("Hijau", [0, 255, 0]),
    ("Toska", [0, 255, 200]),
    ("Biru", [0, 60, 255]),
    ("Ungu", [170, 0, 255]),
];

fn light_settings(ui: &mut egui::Ui, app: &mut App, light: Option<Light>) {
    let hint = "SteelSeries GG bisa menimpa pilihan ini kalau dibuka.";
    setting(ui, icons::KEYBOARD, "Lampu keyboard", hint, |ui| {
        let options = [(0, "Mati"), (1, "Redup"), (2, "Sedang"), (3, "Terang")];
        let level = light.map(|light| light.level);
        if let Some(level) = segmented(ui, "light", 320.0, &options, level, !app.busy) {
            let color = light.map_or(COLORS[0].1, |light| light.color);
            app.send(Request::Light(Light { level, color }));
        }
    });
    divider(ui);
    setting(ui, icons::COLOR, "Warna lampu", "Satu warna untuk semua tombol.", |ui| {
        // The row is laid out from right to left.
        for (name, color) in COLORS.into_iter().rev() {
            let current = light.is_some_and(|light| light.color == color);
            if swatch(ui, name, color, current, !app.busy) && !current {
                // A colour that stays dark would look like a failure.
                let level = light.map(|l| l.level).filter(|level| *level > 0);
                let level = level.unwrap_or(Light::MAX_LEVEL);
                app.send(Request::Light(Light { level, color }));
            }
        }
    });
}

fn divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    // Starts below the text, so the icons read as one column.
    ui.painter().hline(rect.left() + 44.0..=rect.right(), rect.center().y, Stroke::new(1.0, LINE));
}

fn setting(ui: &mut egui::Ui, icon: &str, name: &str, hint: &str, control: impl FnOnce(&mut egui::Ui)) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::hover());
    let left = rect.left_center();
    ui.painter().text(left + vec2(4.0, 0.0), Align2::LEFT_CENTER, icon, theme::icon(20.0), TEXT_DIM);
    let text = left + vec2(44.0, 0.0);
    let name_font = FontId::proportional(theme::SIZE_BODY + 1.0);
    ui.painter().text(text - vec2(0.0, 1.0), Align2::LEFT_BOTTOM, name, name_font, TEXT);
    let hint_font = FontId::proportional(theme::SIZE_CAPTION);
    ui.painter().text(text + vec2(0.0, 2.0), Align2::LEFT_TOP, hint, hint_font, TEXT_DIM);
    let area = egui::UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center));
    ui.scope_builder(area, control);
}

pub fn tools(ui: &mut egui::Ui, app: &mut App) {
    ui.label(title("Alat"));
    memory_hero(ui, app);
    split(
        ui,
        app,
        |ui, app| panel(ui, |ui| cleanup(ui, app)),
        storage_panel,
    );
}

fn cleanup(ui: &mut egui::Ui, app: &mut App) {
    ui.label(heading("Bersihkan disk"));
    ui.label(dim("Hitung dulu, lalu pilih yang mau dihapus."));
    ui.add_space(4.0);
    let largest = app.local.sizes.iter().flatten().map(|(_, size)| *size).max().unwrap_or(0).max(1);
    for (index, junk) in Junk::ALL.into_iter().enumerate() {
        let (name, hint) = match junk {
            Junk::TempFiles => ("File sementara", "Lebih tua dari 7 hari"),
            Junk::CrashDumps => ("Laporan crash program", "Lebih tua dari 7 hari"),
            Junk::RecycleBin => ("Recycle Bin", "Semua isinya"),
        };
        let size = app.local.sizes.as_ref().map(|sizes| sizes[index].1);
        ui.horizontal(|ui| {
            // The normal radius would turn the small box into a circle.
            let widgets = &mut ui.visuals_mut().widgets;
            for widget in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
                widget.corner_radius = 4.into();
                widget.fg_stroke = Stroke::new(2.0, TEXT);
            }
            ui.spacing_mut().icon_width = 20.0;
            ui.spacing_mut().interact_size.y = 32.0;
            if ui.checkbox(&mut app.selected[index], name).changed() {
                app.confirm_clean = false;
            }
            ui.label(dim(hint));
            right(ui, |ui| {
                let size = size.map_or("-".into(), bytes);
                ui.label(RichText::new(size).font(theme::display(18.0)));
            });
        });
        let share = size.map_or(0.0, |size| size as f32 / largest as f32);
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
        let share = motion::glide(ui, response.id, share);
        ui.painter().rect_filled(rect, 2, WELL);
        let filled = Rect::from_min_size(rect.min, vec2(rect.width() * share, rect.height()));
        let color = if app.selected[index] { ACCENT } else { TEXT_DIM };
        ui.painter().rect_filled(filled, 2, color);
        if app.local.busy && !app.local.freeing {
            motion::busy(ui, rect);
        }
    }
    ui.add_space(8.0);
    cleanup_buttons(ui, app);
}

fn cleanup_buttons(ui: &mut egui::Ui, app: &mut App) {
    let selected: Vec<Junk> =
        Junk::ALL.into_iter().zip(app.selected).filter(|(_, on)| *on).map(|(junk, _)| junk).collect();
    let total: Option<u64> = app
        .local
        .sizes
        .as_ref()
        .map(|sizes| sizes.iter().filter(|(junk, _)| selected.contains(junk)).map(|(_, size)| size).sum());
    let progress = motion::after_change(ui, egui::Id::new("cleaned"), app.local.cleaned, 2.0);
    ui.horizontal(|ui| {
        if app.local.busy {
            ui.spinner();
            return;
        }
        // Nothing can be deleted before its size was shown.
        let Some(total) = total else {
            if ui.add(primary("Hitung ukuran")).clicked() {
                app.local.cleaned = None;
                app.start(Job::Scan);
            }
            return;
        };
        if app.confirm_clean {
            if ui.add(primary(format!("Ya, hapus {}", bytes(total)))).clicked() {
                app.start(Job::Clean(selected));
            }
            if ui.add(secondary("Batal")).clicked() {
                app.confirm_clean = false;
            }
            ui.colored_label(WARN, "Tidak bisa dikembalikan.");
            return;
        }
        let delete = primary(format!("Hapus {}", bytes(total)));
        if ui.add_enabled(total > 0, delete).clicked() {
            app.confirm_clean = true;
        }
        if ui.add(secondary("Hitung ulang")).clicked() {
            app.local.cleaned = None;
            app.start(Job::Scan);
        }
        if let Some(cleaned) = app.local.cleaned {
            ui.colored_label(OK, format!("{} dihapus", counted(cleaned, progress.unwrap_or(1.0))));
        }
    });
}

pub fn info(ui: &mut egui::Ui, app: &mut App) {
    ui.label(title("Info sistem"));
    split(
        ui,
        app,
        |ui, app| {
            panel(ui, |ui| {
                if app.local.info.is_empty() {
                    ui.label(dim("Membaca..."));
                }
                let firmware = app.status.as_ref().map(|status| ("Firmware EC", status.firmware.as_str()));
                let info = app.local.info.iter().map(|(name, value)| (*name, value.as_str()));
                let drives = app.local.drives.iter().map(|drive| ("Drive", drive.as_str()));
                let mut previous = "";
                for (name, value) in info.chain(drives).chain(firmware) {
                    // A repeated name is shown once, so the values below it read as a group.
                    fact(ui, 124.0, if name == previous { "" } else { name }, value);
                    previous = name;
                }
            });
            details_panel(ui, app);
        },
        |ui, app, _| {
            battery_panel(ui, app);
            storage_panel(ui, app, 0.0);
        },
    );
}

fn fact(ui: &mut egui::Ui, width: f32, name: &str, value: &str) {
    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
        let font = FontId::proportional(theme::SIZE_BODY);
        ui.painter().text(rect.left_top(), Align2::LEFT_TOP, name, font, TEXT_DIM);
        ui.add(egui::Label::new(value).wrap());
    });
}

/// Closed at first: few people need it, and it takes a moment to read.
fn details_panel(ui: &mut egui::Ui, app: &mut App) {
    panel(ui, |ui| {
        ui.spacing_mut().interact_size.y = 36.0;
        ui.horizontal(|ui| {
            ui.label(heading("Detail teknis"));
            right(ui, |ui| {
                let name = if app.show_details { "Sembunyikan" } else { "Tampilkan" };
                if ui.add(secondary(name)).clicked() {
                    app.show_details = !app.show_details;
                    if app.show_details && app.local.details.is_none() {
                        app.ask(Job::Details);
                    }
                }
            });
        });
        if !app.show_details {
            return;
        }
        let Some(groups) = &app.local.details else {
            ui.label(dim("Membaca..."));
            return;
        };
        for group in groups {
            ui.add_space(8.0);
            ui.label(heading(group.name));
            ui.spacing_mut().item_spacing.y = 4.0;
            for (name, value) in &group.rows {
                fact(ui, 184.0, name, value);
            }
        }
    });
}

fn battery_panel(ui: &mut egui::Ui, app: &App) {
    panel(ui, |ui| {
        ui.label(heading("Kesehatan baterai"));
        let Some(battery) = app.local.battery else {
            // The hardware list arrives in the same report.
            let reading = app.local.info.is_empty();
            ui.label(dim(if reading { "Membaca..." } else { "Tidak terbaca" }));
            return;
        };
        let (color, word) = health(battery.health());
        ui.horizontal(|ui| {
            ui.label(figure(format!("{:.0}%", battery.health() * 100.0)));
            ui.label(dim(word).color(color));
        });
        bar(ui, battery.health(), color);
        ui.add_space(4.0);
        let capacity = |mwh: u32| format!("{} Wh", decimal(f64::from(mwh) / 1000.0, 1));
        for (name, value) in [
            ("Isi penuh sekarang", capacity(battery.full)),
            ("Isi penuh saat baru", capacity(battery.design)),
            ("Siklus isi", battery.cycles.map_or("Tidak dicatat".into(), |cycles| cycles.to_string())),
        ] {
            ui.horizontal(|ui| {
                ui.label(dim(name));
                right(ui, |ui| {
                    ui.label(value);
                });
            });
        }
        if app.local.battery_history.len() > 1 {
            ui.add_space(4.0);
            ui.label(dim("Perubahan kesehatan"));
            graph::battery(ui, &app.local.battery_history, 120.0);
        }
    });
}
