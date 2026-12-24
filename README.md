# dragon-rs

A lightweight hardware monitor and fan control for the **MSI GL65 Leopard 10SEK**, written in Rust
with egui. The interface is in Indonesian.

This is an unofficial project. It is not affiliated with or endorsed by MSI or SteelSeries.

> **Warning:** this app writes to laptop firmware. It refuses to run on any embedded controller
> firmware other than `16U7EMS1.*`. Do not remove that check. Use it at your own risk.

## Features

- CPU and GPU temperature, fan speed, clock, load and battery, with a five minute graph
- Custom fan curves that can never cool less than the stock curve
- Four power modes: extreme, sport, balanced and eco (eco can slow the CPU to about 0.8 GHz)
- Per-key RGB keyboard light: brightness and one colour for all keys
- Webcam switch
- Memory release and disk cleanup

A small Windows service owns the hardware. It returns the fans to automatic mode when the
temperature is too high, a fan stops, or the sensors fail.

## Build and install

Needs Windows, Rust with the MSVC toolchain, and an elevated PowerShell:

```powershell
cargo test
cargo build --release
.\target\release\dragon-service.exe install
```

`install` copies the programs to `C:\Program Files\dragon-rs`, starts the service and adds a Start
menu shortcut. Close the app before you update it. To remove the service and the shortcut:

```powershell
.\target\release\dragon-service.exe uninstall
```

Then delete `C:\Program Files\dragon-rs`.

## Not verified

- A custom fan curve under long heavy load and after sleep
- The keyboard light after sleep

## Credits

- [msi-ec](https://github.com/BeardOverflow/msi-ec): register values for this firmware family
- [msi-perkeyrgb](https://github.com/Askannz/msi-perkeyrgb): keyboard light packet layout

See `docs/DESIGN.md` for the design and `docs/UI-DESIGN.md` for the interface.
