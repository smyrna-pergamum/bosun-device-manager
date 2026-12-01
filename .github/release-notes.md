**Bosun Device Manager {{VERSION}}** — devices and drivers for Windows, Linux and macOS (Tauri 2 + Rust).

## Downloads

| Platform | File | Notes |
|---|---|---|
| Windows 10/11 (x64) | `Bosun Device Manager_{{VERSION}}_x64-setup.exe` | NSIS installer (recommended); per-user or all-users |
| Windows 10/11 (x64) | `Bosun Device Manager_{{VERSION}}_x64_en-US.msi` | MSI package for managed / silent installs |
| Windows 10/11 (x64) | `Bosun-Device-Manager_{{VERSION}}_x64-portable.exe` | Single executable, no installation (needs WebView2, built into Windows 11) |
| Debian / Ubuntu (x64) | `Bosun Device Manager_{{VERSION}}_amd64.deb` | `sudo apt install ./Bosun*.deb` |
| Fedora / RHEL / openSUSE (x64) | `Bosun Device Manager-{{VERSION}}-1.x86_64.rpm` | `sudo dnf install ./Bosun*.rpm` |
| macOS 11+ (Apple Silicon) | `Bosun Device Manager_{{VERSION}}_aarch64.dmg` | Drag to *Applications* |
| macOS 11+ (Apple Silicon) | `Bosun-Device-Manager_{{VERSION}}_aarch64.app.zip` | Zipped `.app`, no installer |

Verify downloads with `SHA256SUMS.txt`.

## What it does

- Native device tree, **by type** (classes) and **by connection** (root → ACPI → PCI → USB → HID).
- Device properties, driver details (provider, version, date, INF / kernel module / kext), hardware and compatible IDs.
- Windows problem codes (CM_PROB_*) with explanations and suggested fixes; Linux “no driver bound” detection.
- Hidden devices: Windows phantom (non-present) devices, Linux virtual devices, inactive IOKit nubs.
- **Windows only:** enable, disable and *scan for hardware changes* — confirmed, administrator-gated and written to an activity log.
- Linux (sysfs) and macOS (IOKit registry) are strictly read-only.

## ⚠️ Unsigned builds

These binaries are **not code-signed or notarized**, so the operating system warns on first launch:

- **Windows SmartScreen** — “Windows protected your PC”: click **More info → Run anyway**.
- **macOS Gatekeeper** — right-click the app → **Open** → **Open**, or run `xattr -dr com.apple.quarantine "/Applications/Bosun Device Manager.app"`.
