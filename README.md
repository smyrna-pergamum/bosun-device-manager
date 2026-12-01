<p align="center">
  <img src="design/icon-1024.png" width="128" height="128" alt="Bosun Device Manager icon" />
</p>

<h1 align="center">Bosun Device Manager</h1>

<p align="center">
  <b>Devices and drivers for Windows, Linux and macOS</b><br/>
  A native device tree built in Rust: by type or by connection (ACPI → PCI → USB), with properties, drivers, hardware IDs, problem codes and hidden devices.
</p>

<p align="center">
  <a href="https://github.com/smyrna-pergamum/bosun-device-manager/releases/latest"><b>⬇ Download the latest release</b></a> ·
  <a href="#features">Features</a> ·
  <a href="#platform-support">Platform support</a> ·
  <a href="#building-from-source">Build</a> ·
  <a href="#safety-model">Safety model</a>
</p>

<p align="center">
  <a href="https://github.com/smyrna-pergamum/bosun-device-manager/actions/workflows/build.yml"><img src="https://github.com/smyrna-pergamum/bosun-device-manager/actions/workflows/build.yml/badge.svg" alt="Build status" /></a>
  <img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT License" />
  <img src="https://img.shields.io/badge/Tauri-2-24c8db" alt="Tauri 2" />
  <img src="https://img.shields.io/badge/Rust-stable-orange" alt="Rust" />
</p>

On a ship, the **bosun** looks after the gear: rigging, tackle and every piece of equipment on deck. Bosun does the same for a computer. It is part of a family of system tools with
[Bridge Computer Management](https://github.com/smyrna-pergamum/bridge-computer-management) and
[Binnacle Resource Manager](https://github.com/smyrna-pergamum/binnacle-resource-manager), and shares their look.

![Devices by type, with the properties of a graphics card](docs/screenshots/by-type-dark.png)

## Download

Get the files from **[Releases → latest](https://github.com/smyrna-pergamum/bosun-device-manager/releases/latest)**:

| Platform | Package |
|---|---|
| Windows 10 / 11 (x64) | `…_x64-setup.exe` (NSIS installer), `…_x64_en-US.msi`, or `…_x64-portable.exe` (no install) |
| Ubuntu / Debian (x64) | `…_amd64.deb` |
| Fedora / RHEL / openSUSE (x64) | `…x86_64.rpm` |
| macOS 11+ (Apple Silicon) | `…_aarch64.dmg` or the zipped `.app` |

Every release has a `SHA256SUMS.txt`. The builds are not code-signed: Windows SmartScreen asks you to confirm (**More info → Run anyway**) and on macOS you open the app once with right-click → **Open**.

## Features

- **Device tree by type**: devices grouped by class (Display adapters, Network adapters, Universal Serial Bus controllers, …), like the classic Device Manager. Classes with a problem device open automatically.
- **Device tree by connection**: the real topology, read natively: computer → ACPI → PCI root complex → bridges → controllers → USB hubs → interfaces → HID collections.
- **Device properties** in five tabs: *General* (status, type, manufacturer, location, bus), *Driver* (provider, version, date, INF / kernel module / kext bundle, service), *Details* (every raw property, with a picker like Device Manager's Details tab), *Hardware IDs* (instance path, hardware and compatible IDs) and *Relations* (parent chain and children).
- **Problem codes**: all Windows `CM_PROB_*` codes, with Microsoft's text and a suggested fix. On Linux a PCI device or USB interface with no bound driver is flagged.
- **Hidden devices**: Windows phantom (non-present) and “no-show” devices, Linux virtual devices and absent ACPI nodes, macOS device-tree nubs nothing has matched. Toggle them with **Hidden** or <kbd>Ctrl</kbd>+<kbd>H</kbd>.
- **Drivers view**: every driver package in use, with provider, version, date and the devices bound to it.
- **Search everywhere**: filter the tree by name, hardware ID, driver, INF or module; <kbd>Ctrl</kbd>+<kbd>K</kbd> opens a command palette that also finds devices.
- **Windows actions**: enable, disable and *scan for hardware changes*, each confirmed, administrator-gated and recorded in the activity log.
- **Export** the whole inventory as JSON or CSV, or a single device's properties as JSON.
- Keyboard-driven tree (<kbd>↑</kbd> <kbd>↓</kbd> <kbd>←</kbd> <kbd>→</kbd>, <kbd>Enter</kbd>), right-click menus, dark and light themes, compact and comfortable density.
- Responsive down to a **760 px** window: the sidebar collapses to icons and device details move into a slide-over panel.

| | |
|---|---|
| ![Overview](docs/screenshots/overview-dark.png) | ![Devices by connection, light theme](docs/screenshots/by-connection-light.png) |
| **Overview**: problems, disabled and hidden devices, device types and buses | **By connection**: the physical tree, here with a USB serial adapter that has no driver (Code 28) |

![Drivers](docs/screenshots/drivers-dark.png)

## Platform support

| Capability | Windows 10 / 11 | Linux | macOS 11+ |
|---|---|---|---|
| Data source | SetupAPI + CfgMgr32 (`windows` crate) | sysfs (`/sys/devices`) | IOKit registry, IOService plane (`ioreg -a -l`) |
| Tree by type | ✅ setup classes (`SetupDiGetClassDescription`) | ✅ from PCI / USB class codes and subsystems | ✅ from PCI / USB class codes and nub names |
| Tree by connection | ✅ `DEVPKEY_Device_Parent` | ✅ sysfs directory hierarchy | ✅ registry hierarchy (drivers folded into their nub) |
| Device names | Friendly name / device description | `pci.ids` / `usb.ids` when installed (hwdata), USB string descriptors | `model`, USB / HID product strings |
| Driver details | Provider, version, date, INF, INF section, service | Bound driver, kernel module, module version, in-tree or not | Driver class, bundle identifier, version |
| Hardware / compatible IDs | ✅ | ✅ Windows-style PCI / USB IDs + modalias | ✅ PCI / USB / HID IDs, `compatible` |
| Problem detection | ✅ all `CM_PROB_*` codes | No-driver devices | PCI nubs with no matched driver |
| Hidden devices | Phantom + `DN_NO_SHOW_IN_DM` | `/sys/devices/virtual`, ACPI `_STA` absent, disconnected DRM outputs | Unmatched device-tree nubs |
| Enable / disable / rescan | ✅ administrator, confirmed, audited | — read-only | — read-only |
| Root required to read | No | No | No |

## Building from source

Requirements: **Node.js 20+**, **Rust (stable)** and the [Tauri 2 prerequisites](https://tauri.app/start/prerequisites/) for your OS (WebView2 on Windows, `libwebkit2gtk-4.1-dev` on Linux, Xcode command-line tools on macOS).

```bash
git clone https://github.com/smyrna-pergamum/bosun-device-manager.git
cd bosun-device-manager
npm ci

npm run dev          # browser preview with clearly labelled DEMO DATA (http://localhost:5187)
npx tauri dev        # the desktop app, reading this computer's devices
npx tauri build      # installers in src-tauri/target/release/bundle/

cd src-tauri
cargo test           # parser fixtures (sysfs, ioreg, pci.ids), tables, audit log, live snapshot
cargo clippy --all-targets -- -D warnings
```

`npm run icons` regenerates every app icon from `design/icon-1024.png` (rendered from `design/bosun-icon.svg`).

CI ([`.github/workflows/build.yml`](.github/workflows/build.yml)) runs clippy and the tests on Windows, Ubuntu 22.04 and macOS, then builds the bundles. Pushing a `v*` tag publishes a single release with every platform's files and `SHA256SUMS.txt`.

## Architecture

```
bosun-device-manager/
├─ index.html, src/            Vite + vanilla JS frontend (shared design system with Bridge)
│  ├─ main.js                  shell: navigation, command palette, export, keyboard
│  ├─ tree.js                  device tree component (by type / by connection, search, keyboard)
│  ├─ details.js               device properties: General · Driver · Details · Hardware IDs · Relations
│  ├─ pages.js                 Overview, Drivers, Problems, Hidden devices, Activity log, Settings
│  ├─ api.js                   Tauri IPC bridge; falls back to demo.js in a plain browser
│  └─ demo.js                  fictional workstation for the browser preview (labelled DEMO DATA)
├─ src-tauri/src/
│  ├─ lib.rs                   Tauri commands: app_info, snapshot, action, audit_log, …
│  ├─ model.rs                 platform-neutral Device / Driver / Snapshot model, tree repair
│  ├─ classify.rs              PCI & USB class codes, Windows classes, CM_PROB_* table
│  ├─ ids.rs                   pci.ids / usb.ids parser
│  ├─ audit.rs                 append-only JSON-lines activity log
│  └─ platform/
│     ├─ windows.rs            CM_Get_Device_ID_List, CM_Locate_DevNode (phantom), DEVPKEY_* properties,
│     │                        DIF_PROPERTYCHANGE enable/disable, CM_Reenumerate_DevNode rescan
│     ├─ linux.rs              sysfs walker: uevent, subsystem / driver links, PCI & USB attributes, ACPI
│     └─ macos.rs              IOService plist parser: nubs, drivers (CFBundleIdentifier), PCI / USB / HID
└─ design/                     icon source (SVG) and 1024 px render
```

Every backend produces the same `Device` records (id, parent, class, kind, driver, IDs, status, raw properties). The frontend only ever sees that model, so all three platforms share one UI. The Linux and macOS parsers are plain Rust that compile and run their fixture tests on every OS.

## Safety model

- **Reading is harmless.** Building the tree never changes anything and needs no administrator or root rights.
- **Changes are Windows-only** (enable, disable, scan for hardware changes). Linux and macOS are strictly read-only.
- **Every change is confirmed** in a dialog that names the device and its impact (for example: disabling an input, display, storage or network device can cut off access).
- **Administrator rights are never taken silently.** Without them Bosun offers a restart through the Windows UAC prompt.
- **The backend validates every request** against an allow-list of actions and checks the device instance ID before calling SetupAPI.
- **Every requested change is logged**, successful or not, to an append-only `audit.log` in the app data folder (action, device, result, elevation, user, time).
- **No network access and no telemetry.** The Content Security Policy allows only the app itself and Tauri IPC.

## ReactOS reference and license

The device-tree views and the problem-code behaviour follow the familiar Windows Device Manager and the ReactOS `devmgr` component, **used only as a reference for user experience and behaviour**. ReactOS is licensed under the GPL; **no ReactOS code is included or adapted** in Bosun. Everything here was written from scratch, from public documentation (Microsoft Learn for SetupAPI, CfgMgr32 and the problem codes; the PCI-SIG and USB-IF class code lists; the Linux sysfs ABI; Apple's IOKit documentation).

Bosun Device Manager is released under the **[MIT License](LICENSE)**. © 2026 smyrna-pergamum.
