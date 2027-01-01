//! Technical details of the hardware, without a kernel driver: from CPUID, WMI and the registry.

use std::{
    arch::x86_64::{__cpuid, __cpuid_count},
    collections::HashMap,
};

use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use wmi::{COMLibrary, Variant, WMIConnection};

use crate::registry;

/// The display adapters in the registry; WMI cannot show more than 4 GB of video memory.
const ADAPTERS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";

pub struct Group {
    pub name: &'static str,
    pub rows: Vec<(&'static str, String)>,
}

type Row = HashMap<String, Variant>;

fn text(row: &Row, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Variant::String(value)) => Some(value.trim().to_string()).filter(|v| !v.is_empty()),
        _ => None,
    }
}

fn number(row: &Row, key: &str) -> Option<u64> {
    match row.get(key) {
        Some(Variant::UI8(value)) => Some(*value),
        Some(Variant::UI4(value)) => Some((*value).into()),
        Some(Variant::UI2(value)) => Some((*value).into()),
        Some(Variant::I4(value)) => u64::try_from(*value).ok(),
        // WMI hands over 64-bit numbers as text.
        Some(Variant::String(value)) => value.parse().ok(),
        _ => None,
    }
}

/// Missing values are left out.
pub fn details() -> Vec<Group> {
    let wmi = COMLibrary::new().and_then(WMIConnection::new);
    let query = |sql: &str| -> Vec<Row> {
        wmi.as_ref().ok().and_then(|wmi| wmi.raw_query(sql).ok()).unwrap_or_default()
    };
    let mut groups = vec![Group { name: "Prosesor", rows: processor(&query) }];
    for row in query("SELECT Manufacturer, PartNumber, SMBIOSMemoryType, Speed, ConfiguredClockSpeed, ConfiguredVoltage, DeviceLocator FROM Win32_PhysicalMemory") {
        groups.push(Group { name: "RAM", rows: memory(&row) });
    }
    for row in query("SELECT Name, DriverVersion, DriverDate FROM Win32_VideoController") {
        groups.push(Group { name: "Kartu grafis", rows: graphics(&row) });
    }
    let mut board = Vec::new();
    for row in query("SELECT Manufacturer, Product, Version FROM Win32_BaseBoard") {
        board.extend(text(&row, "Manufacturer").map(|v| ("Pembuat", v)));
        board.extend(text(&row, "Product").map(|v| ("Model", v)));
        board.extend(text(&row, "Version").map(|v| ("Versi", v)));
    }
    for row in query("SELECT SMBIOSBIOSVersion, ReleaseDate FROM Win32_BIOS") {
        board.extend(text(&row, "SMBIOSBIOSVersion").map(|v| ("BIOS", v)));
        board.extend(text(&row, "ReleaseDate").and_then(|v| date(&v)).map(|v| ("Tanggal BIOS", v)));
    }
    groups.push(Group { name: "Motherboard", rows: board });
    for row in query("SELECT Model, FirmwareRevision, Size FROM Win32_DiskDrive") {
        let mut rows = Vec::new();
        rows.extend(text(&row, "Model").map(|v| ("Model", v)));
        rows.extend(text(&row, "FirmwareRevision").map(|v| ("Firmware", v)));
        rows.extend(number(&row, "Size").map(|v| ("Ukuran", format!("{} GB", v / 1_000_000_000))));
        groups.push(Group { name: "Drive", rows });
    }
    groups.retain(|group| !group.rows.is_empty());
    groups
}

fn processor(query: &impl Fn(&str) -> Vec<Row>) -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();
    for row in query("SELECT Name, NumberOfCores, NumberOfLogicalProcessors, MaxClockSpeed FROM Win32_Processor") {
        rows.extend(text(&row, "Name").map(|v| ("Nama", v)));
        if let (Some(cores), Some(threads)) =
            (number(&row, "NumberOfCores"), number(&row, "NumberOfLogicalProcessors"))
        {
            rows.push(("Core / thread", format!("{cores} / {threads}")));
        }
        rows.extend(number(&row, "MaxClockSpeed").map(|v| ("Clock dasar", format!("{v} MHz"))));
    }
    let (family, model, stepping) = signature(__cpuid(1).eax);
    rows.push(("Family / model / stepping", format!("{family} / {model} / {stepping}")));
    rows.extend(caches());
    rows.push(("Instruksi", instructions().join(", ")));
    rows
}

/// Family, model and stepping from CPUID leaf 1, with the extended fields where they count.
fn signature(eax: u32) -> (u32, u32, u32) {
    let (stepping, model, family) = (eax & 0xF, eax >> 4 & 0xF, eax >> 8 & 0xF);
    let extended = matches!(family, 6 | 15);
    let model = if extended { (eax >> 16 & 0xF) << 4 | model } else { model };
    let family = if family == 15 { family + (eax >> 20 & 0xFF) } else { family };
    (family, model, stepping)
}

/// Each cache of one core, from the Intel cache leaf; empty on processors without it.
fn caches() -> Vec<(&'static str, String)> {
    if __cpuid(0).eax < 4 {
        return Vec::new();
    }
    (0..8)
        .map(|index| __cpuid_count(4, index))
        .take_while(|leaf| leaf.eax & 0x1F != 0)
        .filter_map(|leaf| {
            let ways = (leaf.ebx >> 22) + 1;
            let parts = (leaf.ebx >> 12 & 0x3FF) + 1;
            let line = (leaf.ebx & 0xFFF) + 1;
            let size = u64::from(ways) * u64::from(parts) * u64::from(line) * (u64::from(leaf.ecx) + 1);
            let (name, owner) = match (leaf.eax >> 5 & 7, leaf.eax & 0x1F) {
                (1, 1) => ("Cache L1 data", "per core"),
                (1, 2) => ("Cache L1 instruksi", "per core"),
                (2, _) => ("Cache L2", "per core"),
                (3, _) => ("Cache L3", "bersama"),
                _ => return None,
            };
            Some((name, format!("{} KB {owner}, {ways}-way", size / 1024)))
        })
        .collect()
}

fn instructions() -> Vec<&'static str> {
    [
        ("SSE4.2", is_x86_feature_detected!("sse4.2")),
        ("AES", is_x86_feature_detected!("aes")),
        ("AVX", is_x86_feature_detected!("avx")),
        ("AVX2", is_x86_feature_detected!("avx2")),
        ("FMA3", is_x86_feature_detected!("fma")),
        ("BMI2", is_x86_feature_detected!("bmi2")),
        ("SHA", is_x86_feature_detected!("sha")),
        ("AVX-512", is_x86_feature_detected!("avx512f")),
    ]
    .into_iter()
    .filter_map(|(name, known)| known.then_some(name))
    .collect()
}

fn memory(row: &Row) -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();
    rows.extend(text(row, "DeviceLocator").map(|v| ("Slot", v)));
    rows.extend(text(row, "Manufacturer").map(|v| ("Merek", v)));
    rows.extend(text(row, "PartNumber").map(|v| ("Part number", v)));
    // Numbers from the SMBIOS specification.
    let kind = match number(row, "SMBIOSMemoryType") {
        Some(24) => Some("DDR3"),
        Some(26) => Some("DDR4"),
        Some(34) => Some("DDR5"),
        _ => None,
    };
    rows.extend(kind.map(|v| ("Tipe", v.into())));
    if let Some(speed) = number(row, "ConfiguredClockSpeed") {
        let rated = number(row, "Speed").filter(|rated| *rated != speed);
        let rated = rated.map_or(String::new(), |rated| format!(" (kepingnya bisa {rated})"));
        rows.push(("Kecepatan", format!("{speed} MT/s{rated}")));
    }
    let volts = number(row, "ConfiguredVoltage").filter(|millivolts| *millivolts > 0);
    rows.extend(volts.map(|v| ("Tegangan", format!("{},{:02} V", v / 1000, v % 1000 / 10))));
    rows
}

fn graphics(row: &Row) -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();
    let Some(name) = text(row, "Name") else { return rows };
    let memory = registry::children(HKEY_LOCAL_MACHINE, ADAPTERS)
        .iter()
        .filter(|key| registry::text(HKEY_LOCAL_MACHINE, key, "DriverDesc").as_deref() == Some(&name))
        .find_map(|key| registry::number(HKEY_LOCAL_MACHINE, key, "HardwareInformation.qwMemorySize"));
    let nvidia = name.contains("NVIDIA");
    rows.push(("Nama", name));
    rows.extend(memory.map(|v| ("Memori", format!("{} GB", v >> 30))));
    if let Some(version) = text(row, "DriverVersion") {
        let short = nvidia.then(|| nvidia_version(&version)).flatten();
        rows.push(("Driver", short.map_or(version.clone(), |short| format!("{short} ({version})"))));
    }
    rows.extend(text(row, "DriverDate").and_then(|v| date(&v)).map(|v| ("Tanggal driver", v)));
    rows
}

/// NVIDIA's own number is in the last five digits: 32.0.16.2147 is 621.47.
fn nvidia_version(version: &str) -> Option<String> {
    let digits: String = version.chars().filter(char::is_ascii_digit).collect();
    let own = digits.get(digits.len().checked_sub(5)?..)?;
    Some(format!("{}.{}", &own[..3], &own[3..]))
}

/// A WMI time such as `20201117000000.000000+000` as `2020-11-17`.
fn date(time: &str) -> Option<String> {
    let day = time.get(..8).filter(|day| day.bytes().all(|byte| byte.is_ascii_digit()))?;
    Some(format!("{}-{}-{}", &day[..4], &day[4..6], &day[6..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_decoded() {
        assert_eq!(signature(0xA0652), (6, 165, 2), "the i7-10750H");
        assert_eq!(nvidia_version("32.0.16.2147").as_deref(), Some("621.47"));
        assert_eq!(nvidia_version("1.2"), None);
        assert_eq!(date("20201117000000.000000+000").as_deref(), Some("2020-11-17"));
        assert_eq!(date("soon"), None);
    }

    #[test]
    fn the_laptop_has_details() {
        let groups = details();
        for group in &groups {
            println!("{}: {:#?}", group.name, group.rows);
        }
        for name in ["Prosesor", "RAM", "Kartu grafis", "Motherboard", "Drive"] {
            assert!(groups.iter().any(|group| group.name == name), "{name}");
        }
    }
}
