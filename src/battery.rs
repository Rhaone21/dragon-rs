//! Battery health from the Windows battery driver. Read only; the firmware is not touched.

use std::{io, mem::size_of, ptr};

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
    fn the_laptop_battery_answers() {
        let battery = battery().unwrap();
        println!("{battery:?}, {:.1} %", battery.health() * 100.0);
        assert!(battery.health() > 0.0);
    }
}
