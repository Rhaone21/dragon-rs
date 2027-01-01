//! Background service that owns all hardware access, so fan control goes on while the UI is closed.
//!
//! `install` copies the programs to Program Files, because a service that runs as SYSTEM must
//! not start from a folder that a normal user can change.

use std::{
    error::Error,
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use dragon_rs::{
    control::{Controller, Request, Response, Saved},
    history::{self, Recorder},
    ipc::Server,
    sensors::Laptop,
};
use windows::{
    core::{Interface, HSTRING},
    Win32::{
        System::Com::{
            CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        },
        UI::Shell::{IShellLinkW, ShellLink},
    },
};
use windows_service::{
    define_windows_service,
    service::{
        PowerEventParam,
        ServiceAccess, ServiceAction, ServiceActionType, ServiceControl, ServiceControlAccept,
        ServiceErrorControl, ServiceExitCode, ServiceFailureActions, ServiceFailureResetPeriod,
        ServiceInfo, ServiceStartType, ServiceState, ServiceStatus, ServiceType,
    },
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
    service_manager::{ServiceManager, ServiceManagerAccess},
};

const NAME: &str = "dragon-rs";
const INTERVAL: Duration = Duration::from_secs(2);
/// How long a client request may wait for the hardware thread.
const HARDWARE_TIMEOUT: Duration = Duration::from_secs(10);
const PROGRAMS: [&str; 2] = ["dragon-service.exe", "dragon-rs.exe"];

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

enum Event {
    Request(Request, mpsc::Sender<Response>),
    /// The laptop woke up.
    Resumed,
    Stop,
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["install"] => install(),
        ["uninstall"] => uninstall(),
        // Runs in the console for a limited time; used for testing without installing.
        ["run", seconds] => {
            let duration = Duration::from_secs(seconds.parse()?);
            let (tx, rx) = mpsc::channel();
            let stop = tx.clone();
            thread::spawn(move || {
                thread::sleep(duration);
                let _ = stop.send(Event::Stop);
            });
            run(tx, rx)
        }
        [] => {
            service_dispatcher::start(NAME, ffi_service_main)
                .map_err(|e| format!("use install, uninstall or run <seconds> ({e})"))?;
            Ok(())
        }
        _ => Err("use install, uninstall or run <seconds>".into()),
    }
}

/// Serves clients and drives the hardware until a stop event arrives.
fn run(tx: mpsc::Sender<Event>, rx: mpsc::Receiver<Event>) -> Result<()> {
    let server = Server::create()?;
    thread::spawn(move || loop {
        let result = server.serve_one(|request| {
            let (reply_tx, reply_rx) = mpsc::channel();
            tx.send(Event::Request(request, reply_tx)).map_err(|e| e.to_string())?;
            reply_rx.recv_timeout(HARDWARE_TIMEOUT).map_err(|_| "hardware did not answer")?
        });
        if result.is_err() {
            thread::sleep(Duration::from_secs(1));
        }
    });
    drive_hardware(&rx)
}

fn drive_hardware(rx: &mpsc::Receiver<Event>) -> Result<()> {
    let store = std::env::current_exe()?.with_file_name("settings.json");
    let mut saved = load(&store);
    let records = store.with_file_name("history.csv");
    // Not fatal, like every other problem with the records: cooling matters more.
    let _ = history::trim(&records, history::now());
    let mut recorder = Recorder::default();
    let mut controller: std::result::Result<Controller<Laptop>, String> = Err("starting".into());
    let mut next_tick = Instant::now();
    loop {
        match rx.recv_timeout(next_tick.saturating_duration_since(Instant::now())) {
            Ok(Event::Request(request, reply)) => {
                let response = match &mut controller {
                    Ok(controller) => controller.handle(request),
                    Err(error) => Err(error.clone()),
                };
                let _ = reply.send(response);
            }
            Ok(Event::Resumed) => {
                if let Ok(controller) = &mut controller {
                    controller.resumed();
                }
            }
            Ok(Event::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                if let Some(record) = recorder.finish() {
                    let _ = history::append(&records, &record);
                }
                return controller.map_or(Ok(()), |mut c| c.stop());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                next_tick = Instant::now() + INTERVAL;
                match &mut controller {
                    Ok(controller) => {
                        controller.tick();
                        let snapshot = controller.status().snapshot.as_ref();
                        let record = snapshot.and_then(|s| recorder.add(history::now(), s));
                        if let Some(record) = record {
                            let _ = history::append(&records, &record);
                        }
                    }
                    // WMI may not be ready at boot, so keep trying.
                    Err(_) => {
                        controller = Laptop::open().map_err(|e| e.to_string()).map(|laptop| {
                            let firmware = laptop.firmware().to_string();
                            Controller::new(laptop, firmware, saved.clone())
                        });
                    }
                }
            }
        }
        if let Ok(controller) = &controller {
            if controller.saved() != saved {
                saved = controller.saved();
                // Not fatal: the settings are active and only will not survive a restart.
                let _ = serde_json::to_vec(&saved).map(|json| fs::write(&store, json));
            }
        }
    }
}

fn load(path: &Path) -> Saved {
    let read = |path: &Path| fs::read(path).ok();
    if let Some(json) = read(path) {
        return serde_json::from_slice(&json).unwrap_or_default();
    }
    // Version 0.2 stored only the fan profile, in its own file.
    let profile = read(&path.with_file_name("profile.json"))
        .and_then(|json| serde_json::from_slice(&json).ok());
    Saved { profile, ..Saved::default() }
}

define_windows_service!(ffi_service_main, service_main);

fn service_main(_: Vec<OsString>) {
    let (tx, rx) = mpsc::channel();
    let stop = tx.clone();
    let Ok(handle) = service_control_handler::register(NAME, move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            let _ = stop.send(Event::Stop);
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::PowerEvent(PowerEventParam::ResumeAutomatic) => {
            let _ = stop.send(Event::Resumed);
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::PowerEvent(_) | ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    }) else {
        return;
    };
    let report = |state, accepted, exit| {
        let _ = handle.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: accepted,
            exit_code: ServiceExitCode::ServiceSpecific(exit),
            checkpoint: 0,
            wait_hint: Duration::default(),
            process_id: None,
        });
    };
    let accepted = ServiceControlAccept::STOP
        | ServiceControlAccept::SHUTDOWN
        | ServiceControlAccept::POWER_EVENT;
    report(ServiceState::Running, accepted, 0);
    let failed = run(tx, rx).is_err();
    report(ServiceState::Stopped, ServiceControlAccept::empty(), failed.into());
}

fn install_dir() -> Result<PathBuf> {
    Ok(PathBuf::from(std::env::var_os("ProgramFiles").ok_or("ProgramFiles is not set")?).join(NAME))
}

/// In the Start menu of all users; Windows can only pin a program that the user finds there.
fn shortcut_path() -> Result<PathBuf> {
    let data = std::env::var_os("ProgramData").ok_or("ProgramData is not set")?;
    Ok(PathBuf::from(data).join(r"Microsoft\Windows\Start Menu\Programs\Dragon RS.lnk"))
}

fn create_shortcut(program: &Path) -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(program))?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(shortcut_path()?.as_path()), true)?;
    }
    Ok(())
}

fn install() -> Result<()> {
    let source = std::env::current_exe()?;
    let source = source.parent().ok_or("no program folder")?;
    let target = install_dir()?;
    if source == target {
        return Err("run install from the build folder".into());
    }
    let manager = ServiceManager::local_computer(
        None::<&OsStr>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )?;
    let access = ServiceAccess::QUERY_STATUS
        | ServiceAccess::START
        | ServiceAccess::STOP
        | ServiceAccess::CHANGE_CONFIG;
    let existing = manager.open_service(NAME, access).ok();
    if let Some(service) = &existing {
        stop_and_wait(service)?;
    }
    fs::create_dir_all(&target)?;
    for program in PROGRAMS {
        fs::copy(source.join(program), target.join(program))
            .map_err(|e| format!("could not copy {program}: {e}"))?;
    }
    let info = ServiceInfo {
        name: NAME.into(),
        display_name: "Dragon RS".into(),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: target.join(PROGRAMS[0]),
        launch_arguments: vec![],
        dependencies: vec![],
        account_name: None,
        account_password: None,
    };
    let service = match existing {
        Some(service) => {
            service.change_config(&info)?;
            service
        }
        None => manager.create_service(&info, access)?,
    };
    service.set_description("Reads the MSI sensors and controls the fans for Dragon RS.")?;
    service.update_failure_actions(ServiceFailureActions {
        reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(24 * 60 * 60)),
        reboot_msg: None,
        command: None,
        actions: Some(vec![
            ServiceAction {
                action_type: ServiceActionType::Restart,
                delay: Duration::from_secs(5),
            };
            3
        ]),
    })?;
    // Also restart when the service reports an error instead of crashing.
    service.set_failure_actions_on_non_crash_failures(true)?;
    service.start::<&OsStr>(&[])?;
    create_shortcut(&target.join(PROGRAMS[1]))?;
    println!("installed and started from {}", target.display());
    Ok(())
}

fn uninstall() -> Result<()> {
    let manager = ServiceManager::local_computer(None::<&OsStr>, ServiceManagerAccess::CONNECT)?;
    let access = ServiceAccess::QUERY_STATUS | ServiceAccess::STOP | ServiceAccess::DELETE;
    let service = manager.open_service(NAME, access)?;
    stop_and_wait(&service)?;
    service.delete()?;
    // It may already be gone.
    let _ = fs::remove_file(shortcut_path()?);
    println!("service removed; delete {} to finish", install_dir()?.display());
    Ok(())
}

/// Stopping puts the stock fan settings back, so wait until that is finished.
fn stop_and_wait(service: &windows_service::service::Service) -> Result<()> {
    if service.query_status()?.current_state == ServiceState::Stopped {
        return Ok(());
    }
    service.stop()?;
    for _ in 0..100 {
        if service.query_status()?.current_state == ServiceState::Stopped {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(200));
    }
    Err("the service did not stop".into())
}
