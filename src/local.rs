//! Background threads for what the UI does itself, without the service.

use std::{sync::mpsc, thread, time::Duration};

use dragon_rs::{
    battery::{self, Battery},
    system::{self, Usage},
    tools::{self, Junk},
};
use eframe::egui;

const REFRESH: Duration = Duration::from_secs(2);

pub enum Job {
    FreeMemory,
    Scan,
    Clean(Vec<Junk>),
}

pub enum Report {
    Sample { memory: Option<Usage>, volumes: Vec<(char, Usage)> },
    Info { info: Vec<(&'static str, String)>, drives: Vec<String>, battery: Option<Battery> },
    Freed(Result<u64, String>),
    Sizes(Vec<(Junk, u64)>),
    Cleaned(u64),
}

/// What the pages show; filled from the reports.
#[derive(Default)]
pub struct Local {
    pub memory: Option<Usage>,
    pub volumes: Vec<(char, Usage)>,
    pub drives: Vec<String>,
    pub info: Vec<(&'static str, String)>,
    pub battery: Option<Battery>,
    pub freed: Option<Result<u64, String>>,
    pub sizes: Option<Vec<(Junk, u64)>>,
    pub cleaned: Option<u64>,
    pub busy: bool,
    /// The job in progress is the memory release.
    pub freeing: bool,
}

impl Local {
    pub fn receive(&mut self, report: Report) {
        match report {
            Report::Sample { memory, volumes } => {
                (self.memory, self.volumes) = (memory, volumes);
            }
            Report::Info { info, drives, battery } => {
                (self.info, self.drives, self.battery) = (info, drives, battery);
            }
            Report::Freed(result) => {
                self.freed = Some(result);
                self.busy = false;
            }
            Report::Sizes(sizes) => {
                self.sizes = Some(sizes);
                self.busy = false;
            }
            // The sizes that follow end the job.
            Report::Cleaned(bytes) => self.cleaned = Some(bytes),
        }
    }
}

pub fn start(ctx: &egui::Context) -> (mpsc::Receiver<Report>, mpsc::Sender<Job>) {
    let (tx, rx) = mpsc::channel();
    let (jobs, job_rx) = mpsc::channel();
    let (sample_tx, sample_ctx) = (tx.clone(), ctx.clone());
    thread::spawn(move || {
        while sample_tx.send(sample()).is_ok() {
            sample_ctx.request_repaint();
            thread::sleep(REFRESH);
        }
    });
    let ctx = ctx.clone();
    thread::spawn(move || {
        let _ = tx.send(Report::Info {
            info: system::hardware_info(),
            drives: system::drives(),
            battery: battery::battery(),
        });
        ctx.request_repaint();
        for job in job_rx {
            for report in run(job) {
                let _ = tx.send(report);
            }
            ctx.request_repaint();
        }
    });
    (rx, jobs)
}

fn sample() -> Report {
    Report::Sample { memory: system::memory(), volumes: system::volumes() }
}

fn run(job: Job) -> Vec<Report> {
    let sizes = || Report::Sizes(Junk::ALL.map(|junk| (junk, junk.size())).to_vec());
    match job {
        // The new usage comes along, so that the meter does not lag behind.
        Job::FreeMemory => vec![Report::Freed(tools::free_memory().map_err(|e| e.to_string())), sample()],
        Job::Scan => vec![sizes()],
        Job::Clean(selected) => {
            let removed = selected.into_iter().map(Junk::clean).sum();
            vec![Report::Cleaned(removed), sizes()]
        }
    }
}
