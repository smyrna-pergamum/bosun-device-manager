//! Per-OS device collection. The Linux and macOS parsers are plain Rust and compile
//! (and are unit-tested) on every platform; only the Windows backend needs Win32.

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub mod linux;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub mod macos;
#[cfg(windows)]
pub mod windows;

use crate::model::Device;

pub struct Collected {
    pub source: &'static str,
    pub devices: Vec<Device>,
    pub warnings: Vec<String>,
}

pub fn collect() -> Result<Collected, String> {
    #[cfg(windows)]
    {
        let (devices, warnings) = windows::collect_live()?;
        Ok(Collected { source: "SetupAPI / CfgMgr32", devices, warnings })
    }
    #[cfg(target_os = "linux")]
    {
        let (devices, warnings) = linux::collect_live();
        Ok(Collected { source: "sysfs (/sys/devices)", devices, warnings })
    }
    #[cfg(target_os = "macos")]
    {
        let (devices, warnings) = macos::collect_live()?;
        Ok(Collected { source: "IOKit registry (IOService plane)", devices, warnings })
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        Err("This operating system is not supported.".into())
    }
}

pub fn is_elevated() -> bool {
    #[cfg(windows)]
    {
        windows::is_elevated()
    }
    #[cfg(unix)]
    {
        // SAFETY: geteuid has no preconditions.
        unsafe { geteuid() == 0 }
    }
    #[cfg(not(any(windows, unix)))]
    {
        false
    }
}

#[cfg(unix)]
extern "C" {
    fn geteuid() -> u32;
}

pub const CAN_MODIFY: bool = cfg!(windows);

/// Enable / disable / rescan. Only Windows supports changes; elsewhere the app is read-only.
pub fn act(kind: &str, id: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        match kind {
            "device.enable" => windows::set_enabled(id, true),
            "device.disable" => windows::set_enabled(id, false),
            "devices.rescan" => windows::rescan(),
            _ => Err(format!("Unknown action {kind}")),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (kind, id);
        Err("Bosun is read-only on this platform.".into())
    }
}

pub fn relaunch_elevated() -> Result<(), String> {
    #[cfg(windows)]
    {
        windows::relaunch_elevated()
    }
    #[cfg(not(windows))]
    {
        Err("Restart Bosun with sudo / an administrator account to see privileged details.".into())
    }
}
