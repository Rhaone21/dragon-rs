//! Memory, drive and hardware information that needs no administrator rights.

use std::{collections::HashMap, mem::size_of, ptr};

use windows_sys::Win32::{
    Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{
        CreateFileW, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    },
    System::{
        Ioctl::{
            PropertyStandardQuery, StorageDeviceProperty, IOCTL_STORAGE_QUERY_PROPERTY,
            STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY,
        },
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        IO::DeviceIoControl,
    },
};
use wmi::{COMLibrary, Variant, WMIConnection};

use crate::pipe_io::wide;

const DRIVE_FIXED: u32 = 3;
const MAX_DRIVES: u32 = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub used: u64,
    pub total: u64,
}

impl Usage {
    pub fn share(&self) -> f32 {
        if self.total == 0 { 0.0 } else { self.used as f32 / self.total as f32 }
    }
}

pub fn memory() -> Option<Usage> {
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then(|| Usage {
        used: status.ullTotalPhys - status.ullAvailPhys,
        total: status.ullTotalPhys,
    })
}

/// Usage of each fixed volume, with its letter.
pub fn volumes() -> Vec<(char, Usage)> {
    let mask = unsafe { GetLogicalDrives() };
    (b'A'..=b'Z')
        .filter(|letter| mask & (1 << (letter - b'A')) != 0)
        .filter_map(|letter| {
            let root = wide(&format!("{}:\\", char::from(letter)));
            if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
                return None;
            }
            let (mut total, mut free) = (0u64, 0u64);
            let ok = unsafe {
                GetDiskFreeSpaceExW(root.as_ptr(), ptr::null_mut(), &mut total, &mut free)
            };
            (ok != 0).then(|| (char::from(letter), Usage { used: total.saturating_sub(free), total }))
        })
        .collect()
}

/// Model names of the physical drives. Their temperature is left out: on this laptop the
/// storage drivers answer the temperature query with an I/O error.
pub fn drives() -> Vec<String> {
    (0..MAX_DRIVES).filter_map(drive).collect()
}

fn drive(number: u32) -> Option<String> {
    let path = wide(&format!(r"\\.\PhysicalDrive{number}"));
    // No access rights are requested: the property query does not need any.
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            0,
            ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    // u64 elements keep the buffer aligned for the descriptor.
    let mut buffer = [0u64; 128];
    let mut length = 0;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&raw const query).cast(),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut length,
            ptr::null_mut(),
        )
    };
    unsafe { CloseHandle(handle) };
    if ok == 0 || (length as usize) < size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
        return None;
    }
    let descriptor = unsafe { &*buffer.as_ptr().cast::<STORAGE_DEVICE_DESCRIPTOR>() };
    let bytes =
        unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), length as usize) };
    // An offset of zero means that the drive has no such text.
    let text = |offset: u32| {
        let tail = bytes.get(offset as usize..).filter(|_| offset != 0).unwrap_or_default();
        let end = tail.iter().position(|byte| *byte == 0).unwrap_or(tail.len());
        String::from_utf8_lossy(&tail[..end]).trim().to_string()
    };
    let name = format!("{} {}", text(descriptor.VendorIdOffset), text(descriptor.ProductIdOffset));
    Some(name.trim().to_string())
}

/// Name and value pairs for the information page. Missing values are left out.
pub fn hardware_info() -> Vec<(&'static str, String)> {
    let Ok(wmi) = COMLibrary::new().and_then(WMIConnection::new) else { return Vec::new() };
    let query = |sql: &str| -> Vec<HashMap<String, Variant>> { wmi.raw_query(sql).unwrap_or_default() };
    let text = |row: &HashMap<String, Variant>, key: &str| match row.get(key) {
        Some(Variant::String(value)) => Some(value.trim().to_string()).filter(|v| !v.is_empty()),
        _ => None,
    };
    let number = |row: &HashMap<String, Variant>, key: &str| match row.get(key) {
        Some(Variant::UI8(value)) => Some(*value),
        Some(Variant::UI4(value)) => Some((*value).into()),
        Some(Variant::I4(value)) => u64::try_from(*value).ok(),
        _ => None,
    };
    let mut info = Vec::new();
    for (label, class, key) in [
        ("Laptop", "Win32_ComputerSystem", "Model"),
        ("Motherboard", "Win32_BaseBoard", "Product"),
        ("BIOS", "Win32_BIOS", "SMBIOSBIOSVersion"),
        ("CPU", "Win32_Processor", "Name"),
        ("GPU", "Win32_VideoController", "Name"),
        ("Windows", "Win32_OperatingSystem", "Caption"),
        ("Build", "Win32_OperatingSystem", "BuildNumber"),
    ] {
        let rows = query(&format!("SELECT {key} FROM {class}"));
        info.extend(rows.iter().filter_map(|row| Some((label, text(row, key)?))));
    }
    for row in query("SELECT Capacity, ConfiguredClockSpeed, DeviceLocator FROM Win32_PhysicalMemory") {
        if let Some(capacity) = number(&row, "Capacity") {
            let slot = text(&row, "DeviceLocator").unwrap_or_default();
            // "Speed" is what the module could do, not what it runs at.
            let speed = number(&row, "ConfiguredClockSpeed").map_or(String::new(), |speed| format!(", {speed} MT/s"));
            info.push(("RAM", format!("{} GB{speed} ({slot})", capacity >> 30)));
        }
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_and_volumes_are_plausible() {
        let memory = memory().unwrap();
        assert!(memory.used > 0 && memory.used < memory.total);
        let volumes = volumes();
        assert!(!volumes.is_empty());
        assert!(volumes.iter().all(|(_, usage)| usage.used <= usage.total && usage.total > 0));
    }

    #[test]
    fn drives_have_a_name() {
        let drives = drives();
        println!("{drives:?}");
        assert!(!drives.is_empty());
        assert!(drives.iter().all(|drive| !drive.is_empty()));
    }

    #[test]
    fn hardware_info_knows_the_processor() {
        let info = hardware_info();
        println!("{info:#?}");
        assert!(info.iter().any(|(label, _)| *label == "CPU"));
    }
}
