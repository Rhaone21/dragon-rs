# dragon-rs design

Goal: a light replacement for MSI Dragon Center on the
GL65 Leopard 10SEK (board MS-16U7), mainly to get better cooling without lowering CPU clocks.

## Approaches considered

- Configure YAMDCC for this model: fastest, but not our own UI.
- A small app with only fan control.
- **Chosen:** cover the useful Dragon Center features in Rust, in stages.

## Rules

- Code is written from protocol notes; MSI code is not copied.
- Refuse to run on any EC firmware other than `16U7EMS1.*`.
- Only a small service writes to the firmware, using an allowlist, and it restores automatic fan
  mode on errors or excessive temperature. The UI reaches the firmware only through the service.
- A custom fan duty is never lower than the stock duty, so no profile cools less than stock.
- The service runs from Program Files, because it runs as SYSTEM.

## Firmware protocol (WMI v1, `root\WMI`)

`MSI_ACPI` (WMI v2) returns "Not supported" on this machine. Values are instances of the
classes below, indexed by the suffix of `InstanceName`.

| Location | Meaning | Evidence |
|---|---|---|
| `MSI_CPU[1]`, `MSI_VGA[1]` | temperature in C; 0 or 255 = unavailable | Dragon Center code, live read |
| `MSI_CPU[2]` | current CPU fan duty in percent (EC `0x71`) | inferred: reads 80 at 94 C, matching the curve |
| `MSI_CPU/VGA[5..=10]` | six temperature thresholds (CPU: EC `0x6A..=0x6F`) | ACPI table, live read |
| `MSI_CPU/VGA[11..=17]` | seven fan duties (CPU: EC `0x72..=0x78`); Dragon Center writes only 11..=16 | ACPI table, code, live read |
| `MSI_AP[2,3]`, `MSI_AP[4,5]` | CPU, GPU fan period, low byte first; RPM = 480000 / period | code, live read |
| `MSI_System[7]` | performance (shift) mode, EC `0xF2`; read as 193 | code, `msi-ec` driver, live read: C4 extreme, C0 sport, C1 balanced, C2 eco |
| `MSI_System[8]` | keyboard light level, EC `0xF3`; no effect on this RGB keyboard | live write on 2026-12-24 |
| `MSI_Device[0]` bit 1 | webcam on | code; live write on 2026-12-24 |
| `MSI_System[9]` | fan mode, EC `0xF4`: bits 6-7 clear = auto, bit 7 set = custom curve | code; live write on 2026-12-24 |
| `MSI_Software[6..=17]` | EC firmware version, ASCII | live read |
