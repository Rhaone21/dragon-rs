//! Battery health from the Windows battery driver. Read only; the firmware is not touched.

use std::{fs, io, mem::size_of, os::windows::process::CommandExt, process::Command, ptr};

use windows_sys::Win32::{
    Devices::DeviceAndDriverInstallation::{
        CM_Get_Device_Interface_ListW, CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CR_SUCCESS,
    },
    Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
    System::{
        Power::{
            BatteryInformation, BATTERY_CAPACITY_RELATIVE, BATTERY_INFORMATION,
            BATTERY_QUERY_INFORMATION, BATTERY_UNKNOWN_CAPACITY, GUID_DEVICE_BATTERY,
            IOCTL_BATTERY_QUERY_INFORMATION, IOCTL_BATTERY_QUERY_TAG,
        },
        Threading::CREATE_NO_WINDOW,
        IO::DeviceIoControl,
    },
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Battery {
    /// What a full charge holds now, in mWh.
    pub full: u32,
    /// What a full charge held when the battery was new, in mWh.
    pub design: u32,
    /// `None` if the firmware does not count them, as on this laptop.
    pub cycles: Option<u32>,
}

impl Battery {
    fn new(info: &BATTERY_INFORMATION) -> Option<Self> {
        let known = |capacity: u32| capacity != 0 && capacity != BATTERY_UNKNOWN_CAPACITY;
        // Relative capacities have no unit.
        let absolute = info.Capabilities & BATTERY_CAPACITY_RELATIVE == 0;
        (absolute && known(info.FullChargedCapacity) && known(info.DesignedCapacity)).then(|| Self {
            full: info.FullChargedCapacity,
            design: info.DesignedCapacity,
            cycles: Some(info.CycleCount).filter(|cycles| *cycles > 0),
        })
    }

    /// The share of the original capacity that is left. A new battery can hold a bit more.
    pub fn health(&self) -> f32 {
        (self.full as f32 / self.design as f32).min(1.0)
    }
}

/// The first battery that reports its capacity.
pub fn battery() -> Option<Battery> {
    paths().iter().find_map(|path| Battery::new(&query(path).ok()?))
}

/// The capacity at one time in the past.
#[derive(Clone, Debug, PartialEq)]
pub struct Past {
    /// Local date as `2026-12-31`.
    pub date: String,
    pub health: f32,
}

/// What Windows itself has noted about the capacity, oldest first. Its battery report is the only
/// source, and only exists as a file.
pub fn history() -> io::Result<Vec<Past>> {
    let path = std::env::temp_dir().join(format!("dragon-rs-battery-{}.xml", std::process::id()));
    let status = Command::new("powercfg")
        .args(["/batteryreport", "/xml", "/output"])
        .arg(&path)
        .creation_flags(CREATE_NO_WINDOW)
        .status()?;
    let report = fs::read_to_string(&path);
    let _ = fs::remove_file(&path);
    if !status.success() {
        return Err(io::Error::other("powercfg failed"));
    }
    Ok(parse_history(&report?))
}

/// Evenly spaced values from the first date to the last one; Windows notes them irregularly. A
/// capacity counts until the next one is noted.
pub fn evenly(history: &[Past], count: usize) -> Vec<Past> {
    let days: Vec<i64> = history.iter().filter_map(|past| day_number(&past.date)).collect();
    let (Some(first), Some(last)) = (days.first(), days.last()) else { return Vec::new() };
    if days.len() != history.len() || count < 2 || last <= first {
        return history.to_vec();
    }
    let steps = count as i64 - 1;
    (0..count as i64)
        .map(|index| {
            let day = first + (last - first) * index / steps;
            history[days.partition_point(|noted| *noted <= day).max(1) - 1].clone()
        })
        .collect()
}

/// Days since a fixed date, for a date such as `2026-12-31`.
fn day_number(date: &str) -> Option<i64> {
    let mut parts = date.split('-').map(str::parse::<i64>);
    let (year, month, day) = (parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?);
    // The year begins in March here, so that the leap day is its last one.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    Some(year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day)
}

fn parse_history(report: &str) -> Vec<Past> {
    report
        .split("<HistoryEntry")
        .skip(1)
        .filter_map(|entry| {
            let entry = &entry[..entry.find('>')?];
            let value = |name: &str| {
                // Windows puts every attribute on its own line.
                entry.split_ascii_whitespace().find_map(|part| {
                    part.strip_prefix(name)?.strip_prefix("=\"")?.split('"').next()
                })
            };
            let date = value("LocalStartDate")?.get(..10)?.to_string();
            let full: f32 = value("FullChargeCapacity")?.parse().ok()?;
            let design: f32 = value("DesignCapacity")?.parse().ok()?;
            (full > 0.0 && design > 0.0).then(|| Past { date, health: (full / design).min(1.0) })
        })
        .collect()
}

/// The paths of the battery devices, each ending in a zero.
fn paths() -> Vec<Vec<u16>> {
    let mut list = vec![0u16; 4096];
    let result = unsafe {
        CM_Get_Device_Interface_ListW(
            &GUID_DEVICE_BATTERY,
            ptr::null(),
            list.as_mut_ptr(),
            list.len() as u32,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    };
    if result != CR_SUCCESS {
        return Vec::new();
    }
    list.split(|unit| *unit == 0)
        .filter(|path| !path.is_empty())
        .map(|path| path.iter().copied().chain([0]).collect())
        .collect()
}

fn query(path: &[u16]) -> io::Result<BATTERY_INFORMATION> {
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            0,
            ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let info = (|| {
        // Zero means: do not wait for a battery.
        let tag: u32 = control(handle, IOCTL_BATTERY_QUERY_TAG, &0u32)?;
        let query = BATTERY_QUERY_INFORMATION {
            BatteryTag: tag,
            InformationLevel: BatteryInformation,
            AtRate: 0,
        };
        control(handle, IOCTL_BATTERY_QUERY_INFORMATION, &query)
    })();
    unsafe { CloseHandle(handle) };
    info
}

/// `O` must be a plain C type for which any bytes are valid.
fn control<I, O: Copy>(handle: HANDLE, code: u32, input: &I) -> io::Result<O> {
    let mut output: O = unsafe { std::mem::zeroed() };
    let mut length = 0;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            code,
            ptr::from_ref(input).cast(),
            size_of::<I>() as u32,
            (&raw mut output).cast(),
            size_of::<O>() as u32,
            &mut length,
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else if length as usize != size_of::<O>() {
        Err(io::ErrorKind::InvalidData.into())
    } else {
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(full: u32, design: u32, cycles: u32) -> BATTERY_INFORMATION {
        let mut info: BATTERY_INFORMATION = unsafe { std::mem::zeroed() };
        (info.FullChargedCapacity, info.DesignedCapacity, info.CycleCount) = (full, design, cycles);
        info
    }

    #[test]
    fn health_compares_the_capacity_with_a_new_battery() {
        let battery = Battery::new(&info(37_489, 51_368, 0)).unwrap();
        assert_eq!((battery.health() * 100.0).round(), 73.0);
        assert_eq!(battery.cycles, None, "zero means that the firmware does not count");
        let new = Battery::new(&info(52_000, 51_368, 3)).unwrap();
        assert_eq!((new.health(), new.cycles), (1.0, Some(3)));
    }

    #[test]
    fn unusable_capacities_are_refused() {
        assert_eq!(Battery::new(&info(0, 51_368, 0)), None);
        assert_eq!(Battery::new(&info(37_489, 0, 0)), None);
        assert_eq!(Battery::new(&info(BATTERY_UNKNOWN_CAPACITY, 51_368, 0)), None);
        let relative = BATTERY_INFORMATION { Capabilities: BATTERY_CAPACITY_RELATIVE, ..info(73, 100, 0) };
        assert_eq!(Battery::new(&relative), None);
    }

    #[test]
    fn the_report_gives_the_health_per_date() {
        let report = r#"<History><HistoryEntry StartDate="2022-06-13T11:36:29Z" LocalStartDate="2022-06-13T18:36:29"
                DesignCapacity="51368" FullChargeCapacity="40996" CycleCount="0" />
            <HistoryEntry StartDate="x" LocalStartDate="2022-06-20T12:35:46" DesignCapacity="51368" FullChargeCapacity="0" /></History>"#;
        let history = parse_history(report);
        assert_eq!(history.len(), 1, "an empty capacity is no reading");
        assert_eq!((history[0].date.as_str(), (history[0].health * 100.0).round()), ("2022-06-13", 80.0));
    }

    #[test]
    fn values_are_spread_evenly_over_the_dates() {
        assert_eq!(day_number("2024-03-01").unwrap() - day_number("2024-02-28").unwrap(), 2);
        assert_eq!(day_number("2027-01-01").unwrap() - day_number("2026-01-01").unwrap(), 365);
        let past = |date: &str, health| Past { date: date.into(), health };
        let history = [past("2026-01-01", 0.9), past("2026-01-02", 0.8), past("2026-01-11", 0.7)];
        let values: Vec<f32> = evenly(&history, 3).iter().map(|past| past.health).collect();
        assert_eq!(values, [0.9, 0.8, 0.7]);
        assert_eq!(evenly(&history, 11).len(), 11);
        assert_eq!(evenly(&history[..1], 5).len(), 1);
        assert!(evenly(&[], 5).is_empty());
    }

    #[test]
    fn windows_has_a_history() {
        let history = history().unwrap();
        println!("{} entries, {:?} to {:?}", history.len(), history.first(), history.last());
        assert!(!history.is_empty());
        assert!(history.is_sorted_by(|a, b| a.date <= b.date));
    }

    #[test]
    fn the_laptop_battery_answers() {
        let battery = battery().unwrap();
        println!("{battery:?}, {:.1} %", battery.health() * 100.0);
        assert!(battery.health() > 0.0);
    }
}
