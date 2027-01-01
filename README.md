# dragon-rs

A lightweight hardware monitor and fan control for the **MSI GL65 Leopard 10SEK**, written in Rust
with egui. The interface is in Indonesian.

This is an unofficial project. It is not affiliated with or endorsed by MSI or SteelSeries.

> **Warning:** this app writes to laptop firmware. It refuses to run on any embedded controller
> firmware other than `16U7EMS1.*`. Do not remove that check. Use it at your own risk.

## Features

- CPU and GPU temperature, fan speed, clock, load and battery, with a graph of 5 minutes, 24 hours or
  30 days
- Custom fan curves that can never cool less than the stock curve the firmware has loaded
- Four power modes: extreme, sport, balanced and eco (eco can slow the CPU to about 0.8 GHz)
- Per-key RGB keyboard light: brightness and one colour for all keys
- Webcam switch
- Game profile: while a game from your list runs, the laptop uses the sport mode and stronger fans,
  and returns to your settings afterwards
- Heat warning after about three minutes at 90 C or more, with the program that uses the CPU most
- Battery health: what a full charge holds now, compared with a new battery, and its change over time
- Technical details of the CPU, memory, graphics, board and drives, without a kernel driver
- Memory release and disk cleanup
- Turning fans and other motion that follow "Animation effects" in Windows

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

Then delete `C:\Program Files\dragon-rs`. It also holds your settings and the temperature records.

### Open the window at logon

The service already starts with Windows. To open the window at logon too, without a UAC prompt, run
this in an elevated PowerShell:

```powershell
$user = [Security.Principal.WindowsIdentity]::GetCurrent().Name
Register-ScheduledTask -TaskName 'Dragon RS' `
  -Trigger (New-ScheduledTaskTrigger -AtLogOn -User $user) `
  -Action (New-ScheduledTaskAction -Execute 'C:\Program Files\dragon-rs\dragon-rs.exe') `
  -Principal (New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest) `
  -Settings (New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero))
```

`uninstall` does not remove this task. To remove it, run
`Unregister-ScheduledTask -TaskName 'Dragon RS'`.

## Not verified

- A custom fan curve under long heavy load and after sleep
- The keyboard light after sleep
- The game profile with a real game; it was tested with a stand-in program
- The look of the heat notification; the warning inside the window was seen

## Credits

- [msi-ec](https://github.com/BeardOverflow/msi-ec): register values for this firmware family
- [msi-perkeyrgb](https://github.com/Askannz/msi-perkeyrgb): keyboard light packet layout

See `docs/DESIGN.md` for the design and `docs/UI-DESIGN.md` for the interface.
