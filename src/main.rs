#![windows_subsystem = "windows"]

mod local;
mod theme;
mod ui;

use std::{io, sync::mpsc, thread, time::Duration};

use dragon_rs::{
    control::{Request, Response, Status},
    fan::{Fan, Profile},
    ipc,
};
use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
};

use local::{Job, Local, Report};
use ui::Page;

/// Faster than the service samples, so a new sample shows up quickly.
const REFRESH: Duration = Duration::from_secs(1);

struct Message {
    result: io::Result<Response>,
    /// Whether the user asked for a change, as opposed to a periodic refresh.
    action: bool,
}

/// What stands between the UI and live readings.
enum Problem {
    /// The service is not installed or not running.
    NoService,
    Other(String),
}

struct App {
    rx: mpsc::Receiver<Message>,
    requests: mpsc::Sender<Request>,
    status: Option<Status>,
    problem: Option<Problem>,
    /// Error of the last change the user asked for.
    action_error: Option<String>,
    busy: bool,
    /// The curve being edited. Set from the first status.
    draft: Option<Profile>,
    fan: Fan,
    dragged_step: Option<usize>,
    page: Page,
    local: Local,
    reports: mpsc::Receiver<Report>,
    jobs: mpsc::Sender<Job>,
    /// What the disk cleanup may delete, in the order of `Junk::ALL`.
    selected: [bool; 3],
    confirm_clean: bool,
}

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
        .expect("the bundled icon is a valid PNG");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(icon)
            .with_inner_size([1080.0, 720.0])
            .with_min_inner_size([860.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Dragon RS",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            color_title_bar(cc);
            let (tx, rx) = mpsc::channel();
            let (requests, request_rx) = mpsc::channel();
            let ctx = cc.egui_ctx.clone();
            thread::spawn(move || talk_to_service(&tx, &request_rx, &ctx));
            let (reports, jobs) = local::start(&cc.egui_ctx);
            Ok(Box::new(App::new(rx, requests, reports, jobs)))
        }),
    )
}

/// Paints the title bar like the window, so Windows keeps its snap and resize behaviour.
fn color_title_bar(cc: &eframe::CreationContext) {
    let Ok(handle) = cc.window_handle() else { return };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    let [red, green, blue, _] = theme::BG.to_array().map(u32::from);
    let color = red | green << 8 | blue << 16;
    let dark = 1u32;
    for (attribute, value) in [
        (DWMWA_USE_IMMERSIVE_DARK_MODE, dark),
        (DWMWA_CAPTION_COLOR, color),
        (DWMWA_BORDER_COLOR, color),
    ] {
        // Without the attribute the title bar only keeps the colour of the system.
        unsafe {
            DwmSetWindowAttribute(
                handle.hwnd.get() as _,
                attribute as u32,
                (&raw const value).cast(),
                size_of::<u32>() as u32,
            )
        };
    }
}

fn talk_to_service(tx: &mpsc::Sender<Message>, requests: &mpsc::Receiver<Request>, ctx: &egui::Context) {
    let mut request = Request::Status;
    loop {
        let message = Message { result: ipc::call(&request), action: request != Request::Status };
        if tx.send(message).is_err() {
            return;
        }
        ctx.request_repaint();
        request = match requests.recv_timeout(REFRESH) {
            Ok(request) => request,
            Err(mpsc::RecvTimeoutError::Timeout) => Request::Status,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
    }
}

impl App {
    fn new(
        rx: mpsc::Receiver<Message>,
        requests: mpsc::Sender<Request>,
        reports: mpsc::Receiver<Report>,
        jobs: mpsc::Sender<Job>,
    ) -> Self {
        Self {
            rx,
            requests,
            status: None,
            problem: None,
            action_error: None,
            busy: false,
            draft: None,
            fan: Fan::Cpu,
            dragged_step: None,
            page: Page::Home,
            local: Local::default(),
            reports,
            jobs,
            selected: [true, true, false],
            confirm_clean: false,
        }
    }

    fn receive(&mut self, message: Message) {
        if message.action {
            self.busy = false;
            self.action_error = match &message.result {
                Ok(Ok(_)) => None,
                Ok(Err(error)) => Some(error.clone()),
                Err(error) => Some(error.to_string()),
            };
        }
        match message.result {
            Ok(Ok(status)) => {
                self.draft.get_or_insert_with(|| status.profile.clone().unwrap_or(Profile::STOCK));
                self.status = Some(status);
                self.problem = None;
            }
            // A refused change says nothing about the readings; the next refresh does.
            Ok(Err(_)) if message.action => {}
            // Never leave stale readings on screen after a failure.
            Ok(Err(error)) => self.fail(Problem::Other(error)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => self.fail(Problem::NoService),
            Err(error) => self.fail(Problem::Other(error.to_string())),
        }
    }

    fn fail(&mut self, problem: Problem) {
        self.status = None;
        self.problem = Some(problem);
    }

    fn send(&mut self, request: Request) {
        self.action_error = None;
        self.busy = self.requests.send(request).is_ok();
    }

    fn start(&mut self, job: Job) {
        self.confirm_clean = false;
        self.local.freeing = matches!(job, Job::FreeMemory);
        self.local.busy = self.jobs.send(job).is_ok();
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        while let Ok(message) = self.rx.try_recv() {
            self.receive(message);
        }
        while let Ok(report) = self.reports.try_recv() {
            self.local.receive(report);
        }
        ui::show(self, ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dragon_rs::sensors::Snapshot;

    pub fn app() -> (App, mpsc::Receiver<Request>) {
        let (_, rx) = mpsc::channel();
        let (requests, request_rx) = mpsc::channel();
        let (reports, jobs) = (mpsc::channel().1, mpsc::channel().0);
        (App::new(rx, requests, reports, jobs), request_rx)
    }

    pub fn status(sample: u64) -> Status {
        let snapshot = Some(Snapshot { cpu_temp: Some(60), ..Snapshot::default() });
        Status { sample, snapshot, ..Status::default() }
    }

    fn refresh(result: io::Result<Response>) -> Message {
        Message { result, action: false }
    }

    #[test]
    fn a_failure_clears_the_readings() {
        let (mut app, _requests) = app();
        app.receive(refresh(Ok(Ok(status(1)))));
        app.receive(refresh(Err(io::ErrorKind::NotFound.into())));
        assert!(app.status.is_none());
        assert!(matches!(app.problem, Some(Problem::NoService)));
    }

    #[test]
    fn a_refused_change_keeps_the_readings_and_shows_the_reason() {
        let (mut app, _requests) = app();
        app.receive(refresh(Ok(Ok(status(1)))));
        app.send(Request::Automatic);
        assert!(app.busy);
        app.receive(refresh(Ok(Ok(status(1)))));
        assert!(app.busy, "a refresh does not finish the change");
        app.receive(Message { result: Ok(Err("ditolak".into())), action: true });
        assert!(!app.busy && app.status.is_some());
        assert_eq!(app.action_error.as_deref(), Some("ditolak"));
    }

    #[test]
    fn the_draft_survives_later_updates() {
        let (mut app, _requests) = app();
        app.receive(refresh(Ok(Ok(status(1)))));
        app.draft = Some(Profile::boosted(15));
        app.receive(refresh(Ok(Ok(status(2)))));
        assert_eq!(app.draft, Some(Profile::boosted(15)));
    }
}
