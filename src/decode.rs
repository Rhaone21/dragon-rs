//! Pure decoding of the raw values exposed by the MSI firmware (WMI v1 layout).

use serde::{Deserialize, Serialize};

pub const SUPPORTED_FIRMWARE_PREFIX: &str = "16U7EMS1.";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FanCurve {
    /// Temperature thresholds in degrees Celsius.
    pub temps: [u8; 6],
    /// Fan duty in percent: `duties[0]` applies below `temps[0]`, `duties[n]` from `temps[n - 1]`.
    pub duties: [u8; 7],
}

pub fn temperature(raw: i64) -> Option<u8> {
    match raw {
        1..=254 => Some(raw as u8),
        _ => None,
    }
}

pub fn fan_rpm(low: i64, high: i64) -> Option<u32> {
    let low = u8::try_from(low).ok()?;
    let high = u8::try_from(high).ok()?;
    let period = u32::from(high) << 8 | u32::from(low);
    Some(if period == 0 { 0 } else { 480_000 / period })
}

/// `MSI_CPU` and `MSI_VGA` share this layout: thresholds at 5..=10, duties at 11..=17.
pub fn fan_curve(raw: &[i64]) -> Option<FanCurve> {
    Some(FanCurve { temps: bytes(raw, 5)?, duties: bytes(raw, 11)? })
}

fn bytes<const N: usize>(raw: &[i64], start: usize) -> Option<[u8; N]> {
    let mut out = [0; N];
    for (slot, value) in out.iter_mut().zip(raw.get(start..start + N)?) {
        *slot = u8::try_from(*value).ok()?;
    }
    Some(out)
}

/// `MSI_Software` holds the firmware version as ASCII at 6..=17.
pub fn firmware(raw: &[i64]) -> Option<String> {
    raw.get(6..18)?
        .iter()
        .map(|v| u8::try_from(*v).ok().filter(u8::is_ascii_graphic).map(char::from))
        .collect()
}

/// A firmware version that passed the support check. Raw EC access requires one, so the
/// check cannot be skipped.
#[derive(Clone, Debug, PartialEq)]
pub struct SupportedFirmware(String);

impl SupportedFirmware {
    pub fn new(version: String) -> Result<Self, UnsupportedFirmware> {
        if version.starts_with(SUPPORTED_FIRMWARE_PREFIX) {
            Ok(Self(version))
        } else {
            Err(UnsupportedFirmware(version))
        }
    }
}

impl std::fmt::Display for SupportedFirmware {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, PartialEq)]
pub struct UnsupportedFirmware(String);

impl std::fmt::Display for UnsupportedFirmware {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unsupported firmware: {}", self.0)
    }
}

impl std::error::Error for UnsupportedFirmware {}

/// WMI instance names end in `_<index>`; their enumeration order is not guaranteed.
pub fn instance_index(name: &str) -> Option<usize> {
    name.rsplit_once('_')?.1.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Captured from a GL65 Leopard 10SEK on 2026-12-24.
    const CPU: [i64; 19] = [13, 94, 80, 100, 0, 50, 57, 64, 71, 78, 85, 0, 40, 48, 56, 64, 72, 80, 0];
    const SOFTWARE: [i64; 18] = [1, 3, 0, 0, 0, 0, 49, 54, 85, 55, 69, 77, 83, 49, 46, 49, 48, 53];

    #[test]
    fn decodes_captured_cpu_block() {
        assert_eq!(temperature(CPU[1]), Some(94));
        let curve = fan_curve(&CPU).unwrap();
        assert_eq!(curve.temps, [50, 57, 64, 71, 78, 85]);
        assert_eq!(curve.duties, [0, 40, 48, 56, 64, 72, 80]);
    }

    #[test]
    fn rejects_invalid_temperatures() {
        for raw in [-1, 0, 255, 300] {
            assert_eq!(temperature(raw), None);
        }
    }

    #[test]
    fn converts_fan_period_to_rpm() {
        assert_eq!(fan_rpm(101, 0), Some(4752));
        assert_eq!(fan_rpm(138, 0), Some(3478));
        assert_eq!(fan_rpm(0, 1), Some(1875));
        assert_eq!(fan_rpm(0, 0), Some(0));
        assert_eq!(fan_rpm(256, 0), None);
    }

    #[test]
    fn rejects_short_or_out_of_range_curves() {
        assert_eq!(fan_curve(&CPU[..17]), None);
        let mut bad = CPU;
        bad[5] = 999;
        assert_eq!(fan_curve(&bad), None);
    }

    #[test]
    fn recognises_only_the_known_firmware_family() {
        let fw = firmware(&SOFTWARE).unwrap();
        assert_eq!(fw, "16U7EMS1.105");
        assert!(SupportedFirmware::new(fw).is_ok());
        assert!(SupportedFirmware::new("17E7EMS1.105".into()).is_err());
        assert_eq!(firmware(&[0; 18]), None);
    }

    #[test]
    fn parses_instance_suffix_numerically() {
        assert_eq!(instance_index(r"ACPI\PNP0C14\0_10"), Some(10));
        assert_eq!(instance_index("nope"), None);
    }
}
