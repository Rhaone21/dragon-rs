//! Access to the firmware sensors, the fan settings and the Windows counters.

use std::{collections::HashMap, ptr};

use serde::{Deserialize, Serialize};
use windows::Win32::System::Wmi::{IWbemContext, WBEM_FLAG_UPDATE_ONLY, WBEM_GENERIC_FLAG_TYPE};
use windows_sys::Win32::System::{
    Performance::*,
    Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
};
use wmi::{COMLibrary, IWbemClassWrapper, Variant, WMIConnection};

use crate::{
    control::Hardware,
    decode::{self, FanCurve, SupportedFirmware},
    device::PowerMode,
    fan::{Fan, Register},
    keyboard::{self, Light},
    processes::{self, Process, Times},
};

/// Missing from windows-sys; value from pdh.h.
const PDH_FMT_NOCAP100: u32 = 0x8000;

pub type Error = Box<dyn std::error::Error + Send + Sync>;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub cpu_temp: Option<u8>,
    pub gpu_temp: Option<u8>,
    /// The firmware reports 0 while the discrete GPU is powered down.
    pub gpu_asleep: bool,
    pub cpu_rpm: Option<u32>,
    pub gpu_rpm: Option<u32>,
    pub cpu_curve: Option<FanCurve>,
    pub gpu_curve: Option<FanCurve>,
    /// Bit 7 selects the custom curve; with bits 6 and 7 clear the firmware is in automatic mode.
    pub fan_mode: Option<u8>,
    /// `None` if the firmware reports a mode this app does not know.
    pub power_mode: Option<PowerMode>,
    /// `MSI_Device[0]`: one bit per built-in device, see `device::webcam_on`.
    pub devices: Option<u8>,
    pub cpu_load: Option<f64>,
    pub cpu_mhz: Option<f64>,
    pub battery_percent: Option<u8>,
    pub on_ac: bool,
}

impl Snapshot {
    pub fn curve(&self, fan: Fan) -> Option<&FanCurve> {
        match fan {
            Fan::Cpu => self.cpu_curve.as_ref(),
            Fan::Gpu => self.gpu_curve.as_ref(),
        }
    }
}

pub struct Sensors {
    wmi: WMIConnection,
    counters: Counters,
    pub firmware: SupportedFirmware,
}

impl Sensors {
    pub fn open() -> Result<Self, Error> {
        let wmi = WMIConnection::with_namespace_path("root\\WMI", COMLibrary::new()?)?;
        let firmware = decode::firmware(&read_block(&wmi, "MSI_Software", "Software")?)
            .ok_or("could not read the firmware version")?;
        let firmware = SupportedFirmware::new(firmware)?;
        Ok(Self { wmi, counters: Counters::open()?, firmware })
    }

    pub fn read(&mut self) -> Result<Snapshot, Error> {
        let cpu = read_block(&self.wmi, "MSI_CPU", "CPU")?;
        let gpu = read_block(&self.wmi, "MSI_VGA", "VGA")?;
        let fans = read_block(&self.wmi, "MSI_AP", "AP")?;
        let system = read_block(&self.wmi, "MSI_System", "System")?;
        let devices = read_block(&self.wmi, "MSI_Device", "Device")?;
        let byte = |index: usize| system.get(index).and_then(|v| u8::try_from(*v).ok());
        let rpm = |low: usize| decode::fan_rpm(*fans.get(low)?, *fans.get(low + 1)?);
        let (cpu_load, cpu_mhz) = self.counters.read();
        let (battery_percent, on_ac) = battery();
        Ok(Snapshot {
            cpu_temp: cpu.get(1).copied().and_then(decode::temperature),
            gpu_temp: gpu.get(1).copied().and_then(decode::temperature),
            gpu_asleep: gpu.get(1) == Some(&0),
            cpu_rpm: rpm(2),
            gpu_rpm: rpm(4),
            cpu_curve: decode::fan_curve(&cpu),
            gpu_curve: decode::fan_curve(&gpu),
            fan_mode: byte(9),
            power_mode: byte(7).and_then(PowerMode::from_raw),
            devices: devices.first().and_then(|value| u8::try_from(*value).ok()),
            cpu_load,
            cpu_mhz,
            battery_percent,
            on_ac,
        })
    }

    /// Writes one setting. The caller has to read it back.
    pub fn write(&mut self, register: Register, value: u8) -> Result<(), Error> {
        if !register.allows(value) {
            return Err(format!("refusing to write {value} to {register:?}").into());
        }
        let (class, property, index) = match register {
            Register::Duty(Fan::Cpu, step) => ("MSI_CPU", "CPU", 11 + step),
            Register::Duty(Fan::Gpu, step) => ("MSI_VGA", "VGA", 11 + step),
            Register::Mode => ("MSI_System", "System", 9),
            Register::Power => ("MSI_System", "System", 7),
            Register::Devices => ("MSI_Device", "Device", 0),
        };
        for instance in self.wmi.exec_query(format!("SELECT * FROM {class}"))? {
            let instance: IWbemClassWrapper = instance?;
            let Variant::String(name) = instance.get_property("InstanceName")? else { continue };
            if decode::instance_index(&name) != Some(index) {
                continue;
            }
            instance.put_property(property, value)?;
            unsafe {
                self.wmi.svc.PutInstance(
                    &instance.inner,
                    WBEM_GENERIC_FLAG_TYPE(WBEM_FLAG_UPDATE_ONLY.0),
                    None::<&IWbemContext>,
                    None,
                )?;
            }
            return Ok(());
        }
        Err(format!("{class}[{index}] not found").into())
    }
}

/// The real laptop: sensors and settings through WMI, the keyboard light through USB.
pub struct Laptop {
    sensors: Sensors,
}

impl Laptop {
    pub fn open() -> Result<Self, Error> {
        Ok(Self { sensors: Sensors::open()? })
    }

    pub fn firmware(&self) -> &SupportedFirmware {
        &self.sensors.firmware
    }
}

impl Hardware for Laptop {
    fn read(&mut self) -> Result<Snapshot, Error> {
        self.sensors.read()
    }

    fn write(&mut self, register: Register, value: u8) -> Result<(), Error> {
        self.sensors.write(register, value)
    }

    fn light(&mut self, light: Light) -> Result<(), Error> {
        Ok(keyboard::set(light)?)
    }

    fn processes(&mut self) -> Vec<Process> {
        processes::running()
    }

    fn process_times(&mut self) -> Times {
        processes::times()
    }
}

fn read_block(wmi: &WMIConnection, class: &str, property: &str) -> Result<Vec<i64>, Error> {
    let rows: Vec<HashMap<String, Variant>> =
        wmi.raw_query(format!("SELECT InstanceName, {property} FROM {class}"))?;
    let mut values = Vec::with_capacity(rows.len());
    for row in &rows {
        let index = match row.get("InstanceName") {
            Some(Variant::String(name)) => decode::instance_index(name),
            _ => None,
        }
        .ok_or_else(|| format!("{class}: bad instance name"))?;
        let value = row
            .get(property)
            .and_then(integer)
            .ok_or_else(|| format!("{class}[{index}]: value is not an integer"))?;
        values.push((index, value));
    }
    values.sort_unstable();
    if values.iter().enumerate().any(|(i, (index, _))| i != *index) {
        return Err(format!("{class}: instances are not contiguous").into());
    }
    Ok(values.into_iter().map(|(_, value)| value).collect())
}

fn integer(value: &Variant) -> Option<i64> {
    Some(match value {
        Variant::I1(v) => (*v).into(),
        Variant::I2(v) => (*v).into(),
        Variant::I4(v) => (*v).into(),
        Variant::I8(v) => *v,
        Variant::UI1(v) => (*v).into(),
        Variant::UI2(v) => (*v).into(),
        Variant::UI4(v) => (*v).into(),
        _ => return None,
    })
}

fn battery() -> (Option<u8>, bool) {
    let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return (None, false);
    }
    let percent = Some(status.BatteryLifePercent).filter(|p| *p <= 100);
    (percent, status.ACLineStatus == 1)
}

/// PDH is much cheaper to poll than the equivalent WMI performance classes.
struct Counters {
    query: isize,
    load: isize,
    performance: isize,
    base_mhz: isize,
}

impl Counters {
    fn open() -> Result<Self, Error> {
        let mut c = Self { query: 0, load: 0, performance: 0, base_mhz: 0 };
        check(unsafe { PdhOpenQueryW(ptr::null(), 0, &mut c.query) })?;
        for (name, slot) in [
            ("% Processor Utility", &mut c.load),
            ("% Processor Performance", &mut c.performance),
            ("Processor Frequency", &mut c.base_mhz),
        ] {
            let path: Vec<u16> = format!("\\Processor Information(_Total)\\{name}\0").encode_utf16().collect();
            check(unsafe { PdhAddEnglishCounterW(c.query, path.as_ptr(), 0, slot) })?;
        }
        check(unsafe { PdhCollectQueryData(c.query) })?;
        Ok(c)
    }

    /// Returns (load %, effective MHz). Rates need two samples, so the first call may be empty.
    fn read(&mut self) -> (Option<f64>, Option<f64>) {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return (None, None);
        }
        let mhz = value(self.base_mhz).zip(value(self.performance)).map(|(base, p)| base * p / 100.0);
        (value(self.load).map(|l| l.min(100.0)), mhz)
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}

fn value(counter: isize) -> Option<f64> {
    let mut out: PDH_FMT_COUNTERVALUE = unsafe { std::mem::zeroed() };
    let status = unsafe {
        PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE | PDH_FMT_NOCAP100, ptr::null_mut(), &mut out)
    };
    (status == 0).then_some(unsafe { out.Anonymous.doubleValue })
}

fn check(status: u32) -> Result<(), Error> {
    if status == 0 { Ok(()) } else { Err(format!("PDH error 0x{status:08X}").into()) }
}
