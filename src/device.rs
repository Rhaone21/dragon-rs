//! Laptop settings besides the fans: power mode and webcam.
//!
//! The values were checked against the public `msi-ec` Linux driver, which lists this exact
//! firmware family, and by live readings on this laptop.

use serde::{Deserialize, Serialize};

/// Performance mode ("shift mode"), stored in EC `0xF2` and `MSI_System[7]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerMode {
    Extreme,
    Sport,
    Balanced,
    Eco,
}

impl PowerMode {
    pub const ALL: [Self; 4] = [Self::Extreme, Self::Sport, Self::Balanced, Self::Eco];

    pub fn raw(self) -> u8 {
        match self {
            Self::Extreme => 0xC4,
            Self::Sport => 0xC0,
            Self::Balanced => 0xC1,
            Self::Eco => 0xC2,
        }
    }

    pub fn from_raw(raw: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.raw() == raw)
    }
}

/// Webcam bit in `MSI_Device[0]`.
const WEBCAM: u8 = 0x02;
/// Set by the firmware after a write; only the low bits are settings.
const DEVICE_FLAGS: u8 = 0xC0;

pub fn webcam_on(devices: u8) -> bool {
    devices & WEBCAM != 0
}

/// The value to write to `MSI_Device[0]`; the other devices keep their state.
pub fn with_webcam(devices: u8, on: bool) -> u8 {
    devices & !(DEVICE_FLAGS | WEBCAM) | if on { WEBCAM } else { 0 }
}

pub fn devices_writable(value: u8) -> bool {
    value & DEVICE_FLAGS == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_modes_round_trip() {
        for mode in PowerMode::ALL {
            assert_eq!(PowerMode::from_raw(mode.raw()), Some(mode));
        }
        // Read on 2026-12-24 while Dragon Center showed its balanced scenario.
        assert_eq!(PowerMode::from_raw(193), Some(PowerMode::Balanced));
        assert_eq!(PowerMode::from_raw(0xC3), None);
    }

    #[test]
    fn webcam_values_match_the_ones_tested_on_the_laptop() {
        assert!(webcam_on(0x0B) && !webcam_on(0x49));
        assert_eq!(with_webcam(0x0B, false), 0x09);
        assert_eq!(with_webcam(0x49, true), 0x0B);
        assert!(devices_writable(0x09) && !devices_writable(0x49));
    }
}
