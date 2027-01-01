//! Everything that draws the window. The layout follows `docs/UI-DESIGN.md`.

mod curve;
mod graph;
mod motion;
mod pages;
mod widgets;

pub use graph::BATTERY_POINTS;

use eframe::egui::{self, vec2, Align2, FontId, RichText, Sense, WidgetInfo, WidgetType};
use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

use crate::{
    theme::{self, ACCENT, ACCENT_DEEP, BG, GAP, HOT, OK, PANEL, TEXT, TEXT_DIM, WARN},
    App, Problem,
};
use widgets::{dim, focus_ring, heading, icons, panel, primary};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Performance,
    Device,
    Tools,
    Info,
}

/// Time span of the temperature graph.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Range {
    Live,
    Day,
    Month,
}

impl Page {
    const ALL: [(Self, &str, &str); 5] = [
        (Self::Home, "Beranda", icons::HOME),
        (Self::Performance, "Performa", icons::GAUGE),
        (Self::Device, "Perangkat", icons::LAPTOP),
        (Self::Tools, "Alat", icons::TOOLS),
        (Self::Info, "Info", icons::INFO),
    ];
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let rail = egui::Frame::new().fill(BG).inner_margin(egui::Margin { left: 8, right: 0, top: 8, bottom: 14 });
    egui::SidePanel::left("nav")
        .exact_width(88.0)
        .resizable(false)
        .show_separator_line(false)
        .frame(rail)
        .show(ctx, |ui| navigation(ui, app));
    let center = egui::Frame::new().fill(BG).inner_margin(egui::Margin { left: 12, right: 6, top: 8, bottom: 14 });
    egui::CentralPanel::default().frame(center).show(ctx, |ui| {
        egui::ScrollArea::vertical().auto_shrink(false).id_salt(app.page as u8).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            // Leaves room for the scroll bar, so that nothing moves when it appears.
            ui.set_width(ui.available_width() - 8.0);
            messages(ui, app);
            if let Some(share) = motion::after_change(ui, egui::Id::new("page"), app.page as u8, 0.2) {
                ui.set_opacity(0.3 + 0.7 * motion::ease_out(share));
            }
            match app.page {
                Page::Home => pages::home(ui, app),
                Page::Performance => pages::performance(ui, app),
                Page::Device => pages::device(ui, app),
                Page::Tools => pages::tools(ui, app),
                Page::Info => pages::info(ui, app),
            }
        });
    });
}

fn navigation(ui: &mut egui::Ui, app: &mut App) {
    ui.spacing_mut().item_spacing.y = 4.0;
    for (page, name, icon) in Page::ALL {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::click());
        let current = app.page == page;
        response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, current, name));
        let time = ui.style().animation_time;
        let selected = ui.ctx().animate_bool_with_time(response.id, current, time);
        let idle = if response.hovered() { PANEL } else { BG };
        ui.painter().rect_filled(rect, theme::RADIUS, idle.lerp_to_gamma(ACCENT_DEEP, selected));
        let color = if current { TEXT } else { TEXT_DIM };
        let center = rect.center();
        ui.painter().text(center - vec2(0.0, 9.0), Align2::CENTER_CENTER, icon, theme::icon(21.0), color);
        let font = FontId::proportional(theme::SIZE_CAPTION);
        ui.painter().text(center + vec2(0.0, 15.0), Align2::CENTER_CENTER, name, font, color);
        focus_ring(ui, &response, rect);
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            app.page = page;
        }
    }
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| connection(ui, app));
}

fn connection(ui: &mut egui::Ui, app: &App) {
    let sampling = app.status.as_ref().is_some_and(|s| s.snapshot.is_some());
    let failed = app.problem.is_some() || app.status.as_ref().is_some_and(|s| s.error.is_some());
    let (color, state) = match (failed, sampling) {
        (true, _) => (HOT, "Masalah"),
        (_, true) => (OK, "Terhubung"),
        _ => (TEXT_DIM, "Mencari"),
    };
    ui.label(dim(state).color(color));
    let Some(s) = app.status.as_ref().and_then(|s| s.snapshot.as_ref()) else { return };
    ui.label(dim(if s.on_ac { "Dicolok" } else { "Baterai" }));
    let battery = s.battery_percent.map_or("N/A".into(), |v| format!("{v}%"));
    ui.label(RichText::new(battery).font(theme::display(17.0)));
    ui.label(RichText::new(icons::BATTERY).font(theme::icon(20.0)).color(TEXT_DIM));
}

fn messages(ui: &mut egui::Ui, app: &App) {
    match &app.problem {
        Some(Problem::NoService) => no_service(ui),
        Some(Problem::Other(error)) => banner(ui, &format!("Service bermasalah: {error}")),
        None => {}
    }
    if let Some(error) = &app.action_error {
        banner(ui, &format!("Perubahan gagal: {error}"));
    }
    if let Some(status) = &app.status {
        if let Some(error) = &status.error {
            banner(ui, &format!("Gagal membaca sensor: {error}"));
        }
        if let Some(notice) = &status.notice {
            ui.colored_label(WARN, notice);
        }
        if let Some(heat) = &status.heat {
            ui.colored_label(WARN, crate::heat_text(heat));
        }
    }
}

fn banner(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new().fill(ACCENT).corner_radius(theme::RADIUS).inner_margin(14).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(icons::WARNING).font(theme::icon(18.0)));
            ui.label(text);
        });
    });
}

fn no_service(ui: &mut egui::Ui) {
    panel(ui, |ui| {
        ui.label(heading("Service belum jalan"));
        ui.label("Service ini yang membaca sensor dan mengatur kipas, juga saat aplikasi ini ditutup.");
        if ui.add(primary("Pasang service")).clicked() {
            install_service();
        }
    });
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Starts the installer next to this program; Windows asks for permission first.
fn install_service() {
    let Ok(program) = std::env::current_exe() else { return };
    let program = program.with_file_name("dragon-service.exe");
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            wide("runas").as_ptr(),
            wide(&program.to_string_lossy()).as_ptr(),
            wide("install").as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{app, status};
    use dragon_rs::fan::Profile;
    use eframe::egui::{pos2, Event, Rect, Modifiers, PointerButton, Pos2, RawInput};

    fn frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>) {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0)));
        let _ = ctx.run(RawInput { screen_rect, events, ..Default::default() }, |ctx| show(app, ctx));
    }

    fn drag(ctx: &egui::Context, app: &mut App, from: Pos2, to: Pos2) {
        let button = |pos, pressed| {
            let (button, modifiers) = (PointerButton::Primary, Modifiers::NONE);
            Event::PointerButton { pos, button, pressed, modifiers }
        };
        frame(ctx, app, vec![Event::PointerMoved(from)]);
        frame(ctx, app, vec![button(from, true)]);
        frame(ctx, app, vec![Event::PointerMoved(to)]);
        frame(ctx, app, vec![button(to, false)]);
        frame(ctx, app, vec![]);
    }

    #[test]
    fn every_page_opens_by_click_also_after_dragging_the_curve() {
        let (mut app, _requests) = app();
        app.status = Some(status(1));
        app.draft = Some(Profile::STOCK);
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        frame(&ctx, &mut app, vec![]);
        let click = |app: &mut App, index: usize| {
            let pos = pos2(44.0, 44.0 + 68.0 * index as f32);
            drag(&ctx, app, pos, pos);
            assert!(app.page == Page::ALL[index].0, "entry {index}");
        };
        for index in [1, 2, 3, 4, 0, 1] {
            click(&mut app, index);
        }
        drag(&ctx, &mut app, pos2(640.0, 420.0), pos2(640.0, 330.0));
        assert_ne!(app.draft, Some(Profile::STOCK), "the drag reached the curve");
        for index in [0, 1, 2] {
            click(&mut app, index);
        }
    }

    #[test]
    fn every_state_of_the_new_panels_can_be_drawn() {
        use dragon_rs::{battery::Past, games::Candidate, history::{now, Record}};
        let (mut app, _requests) = app();
        let mut status = status(1);
        status.options.games = vec!["game.exe".into()];
        status.game = Some("game.exe".into());
        status.heat = Some(dragon_rs::control::Heat { program: Some(("game.exe".into(), 80)) });
        app.status = Some(status);
        let past = |date: &str| Past { date: date.into(), health: 0.8 };
        app.local.battery_history = vec![past("2026-01-01"), past("2026-02-01")];
        app.local.battery = Some(dragon_rs::battery::Battery { full: 8, design: 10, cycles: None });
        let candidate = |name: &str| Candidate { program: name.into(), path: String::new() };
        app.local.games = Some(vec![candidate("game.exe"), candidate("other.exe")]);
        app.local.details = Some(dragon_rs::details::details());
        (app.choose_games, app.show_details) = (true, true);
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        for records in [vec![], vec![Record { minute: now(), cpu: 70, cpu_max: 90, gpu_max: None, load: 20 }]] {
            app.local.records = records;
            for range in [Range::Live, Range::Day, Range::Month] {
                app.range = range;
                for (page, ..) in Page::ALL {
                    app.page = page;
                    // With the pointer over the graph, so that its label is drawn too.
                    frame(&ctx, &mut app, vec![Event::PointerMoved(pos2(600.0, 320.0))]);
                    frame(&ctx, &mut app, vec![]);
                }
            }
        }
    }

    #[test]
    fn a_time_span_and_a_game_can_be_chosen_by_click() {
        use dragon_rs::{control::Request, games::Candidate};
        let (mut app, requests) = app();
        app.status = Some(status(1));
        let path = "D:\\game.exe".to_string();
        app.local.games = Some(vec![Candidate { program: "game.exe".into(), path }]);
        app.choose_games = true;
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        frame(&ctx, &mut app, vec![]);
        // The height of the controls depends on the fonts, so look for them.
        let mut heights = (100..400).step_by(10);
        assert!(heights.any(|y| {
            drag(&ctx, &mut app, pos2(570.0, y as f32), pos2(570.0, y as f32));
            app.range == Range::Day
        }));
        app.page = Page::Performance;
        for _ in 0..40 {
            let wheel = Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -100.0),
                modifiers: Modifiers::NONE,
            };
            frame(&ctx, &mut app, vec![Event::PointerMoved(pos2(900.0, 600.0)), wheel]);
        }
        let sent = (560..700).rev().step_by(10).find_map(|y| {
            drag(&ctx, &mut app, pos2(150.0, y as f32), pos2(150.0, y as f32));
            requests.try_recv().ok()
        });
        let Some(Request::SetOptions(options)) = sent else { panic!("{sent:?}") };
        assert_eq!(options.games, ["game.exe"]);
    }
}
