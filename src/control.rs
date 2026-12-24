//! Control state machine. It owns the hardware and is the only code that changes it.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::{
    device::{webcam_on, with_webcam, PowerMode},
    fan::{mode_with_custom, Fan, Profile, Register},
    keyboard::Light,
    sensors::{Error, Snapshot},
};

/// Consecutive bad samples before the fans go back to automatic mode.
const PATIENCE: u32 = 3;
const MAX_TEMP: u8 = 97;
/// A stopped CPU fan above this temperature counts as a failure.
const FAN_REQUIRED_TEMP: u8 = 70;
/// How often a changed curve is written again before giving up.
const MAX_REAPPLY: u32 = 3;
/// Good samples after which earlier changes are forgotten.
const STEADY: u32 = 30;
/// Samples in the temperature history: five minutes at one sample every two seconds.
pub const HISTORY: usize = 150;

pub trait Hardware {
    fn read(&mut self) -> Result<Snapshot, Error>;
    fn write(&mut self, register: Register, value: u8) -> Result<(), Error>;
    /// Sets the keyboard light. It cannot be read back.
    fn light(&mut self, light: Light) -> Result<(), Error>;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Request {
    Status,
    SetProfile(Profile),
    Automatic,
    Power(PowerMode),
    Webcam(bool),
    Light(Light),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Status {
    pub firmware: String,
    /// Increases with every sample, so a client can tell new samples from repeats.
    pub sample: u64,
    /// `None` after a failed reading; never a stale value.
    pub snapshot: Option<Snapshot>,
    pub error: Option<String>,
    /// The keyboard light set last by this service; `None` until the user sets one.
    pub light: Option<Light>,
    /// CPU and GPU temperature, oldest first; `None` marks a failed reading or a sleeping GPU.
    pub history: VecDeque<[Option<u8>; 2]>,
    /// The custom profile in use; `None` means automatic mode.
    pub profile: Option<Profile>,
    /// Why the service last left the custom profile by itself.
    pub notice: Option<String>,
}

/// What survives a restart of the service.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub profile: Option<Profile>,
    pub power_mode: Option<PowerMode>,
    pub light: Option<Light>,
}

pub type Response = Result<Status, String>;

pub struct Controller<H> {
    hardware: H,
    status: Status,
    failures: u32,
    danger: u32,
    reapplied: u32,
    steady: u32,
    restore_pending: bool,
    /// The power mode the user chose; written once after a start.
    power_mode: Option<PowerMode>,
    power_pending: bool,
    light_pending: bool,
}

impl<H: Hardware> Controller<H> {
    /// A saved profile is written by the first `tick`, which sees that it is not active yet.
    pub fn new(hardware: H, firmware: String, saved: Saved) -> Self {
        let profile = saved.profile.filter(|profile| profile.validate().is_ok());
        Self {
            hardware,
            status: Status { firmware, profile, light: saved.light, ..Status::default() },
            failures: 0,
            danger: 0,
            reapplied: 0,
            steady: 0,
            restore_pending: false,
            power_mode: saved.power_mode,
            power_pending: saved.power_mode.is_some(),
            light_pending: saved.light.is_some(),
        }
    }

    /// The settings to use again after a restart.
    pub fn saved(&self) -> Saved {
        Saved {
            profile: self.status.profile.clone(),
            power_mode: self.power_mode,
            light: self.status.light,
        }
    }

    pub fn handle(&mut self, request: Request) -> Response {
        match request {
            Request::Status => {}
            Request::Power(mode) => {
                self.set_power(mode).map_err(|e| e.to_string())?;
                self.power_mode = Some(mode);
                self.power_pending = false;
                // The firmware now loads another curve; that is not another program.
                self.reapplied = 0;
            }
            Request::Webcam(on) => self.set_webcam(on).map_err(|e| e.to_string())?,
            Request::Light(light) => {
                if light.level > Light::MAX_LEVEL {
                    return Err("no such keyboard light level".into());
                }
                self.hardware.light(light).map_err(|e| e.to_string())?;
                self.status.light = Some(light);
                self.light_pending = false;
            }
            Request::SetProfile(profile) => {
                profile.validate()?;
                self.status.notice = None;
                match self.apply(&profile) {
                    Ok(()) => self.status.profile = Some(profile),
                    Err(error) => {
                        self.release(None);
                        return Err(error.to_string());
                    }
                }
                self.reset_counters();
            }
            Request::Automatic => {
                self.release(None);
                if self.restore_pending {
                    return Err("could not restore automatic mode yet; retrying".into());
                }
            }
        }
        Ok(self.status.clone())
    }

    /// Takes one sample and checks that the fans still behave.
    pub fn tick(&mut self) {
        if self.power_pending {
            let mode = self.power_mode.expect("pending implies a mode");
            self.power_pending = self.set_power(mode).is_err();
        }
        if self.light_pending {
            let light = self.status.light.expect("pending implies a light");
            self.light_pending = self.hardware.light(light).is_err();
        }
        self.status.sample += 1;
        if self.restore_pending {
            self.restore_pending = self.restore().is_err();
        }
        match self.hardware.read() {
            Ok(snapshot) => {
                self.failures = 0;
                self.check(&snapshot);
                self.status.snapshot = Some(snapshot);
                self.status.error = None;
            }
            Err(error) => {
                self.status.snapshot = None;
                self.status.error = Some(error.to_string());
                self.failures += 1;
                if self.failures >= PATIENCE && self.status.profile.is_some() {
                    self.release(Some("sensor gagal dibaca"));
                }
            }
        }
        let temps = self.status.snapshot.as_ref().map(|s| [s.cpu_temp, s.gpu_temp]);
        if self.status.history.len() == HISTORY {
            self.status.history.pop_front();
        }
        self.status.history.push_back(temps.unwrap_or_default());
    }

    /// Puts the stock settings back before the service exits. The saved profile is kept.
    pub fn stop(&mut self) -> Result<(), Error> {
        if self.status.profile.is_some() || self.restore_pending {
            self.restore()?;
        }
        Ok(())
    }

    fn check(&mut self, snapshot: &Snapshot) {
        let Some(profile) = self.status.profile.clone() else { return };
        // An unknown temperature is as bad as a high one: the watchdog would be blind.
        let hot = snapshot.cpu_temp.is_none_or(|t| t >= MAX_TEMP)
            || snapshot.gpu_temp.is_some_and(|t| t >= MAX_TEMP);
        let stalled = snapshot.cpu_temp.is_some_and(|t| t >= FAN_REQUIRED_TEMP)
            && snapshot.cpu_rpm.is_none_or(|rpm| rpm == 0);
        self.danger = if hot || stalled { self.danger + 1 } else { 0 };
        if self.danger >= PATIENCE {
            let reason = if hot { "suhu terlalu tinggi" } else { "kipas CPU tidak berputar" };
            self.release(Some(reason));
        } else if is_active(&profile, snapshot) {
            self.steady += 1;
            if self.steady >= STEADY {
                self.reapplied = 0;
            }
        } else if self.reapplied >= MAX_REAPPLY {
            self.release(Some("kurva terus diubah program lain"));
        } else {
            // Expected after a start or after sleep, when the firmware resets itself.
            self.steady = 0;
            self.reapplied += 1;
            if let Err(error) = self.apply(&profile) {
                self.status.notice = Some(format!("Kurva belum terpasang: {error}"));
            } else {
                self.status.notice = None;
            }
        }
    }

    /// Leaves the custom profile. A failed restore is retried on every tick.
    fn release(&mut self, reason: Option<&str>) {
        self.status.profile = None;
        self.status.notice = reason.map(|r| format!("Kembali ke mode otomatis: {r}"));
        self.reset_counters();
        self.restore_pending = self.restore().is_err();
    }

    fn reset_counters(&mut self) {
        self.danger = 0;
        self.reapplied = 0;
        self.steady = 0;
    }

    /// The keyboard controller may have lost its colours while the laptop slept.
    pub fn resumed(&mut self) {
        self.light_pending = self.status.light.is_some();
    }

    fn set_webcam(&mut self, on: bool) -> Result<(), Error> {
        let devices = self.hardware.read()?.devices.ok_or("the webcam state is unknown")?;
        self.write_checked(Register::Devices, with_webcam(devices, on), |s| {
            s.devices.is_some_and(|devices| webcam_on(devices) == on)
        })
    }

    fn set_power(&mut self, mode: PowerMode) -> Result<(), Error> {
        self.write_checked(Register::Power, mode.raw(), |s| s.power_mode == Some(mode))
    }

    /// Writes one value unless it is already set, reads it back and publishes the new sample.
    fn write_checked(
        &mut self,
        register: Register,
        value: u8,
        is_set: impl Fn(&Snapshot) -> bool,
    ) -> Result<(), Error> {
        if is_set(&self.hardware.read()?) {
            return Ok(());
        }
        self.hardware.write(register, value)?;
        let after = self.hardware.read()?;
        if !is_set(&after) {
            return Err("the firmware did not keep the setting".into());
        }
        self.status.snapshot = Some(after);
        Ok(())
    }

    fn apply(&mut self, profile: &Profile) -> Result<(), Error> {
        self.write_settings(profile, true)
    }

    fn restore(&mut self) -> Result<(), Error> {
        self.write_settings(&Profile::STOCK, false)
    }

    /// Writes the values that differ, then reads everything back. An unknown factory curve
    /// takes no custom profile, and a restore leaves its duties alone.
    fn write_settings(&mut self, profile: &Profile, custom: bool) -> Result<(), Error> {
        let before = self.hardware.read()?;
        let mode = before.fan_mode.ok_or("fan mode is unreadable")?;
        for fan in Fan::ALL {
            let curve = before.curve(fan).ok_or("fan curve is unreadable")?;
            let Some(factory) = fan.factory(&curve.temps) else {
                if custom {
                    return Err(format!("unknown {fan:?} fan thresholds: {:?}", curve.temps).into());
                }
                continue;
            };
            for (step, duty) in profile.duties_on(fan, factory).iter().enumerate() {
                if curve.duties[step] != *duty {
                    self.hardware.write(Register::Duty(fan, step), *duty)?;
                }
            }
        }
        let target = mode_with_custom(mode, custom);
        if mode != target {
            self.hardware.write(Register::Mode, target)?;
        }
        let after = self.hardware.read()?;
        if !has_duties(profile, &after, custom) || after.fan_mode != Some(target) {
            return Err("the firmware did not keep the fan settings".into());
        }
        Ok(())
    }
}

fn is_active(profile: &Profile, snapshot: &Snapshot) -> bool {
    snapshot.fan_mode.is_some_and(|mode| mode & 0xC0 == 0x80)
        && has_duties(profile, snapshot, true)
}

fn has_duties(profile: &Profile, snapshot: &Snapshot, custom: bool) -> bool {
    Fan::ALL.into_iter().all(|fan| {
        snapshot.curve(fan).is_some_and(|curve| match fan.factory(&curve.temps) {
            Some(factory) => curve.duties == profile.duties_on(fan, factory),
            None => !custom,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        decode::FanCurve,
        fan::{SPORT_CPU, STOCK_CPU, STOCK_GPU},
    };

    struct Fake {
        state: Snapshot,
        broken_reads: u32,
        /// Number of writes that succeed before writing starts to fail.
        writes_left: u32,
        ignore_writes: bool,
        writes: Vec<(Register, u8)>,
        lights: Vec<Light>,
        keyboard_missing: bool,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                state: Snapshot {
                    cpu_temp: Some(60),
                    cpu_rpm: Some(3000),
                    cpu_curve: Some(STOCK_CPU),
                    gpu_curve: Some(STOCK_GPU),
                    fan_mode: Some(13),
                    power_mode: Some(PowerMode::Balanced),
                    devices: Some(0x0B),
                    ..Snapshot::default()
                },
                broken_reads: 0,
                writes_left: u32::MAX,
                ignore_writes: false,
                writes: Vec::new(),
                lights: Vec::new(),
                keyboard_missing: false,
            }
        }

        fn is_stock(&self) -> bool {
            self.state.cpu_curve == Some(STOCK_CPU)
                && self.state.gpu_curve == Some(STOCK_GPU)
                && self.state.fan_mode == Some(13)
        }
    }

    impl Hardware for Fake {
        fn read(&mut self) -> Result<Snapshot, Error> {
            if self.broken_reads > 0 {
                self.broken_reads -= 1;
                return Err("read failed".into());
            }
            Ok(self.state.clone())
        }

        fn write(&mut self, register: Register, value: u8) -> Result<(), Error> {
            assert!(register.allows(value), "{register:?} = {value}");
            if self.writes_left == 0 {
                return Err("write failed".into());
            }
            self.writes_left -= 1;
            self.writes.push((register, value));
            if self.ignore_writes {
                return Ok(());
            }
            match register {
                Register::Duty(Fan::Cpu, i) => self.state.cpu_curve.as_mut().unwrap().duties[i] = value,
                Register::Duty(Fan::Gpu, i) => self.state.gpu_curve.as_mut().unwrap().duties[i] = value,
                Register::Mode => self.state.fan_mode = Some(value),
                Register::Power => {
                    self.state.power_mode = PowerMode::from_raw(value);
                    // The firmware loads its CPU curve for the new mode.
                    let sport = matches!(
                        self.state.power_mode,
                        Some(PowerMode::Sport | PowerMode::Extreme)
                    );
                    self.state.cpu_curve = Some(if sport { SPORT_CPU } else { STOCK_CPU });
                }
                Register::Devices => self.state.devices = Some(value | 0x40),
            }
            Ok(())
        }

        fn light(&mut self, light: Light) -> Result<(), Error> {
            if self.keyboard_missing {
                return Err("no keyboard".into());
            }
            self.lights.push(light);
            Ok(())
        }
    }

    fn idle() -> Controller<Fake> {
        Controller::new(Fake::new(), "test".into(), Saved::default())
    }

    fn saved(profile: Profile) -> Saved {
        Saved { profile: Some(profile), ..Saved::default() }
    }

    fn cool() -> Profile {
        Profile::boosted(15)
    }

    fn active() -> Controller<Fake> {
        let mut c = idle();
        c.handle(Request::SetProfile(cool())).unwrap();
        assert!(is_active(&cool(), &c.hardware.state));
        c
    }

    fn ticks(c: &mut Controller<Fake>, count: u32) {
        for _ in 0..count {
            c.tick();
        }
    }

    #[test]
    fn a_profile_works_in_every_power_mode() {
        for mode in PowerMode::ALL {
            let mut c = idle();
            c.handle(Request::Power(mode)).unwrap();
            let factory = c.hardware.state.cpu_curve.clone();
            c.handle(Request::SetProfile(cool())).unwrap();
            assert!(is_active(&cool(), &c.hardware.state), "{mode:?}");
            c.handle(Request::Automatic).unwrap();
            assert_eq!(c.hardware.state.cpu_curve, factory, "{mode:?}");
            assert_eq!(c.hardware.state.fan_mode, Some(13));
        }
    }

    #[test]
    fn a_profile_never_cools_less_than_the_sport_curve() {
        let mut c = idle();
        c.handle(Request::Power(PowerMode::Sport)).unwrap();
        let mut weak = Profile::STOCK;
        weak.set(Fan::Cpu, 6, 90);
        c.handle(Request::SetProfile(weak)).unwrap();
        assert_eq!(c.hardware.state.cpu_curve, Some(SPORT_CPU));
    }

    #[test]
    fn a_profile_survives_many_power_mode_changes() {
        let mut c = active();
        for _ in 0..5 {
            for mode in [PowerMode::Sport, PowerMode::Balanced] {
                c.handle(Request::Power(mode)).unwrap();
                c.tick();
                assert!(is_active(&cool(), &c.hardware.state), "{mode:?}");
            }
        }
        assert_eq!(c.status.profile, Some(cool()));
    }

    #[test]
    fn an_unknown_factory_curve_is_left_alone() {
        let mut c = idle();
        let unknown = FanCurve { temps: [40, 50, 60, 70, 80, 90], duties: [0, 90, 91, 92, 93, 94, 95] };
        c.hardware.state.cpu_curve = Some(unknown.clone());
        assert!(c.handle(Request::SetProfile(cool())).is_err());
        assert_eq!(c.hardware.state.cpu_curve, Some(unknown));
        assert!(!c.restore_pending);
    }

    #[test]
    fn monitoring_never_writes() {
        let mut c = idle();
        c.hardware.state.cpu_temp = Some(99);
        ticks(&mut c, 50);
        c.stop().unwrap();
        assert!(c.hardware.writes.is_empty());
    }

    #[test]
    fn applies_duties_before_the_mode_and_restores_on_request() {
        let mut c = active();
        assert_eq!(c.hardware.writes.last(), Some(&(Register::Mode, 141)));
        c.handle(Request::Automatic).unwrap();
        assert!(c.hardware.is_stock());
        assert_eq!(c.saved().profile, None);
    }

    #[test]
    fn refuses_an_invalid_profile_without_writing() {
        let mut c = idle();
        let mut weak = Profile::STOCK;
        weak.gpu[6] = 50;
        assert!(c.handle(Request::SetProfile(weak)).is_err());
        assert!(c.hardware.writes.is_empty());
    }

    #[test]
    fn refuses_unknown_thresholds() {
        let mut c = idle();
        c.hardware.state.cpu_curve.as_mut().unwrap().temps[0] = 45;
        assert!(c.handle(Request::SetProfile(cool())).is_err());
        assert_eq!(c.hardware.state.fan_mode, Some(13));
    }

    #[test]
    fn a_failed_write_is_rolled_back_once_writing_works_again() {
        let mut c = idle();
        c.hardware.writes_left = 4;
        assert!(c.handle(Request::SetProfile(cool())).is_err());
        assert!(!c.hardware.is_stock());
        c.hardware.writes_left = u32::MAX;
        c.tick();
        assert!(c.hardware.is_stock());
    }

    #[test]
    fn ignored_writes_are_reported() {
        let mut c = idle();
        c.hardware.ignore_writes = true;
        assert!(c.handle(Request::SetProfile(cool())).is_err());
        assert_eq!(c.saved().profile, None);
    }

    #[test]
    fn short_heat_spikes_are_tolerated_but_lasting_heat_is_not() {
        let mut c = active();
        c.hardware.state.cpu_temp = Some(97);
        ticks(&mut c, 2);
        c.hardware.state.cpu_temp = Some(80);
        c.tick();
        c.hardware.state.cpu_temp = Some(97);
        ticks(&mut c, 2);
        assert!(c.saved().profile.is_some());
        c.tick();
        assert!(c.hardware.is_stock());
        assert!(c.status.notice.as_ref().unwrap().contains("suhu"));
    }

    #[test]
    fn a_stopped_fan_or_blind_sensor_restores_stock() {
        let mut c = active();
        c.hardware.state.cpu_temp = Some(75);
        c.hardware.state.cpu_rpm = Some(0);
        ticks(&mut c, 3);
        assert!(c.hardware.is_stock());

        let mut c = active();
        c.hardware.state.cpu_temp = None;
        ticks(&mut c, 3);
        assert!(c.hardware.is_stock());
    }

    #[test]
    fn failed_readings_restore_stock_and_clear_the_snapshot() {
        let mut c = active();
        c.hardware.broken_reads = 4;
        c.tick();
        assert!(c.status.snapshot.is_none() && c.status.error.is_some());
        ticks(&mut c, 2);
        assert!(!c.hardware.is_stock(), "the restore needs a reading and must be pending");
        c.tick();
        assert!(c.hardware.is_stock());
        assert_eq!(c.saved().profile, None);
    }

    #[test]
    fn a_reset_is_repaired_but_a_fight_is_given_up() {
        let mut c = active();
        c.hardware.state.fan_mode = Some(13);
        c.tick();
        assert!(is_active(&cool(), &c.hardware.state));
        for _ in 0..3 {
            c.hardware.state.fan_mode = Some(13);
            c.tick();
        }
        assert!(c.hardware.is_stock());
        assert!(c.status.notice.as_ref().unwrap().contains("program lain"));
    }

    #[test]
    fn a_saved_profile_is_applied_at_start_and_kept_across_a_stop() {
        let mut c = Controller::new(Fake::new(), "test".into(), saved(cool()));
        c.tick();
        assert!(is_active(&cool(), &c.hardware.state));
        c.stop().unwrap();
        assert!(c.hardware.is_stock());
        assert_eq!(c.saved().profile, Some(cool()));
    }

    #[test]
    fn an_invalid_saved_profile_is_ignored() {
        let bad = Profile { cpu: [0; 7], gpu: [0; 7] };
        assert_eq!(Controller::new(Fake::new(), "test".into(), saved(bad)).saved().profile, None);
    }

    #[test]
    fn history_keeps_the_newest_samples_and_marks_failures() {
        let mut c = idle();
        ticks(&mut c, HISTORY as u32);
        c.hardware.broken_reads = 1;
        c.tick();
        assert_eq!(c.status.history.len(), HISTORY);
        assert_eq!(c.status.history.back(), Some(&[None, None]));
        assert!(c.status.history[0][0].is_some());
    }

    #[test]
    fn power_mode_and_webcam_are_written_once_and_verified() {
        let mut c = idle();
        for _ in 0..2 {
            let status = c.handle(Request::Power(PowerMode::Eco)).unwrap();
            assert_eq!(status.snapshot.unwrap().power_mode, Some(PowerMode::Eco));
        }
        assert_eq!(c.saved().power_mode, Some(PowerMode::Eco));
        for on in [false, false, true] {
            c.handle(Request::Webcam(on)).unwrap();
        }
        let expected =
            [(Register::Power, 0xC2), (Register::Devices, 0x09), (Register::Devices, 0x0B)];
        assert_eq!(c.hardware.writes, expected);
        c.hardware.ignore_writes = true;
        assert!(c.handle(Request::Power(PowerMode::Sport)).is_err());
        assert_eq!(c.saved().power_mode, Some(PowerMode::Eco));
    }

    #[test]
    fn a_saved_power_mode_is_applied_once_after_a_start() {
        let saved = Saved { power_mode: Some(PowerMode::Extreme), ..Saved::default() };
        let mut c = Controller::new(Fake::new(), "test".into(), saved);
        c.tick();
        assert_eq!(c.hardware.state.power_mode, Some(PowerMode::Extreme));
        c.hardware.state.power_mode = Some(PowerMode::Balanced);
        ticks(&mut c, 5);
        assert_eq!(c.hardware.state.power_mode, Some(PowerMode::Balanced));
    }

    #[test]
    fn the_light_is_kept_and_sent_again_after_a_start_and_after_sleep() {
        let light = Light { level: 2, color: [255, 0, 0] };
        let mut c = idle();
        assert!(c.handle(Request::Light(Light { level: 4, ..light })).is_err());
        assert_eq!(c.handle(Request::Light(light)).unwrap().light, Some(light));
        c.tick();
        c.resumed();
        ticks(&mut c, 3);
        assert_eq!(c.hardware.lights, [light, light]);

        let mut c = Controller::new(Fake::new(), "test".into(), c.saved());
        c.hardware.keyboard_missing = true;
        c.tick();
        assert_eq!(c.saved().light, Some(light));
        c.hardware.keyboard_missing = false;
        ticks(&mut c, 3);
        assert_eq!(c.hardware.lights, [light]);
    }

    #[test]
    fn a_failed_light_change_is_reported_and_not_kept() {
        let mut c = idle();
        c.hardware.keyboard_missing = true;
        let light = Light { level: 3, color: [255; 3] };
        assert!(c.handle(Request::Light(light)).is_err());
        assert_eq!(c.saved().light, None);
    }

    /// Changes the power mode and the fan curve of this laptop, then puts both back.
    #[test]
    #[ignore = "writes to the real hardware"]
    fn live_profile_follows_the_power_mode() {
        use std::{thread::sleep, time::Duration};
        let laptop = crate::sensors::Laptop::open().unwrap();
        let mut c = Controller::new(laptop, "live".into(), Saved::default());
        let start = c.hardware.read().unwrap();
        assert_eq!(start.fan_mode.map(|mode| mode & 0xC0), Some(0), "a custom curve is active");
        let original = start.power_mode.expect("known power mode");
        let watch = |c: &mut Controller<_>, label: &str, seconds| {
            for _ in 0..seconds / 2 {
                sleep(Duration::from_secs(2));
                c.tick();
                let s = c.status.snapshot.as_ref().unwrap();
                println!("{label}: {:?} fan={:?} {:?} rpm={:?} notice={:?}",
                    s.power_mode, s.fan_mode, s.cpu_curve, s.cpu_rpm, c.status.notice);
            }
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            c.handle(Request::Power(PowerMode::Sport)).unwrap();
            watch(&mut c, "sport", 4);
            c.handle(Request::SetProfile(cool())).unwrap();
            watch(&mut c, "sport+profile", 6);
            assert!(is_active(&cool(), c.status.snapshot.as_ref().unwrap()));
            c.handle(Request::Power(PowerMode::Balanced)).unwrap();
            watch(&mut c, "balanced+profile", 12);
            assert!(is_active(&cool(), &c.hardware.read().unwrap()));
        }));
        let power = c.handle(Request::Power(original));
        let automatic = c.handle(Request::Automatic);
        watch(&mut c, "restored", 10);
        power.unwrap();
        automatic.unwrap();
        result.unwrap();
        let end = c.hardware.read().unwrap();
        assert_eq!((end.power_mode, end.fan_mode), (start.power_mode, start.fan_mode));
        assert_eq!((end.cpu_curve, end.gpu_curve), (start.cpu_curve, start.gpu_curve));
    }
}
