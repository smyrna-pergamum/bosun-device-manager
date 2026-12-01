//! Windows backend: Configuration Manager (CfgMgr32) + SetupAPI through the `windows` crate.
//!
//! * Every device instance (present and phantom) comes from `CM_Get_Device_ID_ListW`.
//! * Each one is located with `CM_LOCATE_DEVNODE_PHANTOM`, so non-present ("hidden")
//!   devices are included; `CM_Get_DevNode_Status` failing means "not present".
//! * Properties are read with `CM_Get_DevNode_PropertyW` (DEVPKEY_*).
//! * Enable / disable use the documented class-installer path (`DIF_PROPERTYCHANGE`,
//!   `DICS_FLAG_GLOBAL`); rescan uses `CM_Reenumerate_DevNode` on the root.

use crate::classify::{problem, windows_class_label, windows_kind};
use crate::model::{clean_list, ymd, Device, Driver, Status};
use std::collections::HashMap;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::*;
use windows::Win32::Foundation::DEVPROPKEY;

pub const ROOT_ID: &str = "HTREE\\ROOT\\0";

/// Not exported by the `windows` crate: {83DA6326-97A6-4088-9453-A1923F573B29}, 10.
const DEVPKEY_DEVICE_LAST_KNOWN_PARENT: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29), pid: 10 };

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(b: &[u16]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..end])
}

enum Prop {
    Str(String),
    List(Vec<String>),
    Time(u64),
    Guid(GUID),
    U32(u32),
    Bool(bool),
    Raw(Vec<u8>),
}

impl Prop {
    fn text(&self) -> String {
        match self {
            Prop::Str(s) => s.clone(),
            Prop::List(v) => v.join("\n"),
            Prop::Time(ft) => filetime_text(*ft),
            Prop::Guid(g) => guid_text(g),
            Prop::U32(v) => format!("{v} (0x{v:08x})"),
            Prop::Bool(b) => if *b { "True".into() } else { "False".into() },
            Prop::Raw(b) => b.iter().take(64).map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" "),
        }
    }
}

fn guid_text(g: &GUID) -> String {
    format!("{{{:?}}}", g).to_lowercase()
}

fn filetime_text(ft: u64) -> String {
    let secs = (ft / 10_000_000) as i64 - 11_644_473_600;
    ymd(secs)
}

fn read_prop(inst: u32, key: &DEVPROPKEY) -> Option<Prop> {
    let mut ty = DEVPROPTYPE(0);
    let mut size = 0u32;
    // SAFETY: first call only queries the size (null buffer, size 0).
    let cr = unsafe { CM_Get_DevNode_PropertyW(inst, key, &mut ty, None, &mut size, 0) };
    if cr != CR_BUFFER_SMALL || size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    // SAFETY: buf is `size` bytes long, as reported by the previous call.
    let cr = unsafe { CM_Get_DevNode_PropertyW(inst, key, &mut ty, Some(buf.as_mut_ptr()), &mut size, 0) };
    if cr != CR_SUCCESS {
        return None;
    }
    buf.truncate(size as usize);
    let u16s = || buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<u16>>();
    Some(match ty.0 {
        0x12 => Prop::Str(from_wide(&u16s())),
        0x2012 => Prop::List(from_wide_multi(&u16s())),
        0x10 if buf.len() >= 8 => Prop::Time(u64::from_le_bytes(buf[..8].try_into().ok()?)),
        0x0d if buf.len() >= 16 => {
            // SAFETY: 16 bytes are available; GUID is plain data.
            Prop::Guid(unsafe { std::ptr::read_unaligned(buf.as_ptr() as *const GUID) })
        }
        0x07 if buf.len() >= 4 => Prop::U32(u32::from_le_bytes(buf[..4].try_into().ok()?)),
        0x11 if !buf.is_empty() => Prop::Bool(buf[0] != 0),
        _ => Prop::Raw(buf),
    })
}

fn from_wide_multi(b: &[u16]) -> Vec<String> {
    b.split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
}

fn str_prop(inst: u32, key: &DEVPROPKEY) -> String {
    match read_prop(inst, key) {
        Some(Prop::Str(s)) => s,
        Some(Prop::List(v)) => v.into_iter().next().unwrap_or_default(),
        Some(p) => p.text(),
        None => String::new(),
    }
}

fn list_prop(inst: u32, key: &DEVPROPKEY) -> Vec<String> {
    match read_prop(inst, key) {
        Some(Prop::List(v)) => v,
        Some(Prop::Str(s)) => vec![s],
        _ => vec![],
    }
}

fn all_instance_ids() -> Result<Vec<String>, String> {
    let mut len = 0u32;
    // SAFETY: plain out-parameter.
    let cr = unsafe { CM_Get_Device_ID_List_SizeW(&mut len, PCWSTR::null(), CM_GETIDLIST_FILTER_NONE) };
    if cr != CR_SUCCESS {
        return Err(format!("CM_Get_Device_ID_List_Size failed (CONFIGRET {})", cr.0));
    }
    let mut buf = vec![0u16; len as usize + 64];
    // SAFETY: buffer sized from the call above, with slack for devices that appeared since.
    let cr = unsafe { CM_Get_Device_ID_ListW(PCWSTR::null(), &mut buf, CM_GETIDLIST_FILTER_NONE) };
    if cr != CR_SUCCESS {
        return Err(format!("CM_Get_Device_ID_List failed (CONFIGRET {})", cr.0));
    }
    Ok(from_wide_multi(&buf))
}

fn locate(id: &str) -> Option<u32> {
    let w = wide(id);
    let mut inst = 0u32;
    // SAFETY: `w` is NUL-terminated and outlives the call.
    let cr = unsafe { CM_Locate_DevNodeW(&mut inst, PCWSTR(w.as_ptr()), CM_LOCATE_DEVNODE_PHANTOM) };
    (cr == CR_SUCCESS).then_some(inst)
}

fn class_description(guid: &GUID, cache: &mut HashMap<String, String>) -> Option<String> {
    let k = guid_text(guid);
    if let Some(v) = cache.get(&k) {
        return Some(v.clone());
    }
    let mut buf = [0u16; 256];
    // SAFETY: fixed-size buffer; the API never writes past its length.
    let ok = unsafe { SetupDiGetClassDescriptionW(guid, &mut buf, None) }.is_ok();
    let v = from_wide(&buf);
    if ok && !v.is_empty() {
        cache.insert(k, v.clone());
        Some(v)
    } else {
        None
    }
}

/// Curated set of properties shown in the "Details" tab, in display order.
fn detail_keys() -> Vec<(&'static str, DEVPROPKEY)> {
    vec![
        ("Device description", DEVPKEY_Device_DeviceDesc),
        ("Friendly name", DEVPKEY_Device_FriendlyName),
        ("Bus reported device description", DEVPKEY_Device_BusReportedDeviceDesc),
        ("Device instance path", DEVPKEY_Device_InstanceId),
        ("Hardware IDs", DEVPKEY_Device_HardwareIds),
        ("Compatible IDs", DEVPKEY_Device_CompatibleIds),
        ("Class", DEVPKEY_Device_Class),
        ("Class GUID", DEVPKEY_Device_ClassGuid),
        ("Manufacturer", DEVPKEY_Device_Manufacturer),
        ("Enumerator", DEVPKEY_Device_EnumeratorName),
        ("Location information", DEVPKEY_Device_LocationInfo),
        ("Location paths", DEVPKEY_Device_LocationPaths),
        ("Physical device object name", DEVPKEY_Device_PDOName),
        ("Bus number", DEVPKEY_Device_BusNumber),
        ("Address", DEVPKEY_Device_Address),
        ("UI number", DEVPKEY_Device_UINumber),
        ("Container ID", DEVPKEY_Device_ContainerId),
        ("Parent", DEVPKEY_Device_Parent),
        ("Last known parent", DEVPKEY_DEVICE_LAST_KNOWN_PARENT),
        ("Children", DEVPKEY_Device_Children),
        ("Siblings", DEVPKEY_Device_Siblings),
        ("Service", DEVPKEY_Device_Service),
        ("Driver key", DEVPKEY_Device_Driver),
        ("Driver description", DEVPKEY_Device_DriverDesc),
        ("Driver provider", DEVPKEY_Device_DriverProvider),
        ("Driver version", DEVPKEY_Device_DriverVersion),
        ("Driver date", DEVPKEY_Device_DriverDate),
        ("INF name", DEVPKEY_Device_DriverInfPath),
        ("INF section", DEVPKEY_Device_DriverInfSection),
        ("Driver rank", DEVPKEY_Device_DriverRank),
        ("Install date", DEVPKEY_Device_InstallDate),
        ("First install date", DEVPKEY_Device_FirstInstallDate),
        ("Last arrival date", DEVPKEY_Device_LastArrivalDate),
        ("Last removal date", DEVPKEY_Device_LastRemovalDate),
        ("Is present", DEVPKEY_Device_IsPresent),
    ]
}

fn device(id: &str, inst: u32, classes: &mut HashMap<String, String>, keys: &[(&'static str, DEVPROPKEY)]) -> Device {
    let mut status = CM_DEVNODE_STATUS_FLAGS(0);
    let mut prob = CM_PROB(0);
    // SAFETY: plain out-parameters.
    let present = unsafe { CM_Get_DevNode_Status(&mut status, &mut prob, inst, 0) } == CR_SUCCESS;

    let desc = str_prop(inst, &DEVPKEY_Device_DeviceDesc);
    let friendly = str_prop(inst, &DEVPKEY_Device_FriendlyName);
    let class_name = str_prop(inst, &DEVPKEY_Device_Class);
    let class = match read_prop(inst, &DEVPKEY_Device_ClassGuid) {
        Some(Prop::Guid(g)) => class_description(&g, classes).unwrap_or_else(|| windows_class_label(&class_name)),
        _ => windows_class_label(&class_name),
    };
    let mut parent = str_prop(inst, &DEVPKEY_Device_Parent);
    if parent.is_empty() {
        parent = str_prop(inst, &DEVPKEY_DEVICE_LAST_KNOWN_PARENT);
    }
    let is_root = id.eq_ignore_ascii_case(ROOT_ID);

    let driver = Driver {
        name: str_prop(inst, &DEVPKEY_Device_DriverDesc),
        provider: str_prop(inst, &DEVPKEY_Device_DriverProvider),
        version: str_prop(inst, &DEVPKEY_Device_DriverVersion),
        date: str_prop(inst, &DEVPKEY_Device_DriverDate),
        inf: str_prop(inst, &DEVPKEY_Device_DriverInfPath),
        service: str_prop(inst, &DEVPKEY_Device_Service),
        module: str_prop(inst, &DEVPKEY_Device_DriverInfSection),
    };

    let mut d = Device {
        id: id.to_string(),
        parent: if is_root || parent.is_empty() { if is_root { None } else { Some(ROOT_ID.into()) } } else { Some(parent) },
        name: if !friendly.is_empty() { friendly } else if !desc.is_empty() { desc.clone() } else { id.to_string() },
        description: desc,
        kind: windows_kind(&class_name).into(),
        class,
        manufacturer: str_prop(inst, &DEVPKEY_Device_Manufacturer),
        bus: str_prop(inst, &DEVPKEY_Device_EnumeratorName),
        location: str_prop(inst, &DEVPKEY_Device_LocationInfo),
        hardware_ids: clean_list(list_prop(inst, &DEVPKEY_Device_HardwareIds)),
        compatible_ids: clean_list(list_prop(inst, &DEVPKEY_Device_CompatibleIds)),
        driver: (!driver.is_empty()).then_some(driver),
        present,
        hidden: !present || (status.0 & DN_NO_SHOW_IN_DM.0) != 0,
        ..Default::default()
    };
    if is_root {
        d.name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "This computer".into());
        d.class = "Computer".into();
        d.kind = "computer".into();
        d.hidden = false;
    }
    if !present {
        d.status = Status::NotPresent;
        d.problem_code = Some(45);
        d.problem_text = problem(45).0.into();
        d.problem_remedy = problem(45).1.into();
    } else if status.0 & DN_HAS_PROBLEM.0 != 0 {
        d.problem_code = Some(prob.0);
        d.problem_text = problem(prob.0).0.into();
        d.problem_remedy = problem(prob.0).1.into();
        d.status = if prob == CM_PROB_DISABLED { Status::Disabled } else { Status::Problem };
    }
    d.props = keys
        .iter()
        .filter_map(|(label, key)| read_prop(inst, key).map(|p| (label.to_string(), p.text())))
        .filter(|(_, v)| !v.is_empty())
        .collect();
    d.props.push(("Status flags".into(), format!("0x{:08x}", status.0)));
    if d.problem_code.is_some() {
        d.props.push(("Problem code".into(), d.problem_code.unwrap_or(0).to_string()));
    }
    d
}

pub fn collect_live() -> Result<(Vec<Device>, Vec<String>), String> {
    let ids = all_instance_ids()?;
    let mut classes = HashMap::new();
    let keys = detail_keys();
    let mut warnings = vec![];
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        match locate(&id) {
            Some(inst) => out.push(device(&id, inst, &mut classes, &keys)),
            None => {
                if warnings.len() < 5 {
                    warnings.push(format!("Could not open device node {id}"));
                }
            }
        }
    }
    // The root must come first for the UI.
    if let Some(pos) = out.iter().position(|d| d.id.eq_ignore_ascii_case(ROOT_ID)) {
        let root = out.remove(pos);
        out.insert(0, root);
    }
    Ok((out, warnings))
}

pub fn is_elevated() -> bool {
    // SAFETY: no arguments; returns a BOOL.
    unsafe { windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool()
}

fn access_error(e: windows::core::Error) -> String {
    // E_ACCESSDENIED / ERROR_ACCESS_DENIED → the UI offers a UAC relaunch.
    if e.code().0 as u32 == 0x8007_0005 || e.code().0 == 5 {
        "ELEVATION_REQUIRED: administrator rights are needed to change device state".into()
    } else {
        e.message().to_string()
    }
}

/// Enables or disables a device globally (all hardware profiles), like Device Manager.
pub fn set_enabled(id: &str, enable: bool) -> Result<String, String> {
    if !is_elevated() {
        return Err("ELEVATION_REQUIRED: administrator rights are needed to change device state".into());
    }
    let w = wide(id);
    // SAFETY: standard SetupAPI sequence; the info set is destroyed on every path.
    unsafe {
        let set = SetupDiCreateDeviceInfoList(None, None).map_err(|e| e.message().to_string())?;
        let mut data = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
        let r = (|| {
            SetupDiOpenDeviceInfoW(set, PCWSTR(w.as_ptr()), None, 0, Some(&mut data)).map_err(access_error)?;
            let params = SP_PROPCHANGE_PARAMS {
                ClassInstallHeader: SP_CLASSINSTALL_HEADER { cbSize: std::mem::size_of::<SP_CLASSINSTALL_HEADER>() as u32, InstallFunction: DIF_PROPERTYCHANGE },
                StateChange: if enable { DICS_ENABLE } else { DICS_DISABLE },
                Scope: DICS_FLAG_GLOBAL,
                HwProfile: 0,
            };
            SetupDiSetClassInstallParamsW(set, Some(&data), Some(&params.ClassInstallHeader), std::mem::size_of::<SP_PROPCHANGE_PARAMS>() as u32).map_err(access_error)?;
            SetupDiCallClassInstaller(DIF_PROPERTYCHANGE, set, Some(&data)).map_err(access_error)?;
            Ok::<_, String>(())
        })();
        let _ = SetupDiDestroyDeviceInfoList(set);
        r?;
    }
    Ok(if enable { "Device enabled".into() } else { "Device disabled".into() })
}

/// "Scan for hardware changes": re-enumerates the whole device tree.
pub fn rescan() -> Result<String, String> {
    let mut root = 0u32;
    // SAFETY: plain out-parameter; null device id = root of the tree.
    unsafe {
        let cr = CM_Locate_DevNodeW(&mut root, PCWSTR::null(), CM_LOCATE_DEVNODE_NORMAL);
        if cr != CR_SUCCESS {
            return Err(format!("CM_Locate_DevNode failed (CONFIGRET {})", cr.0));
        }
        let cr = CM_Reenumerate_DevNode(root, CM_REENUMERATE_FLAGS(0));
        if cr == CR_ACCESS_DENIED {
            return Err("ELEVATION_REQUIRED: administrator rights are needed to scan for hardware changes".into());
        }
        if cr != CR_SUCCESS {
            return Err(format!("CM_Reenumerate_DevNode failed (CONFIGRET {})", cr.0));
        }
    }
    Ok("Scan for hardware changes completed".into())
}

/// Restarts the app through the UAC "runas" verb. Never elevates silently.
pub fn relaunch_elevated() -> Result<(), String> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let w = wide(&exe.display().to_string());
    let verb = wide("runas");
    // SAFETY: all strings are NUL-terminated and live for the call.
    let h = unsafe { ShellExecuteW(None, PCWSTR(verb.as_ptr()), PCWSTR(w.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    if h.0 as isize > 32 {
        Ok(())
    } else {
        Err("The administrator restart was cancelled.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_round_trip() {
        assert_eq!(from_wide(&wide("PCI\\VEN_8086")), "PCI\\VEN_8086");
        assert_eq!(from_wide_multi(&[65, 0, 66, 67, 0, 0]), vec!["A", "BC"]);
    }

    #[test]
    fn filetime_to_date() {
        // 2024-01-01T00:00:00Z
        assert_eq!(filetime_text(133_485_408_000_000_000), "2024-01-01");
    }

    /// Smoke test against the real machine: the tree has a root and many devices.
    #[test]
    fn enumerates_this_machine() {
        let (devs, _) = collect_live().expect("enumeration works without elevation");
        assert!(devs.len() > 20, "only {} devices", devs.len());
        assert_eq!(devs[0].id.to_uppercase(), ROOT_ID);
        assert!(devs.iter().any(|d| d.kind == "cpu" || d.class.contains("Processor")));
    }
}
