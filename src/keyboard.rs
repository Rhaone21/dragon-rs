//! The per-key RGB keyboard, a SteelSeries controller (USB `1038:1122`) behind HID reports.
//!
//! The packet layout comes from the public `msi-perkeyrgb` Linux driver; the report sizes match
//! the ones this laptop's controller declares. The controller cannot be asked for its colours.

use std::{io, mem::size_of, ptr, thread, time::Duration};

use serde::{Deserialize, Serialize};
use windows_sys::{
    core::GUID,
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                CM_Get_Device_Interface_ListW, CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CR_SUCCESS,
            },
            HumanInterfaceDevice::{HidD_GetHidGuid, HidD_SetFeature},
        },
        Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{
            CreateFileW, WriteFile, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        },
    },
};

/// The lighting interface; the second one sends the media keys.
const DEVICE: &str = "vid_1038&pid_1122&mi_00";
/// The controller drops packets that follow each other too quickly.
const PAUSE: Duration = Duration::from_millis(10);

const SLOTS: usize = 42;
const SLOT_LEN: usize = 12;
/// One byte for the report number, then the header, the key slots and the trailer.
const COLORS_LEN: usize = 1 + 4 + SLOTS * SLOT_LEN + 16;
const REFRESH_LEN: usize = 1 + 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Light {
    /// From 0, off, to 3, full.
    pub level: u8,
    pub color: [u8; 3],
}

impl Light {
    pub const MAX_LEVEL: u8 = 3;

    /// The colour to send: the controller has no separate brightness.
    fn output(self) -> [u8; 3] {
        let percent = [0, 25, 55, 100][usize::from(self.level.min(Self::MAX_LEVEL))];
        self.color.map(|channel| (u16::from(channel) * percent / 100) as u8)
    }
}

/// The controller's key groups, each with its number and key codes.
fn regions() -> [(u8, Vec<u8>); 4] {
    let codes = |ranges: &[(u8, u8)]| ranges.iter().flat_map(|(a, b)| *a..=*b).collect();
    [
        (0x2A, codes(&[(4, 39), (58, 63)])),
        (0x0B, codes(&[(40, 40), (49, 50), (100, 100), (135, 139), (144, 145)])),
        (0x18, codes(&[(41, 48), (51, 57), (101, 101), (224, 230), (240, 240)])),
        (0x24, codes(&[(64, 99)])),
    ]
}

fn colors_packet(region: u8, keys: &[u8], [red, green, blue]: [u8; 3]) -> [u8; COLORS_LEN] {
    let mut packet = [0; COLORS_LEN];
    packet[1] = 0x0E;
    packet[3] = region;
    for (slot, key) in packet[5..].chunks_exact_mut(SLOT_LEN).take(SLOTS).zip(keys) {
        slot.copy_from_slice(&[red, green, blue, 0, 0, 0, 0, 0, 0, 1, 0, *key]);
    }
    packet[COLORS_LEN - 2..].copy_from_slice(&[0x08, 0x39]);
    packet
}

/// Gives all keys the same colour.
pub fn set(light: Light) -> io::Result<()> {
    let device = Device::open()?;
    for (region, keys) in regions() {
        device.feature(&colors_packet(region, &keys, light.output()))?;
        thread::sleep(PAUSE);
    }
    let mut refresh = [0; REFRESH_LEN];
    refresh[1] = 0x09;
    device.output(&refresh)
}

struct Device(HANDLE);

impl Device {
    fn open() -> io::Result<Self> {
        let path = path()?;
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
        if handle == INVALID_HANDLE_VALUE { Err(io::Error::last_os_error()) } else { Ok(Self(handle)) }
    }

    fn feature(&self, report: &[u8]) -> io::Result<()> {
        let ok = unsafe { HidD_SetFeature(self.0, report.as_ptr().cast(), report.len() as u32) };
        if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    fn output(&self, report: &[u8]) -> io::Result<()> {
        let mut written = 0;
        let length = report.len() as u32;
        let ok =
            unsafe { WriteFile(self.0, report.as_ptr(), length, &mut written, ptr::null_mut()) };
        if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// The path of the lighting interface, ending in a zero.
fn path() -> io::Result<Vec<u16>> {
    let mut hid: GUID = unsafe { std::mem::zeroed() };
    unsafe { HidD_GetHidGuid(&mut hid) };
    let mut list = vec![0u16; 64 * 1024 / size_of::<u16>()];
    let result = unsafe {
        CM_Get_Device_Interface_ListW(
            &hid,
            ptr::null(),
            list.as_mut_ptr(),
            list.len() as u32,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    };
    if result != CR_SUCCESS {
        return Err(io::Error::other(format!("could not list the HID devices: {result}")));
    }
    list.split(|unit| *unit == 0)
        .find(|path| String::from_utf16_lossy(path).to_lowercase().contains(DEVICE))
        .map(|path| path.iter().copied().chain([0]).collect())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the RGB keyboard was not found"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_match_the_sizes_the_controller_declares() {
        assert_eq!(COLORS_LEN, 525);
        assert_eq!(REFRESH_LEN, 65);
        assert!(regions().iter().all(|(_, keys)| keys.len() <= SLOTS));
    }

    #[test]
    fn a_packet_holds_one_slot_per_key() {
        let packet = colors_packet(0x0B, &[40, 49], [1, 2, 3]);
        assert_eq!(packet[..5], [0, 0x0E, 0, 0x0B, 0]);
        assert_eq!(packet[5..17], [1, 2, 3, 0, 0, 0, 0, 0, 0, 1, 0, 40]);
        assert_eq!(packet[17..29], [1, 2, 3, 0, 0, 0, 0, 0, 0, 1, 0, 49]);
        assert!(packet[29..523].iter().all(|byte| *byte == 0));
        assert_eq!(packet[523..], [0x08, 0x39]);
    }

    #[test]
    fn the_level_scales_the_colour() {
        let light = |level| Light { level, color: [200, 100, 0] }.output();
        assert_eq!(light(0), [0, 0, 0]);
        assert_eq!(light(1), [50, 25, 0]);
        assert_eq!(light(3), [200, 100, 0]);
    }
}
