//! macOS backend: reads the IOKit registry (IOService plane) through `ioreg -a -l`
//! (property-list output) and turns device nubs into a connection tree. Read-only.
//!
//! IOKit model: a *nub* (IOPCIDevice, IOUSBHostDevice, AppleARMIODevice, ...) represents
//! hardware; a *driver* object attaches as its child and carries a `CFBundleIdentifier`.
//! Driver objects are folded into their nub, and nubs they publish are re-parented to it.

use crate::classify::{pci_class, usb_class};
use crate::model::{clean_list, Device, Driver, Status};
use plist::{Dictionary, Value};
use std::collections::HashSet;

pub const ROOT_ID: &str = "IOService:/";
const MAX_DEVICES: usize = 6000;
const MAX_PROPS: usize = 80;

fn s(d: &Dictionary, k: &str) -> Option<String> {
    match d.get(k)? {
        Value::String(v) => Some(v.clone()),
        Value::Data(b) => ascii(b),
        _ => None,
    }
}

fn int(d: &Dictionary, k: &str) -> Option<u64> {
    match d.get(k)? {
        Value::Integer(i) => i.as_unsigned().or_else(|| i.as_signed().map(|v| v as u64)),
        // PCI properties are little-endian data blobs.
        Value::Data(b) if !b.is_empty() && b.len() <= 8 => {
            let mut v = 0u64;
            for (i, x) in b.iter().enumerate() {
                v |= (*x as u64) << (8 * i);
            }
            Some(v)
        }
        _ => None,
    }
}

/// Data that is really a NUL-terminated string (common in the device tree).
fn ascii(b: &[u8]) -> Option<String> {
    let t: &[u8] = match b.iter().position(|&c| c == 0) {
        Some(0) => return None,
        Some(i) => &b[..i],
        None => b,
    };
    if !t.is_empty() && t.iter().all(|c| (0x20..0x7f).contains(c)) {
        Some(String::from_utf8_lossy(t).into_owned())
    } else {
        None
    }
}

fn show(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Integer(i) => i.as_signed().map(|x| x.to_string()).or_else(|| i.as_unsigned().map(|x| x.to_string())).unwrap_or_default(),
        Value::Boolean(b) => if *b { "Yes".into() } else { "No".into() },
        Value::Real(r) => r.to_string(),
        Value::Data(b) => ascii(b).unwrap_or_else(|| {
            let hex: Vec<String> = b.iter().take(48).map(|x| format!("{x:02x}")).collect();
            format!("<{}{}>", hex.join(" "), if b.len() > 48 { " …" } else { "" })
        }),
        Value::Array(a) => {
            let parts: Vec<String> = a.iter().take(8).map(show).collect();
            format!("[{}{}]", parts.join(", "), if a.len() > 8 { ", …" } else { "" })
        }
        Value::Dictionary(d) => format!("{{{} keys}}", d.len()),
        _ => String::new(),
    }
}

fn class_of(d: &Dictionary) -> String {
    s(d, "IOObjectClass").unwrap_or_default()
}

fn is_driver(d: &Dictionary) -> bool {
    d.contains_key("CFBundleIdentifier")
}

fn is_device(d: &Dictionary) -> bool {
    if is_driver(d) {
        return false;
    }
    let c = class_of(d);
    c == "IOPlatformExpertDevice"
        || ["vendor-id", "idVendor", "compatible", "VendorID", "bInterfaceClass"].iter().any(|k| d.contains_key(k))
        || c.contains("PCIDevice")
        || c.contains("USBHostInterface")
}

fn children(d: &Dictionary) -> &[Value] {
    match d.get("IORegistryEntryChildren") {
        Some(Value::Array(a)) => a,
        _ => &[],
    }
}

struct Walker {
    out: Vec<Device>,
    ids: HashSet<String>,
}

impl Walker {
    fn unique(&mut self, base: String) -> String {
        let mut id = base.clone();
        let mut n = 2;
        while !self.ids.insert(id.clone()) {
            id = format!("{base}#{n}");
            n += 1;
        }
        id
    }

    fn walk(&mut self, node: &Dictionary, parent: &str, path: &str) {
        if self.out.len() >= MAX_DEVICES {
            return;
        }
        let name = s(node, "IORegistryEntryName").unwrap_or_else(|| class_of(node));
        let here = format!("{}/{}", path.trim_end_matches('/'), name);
        let mut next_parent = parent.to_string();
        if is_device(node) {
            let id = if class_of(node) == "IOPlatformExpertDevice" { ROOT_ID.to_string() } else { self.unique(format!("IOService:{here}")) };
            if id == ROOT_ID {
                self.ids.insert(id.clone());
            }
            let dev = device(node, &id, if id == ROOT_ID { None } else { Some(parent) }, &here);
            next_parent = id;
            self.out.push(dev);
        }
        for c in children(node) {
            if let Value::Dictionary(cd) = c {
                self.walk(cd, &next_parent, &here);
            }
        }
    }
}

fn driver_of(node: &Dictionary) -> Option<Driver> {
    children(node).iter().filter_map(|c| c.as_dictionary()).find(|c| is_driver(c)).map(|c| Driver {
        name: class_of(c),
        provider: s(c, "CFBundleIdentifier").map(|b| if b.starts_with("com.apple.") { "Apple".to_string() } else { b.split('.').nth(1).unwrap_or("").to_string() }).unwrap_or_default(),
        module: s(c, "CFBundleIdentifier").unwrap_or_default(),
        version: s(c, "CFBundleVersion").unwrap_or_default(),
        service: class_of(c),
        ..Default::default()
    })
}

fn device(n: &Dictionary, id: &str, parent: Option<&str>, path: &str) -> Device {
    let cls = class_of(n);
    let reg_name = s(n, "IORegistryEntryName").unwrap_or_else(|| cls.clone());
    let mut d = Device {
        id: id.to_string(),
        parent: parent.map(str::to_string),
        name: reg_name.clone(),
        bus: "IOKit".into(),
        location: path.to_string(),
        present: true,
        driver: driver_of(n),
        ..Default::default()
    };
    let mut class: String;
    let mut kind: String;

    if cls == "IOPlatformExpertDevice" {
        (class, kind) = ("Computer".into(), "computer".into());
        d.name = s(n, "model").unwrap_or(reg_name.clone());
        d.manufacturer = s(n, "manufacturer").unwrap_or_else(|| "Apple Inc.".into());
        d.bus = "root".into();
    } else if let Some(v) = int(n, "vendor-id") {
        let dv = int(n, "device-id").unwrap_or(0);
        let cc = int(n, "class-code").unwrap_or(0) as u32;
        let (c, k) = pci_class(cc & 0xff_ffff);
        (class, kind) = (c.into(), k.into());
        d.bus = "PCI".into();
        d.name = s(n, "model").unwrap_or_else(|| format!("PCI device {v:04x}:{dv:04x} ({reg_name})"));
        d.hardware_ids.push(format!("PCI\\VEN_{:04X}&DEV_{:04X}", v & 0xffff, dv & 0xffff));
        d.compatible_ids.push(format!("PCI\\CC_{:06X}", cc & 0xff_ffff));
        if let Some(loc) = s(n, "pcidebug") {
            d.location = loc;
        }
        if d.driver.is_none() {
            d.status = Status::Problem;
            d.problem_text = "No driver has matched this PCI device.".into();
            d.problem_remedy = "Install the vendor's driver extension, or ignore it if the device is unused.".into();
        }
    } else if let Some(v) = int(n, "idVendor") {
        let p = int(n, "idProduct").unwrap_or(0);
        d.bus = "USB".into();
        d.name = s(n, "kUSBProductString").or_else(|| s(n, "USB Product Name")).unwrap_or(reg_name.clone());
        d.manufacturer = s(n, "kUSBVendorString").or_else(|| s(n, "USB Vendor Name")).unwrap_or_default();
        let dc = int(n, "bDeviceClass").unwrap_or(0) as u8;
        let (c, k) = if dc == 0 || dc == 0xef { ("Universal Serial Bus devices", "usb") } else { usb_class(dc) };
        (class, kind) = (c.into(), k.into());
        d.hardware_ids.push(format!("USB\\VID_{:04X}&PID_{:04X}", v & 0xffff, p & 0xffff));
        if let Some(l) = int(n, "locationID") {
            d.location = format!("USB location 0x{l:08x}");
        }
        if let Some(sn) = s(n, "kUSBSerialNumberString").or_else(|| s(n, "USB Serial Number")) {
            d.props.push(("Serial number".into(), sn));
        }
    } else if let Some(ic) = int(n, "bInterfaceClass") {
        let (c, k) = usb_class(ic as u8);
        (class, kind) = (c.into(), k.into());
        d.bus = "USB".into();
        d.description = format!("USB interface class {ic:02x}");
        d.compatible_ids.push(format!("USB\\Class_{:02X}&SubClass_{:02X}&Prot_{:02X}", ic, int(n, "bInterfaceSubClass").unwrap_or(0), int(n, "bInterfaceProtocol").unwrap_or(0)));
        if d.driver.is_none() {
            d.hidden = true;
        }
    } else if let Some(v) = int(n, "VendorID") {
        let p = int(n, "ProductID").unwrap_or(0);
        d.bus = s(n, "Transport").unwrap_or_else(|| "HID".into());
        d.name = s(n, "Product").unwrap_or(reg_name.clone());
        d.manufacturer = s(n, "Manufacturer").unwrap_or_default();
        (class, kind) = ("Human Interface Devices".into(), "hid".into());
        match (int(n, "PrimaryUsagePage"), int(n, "PrimaryUsage")) {
            (Some(1), Some(2)) => (class, kind) = ("Mice and other pointing devices".into(), "mouse".into()),
            (Some(1), Some(6)) => (class, kind) = ("Keyboards".into(), "keyboard".into()),
            _ => {}
        }
        d.hardware_ids.push(format!("HID\\VID_{:04X}&PID_{:04X}", v & 0xffff, p & 0xffff));
    } else {
        // Device-tree / ACPI / platform nub with a `compatible` list.
        let compat: Vec<String> = match n.get("compatible") {
            Some(Value::Data(b)) => b.split(|c| *c == 0).filter(|x| !x.is_empty()).map(|x| String::from_utf8_lossy(x).into_owned()).collect(),
            Some(Value::String(x)) => vec![x.clone()],
            Some(Value::Array(a)) => a.iter().map(show).collect(),
            _ => vec![],
        };
        d.bus = if cls.contains("ACPI") { "ACPI".into() } else { "Platform".into() };
        d.hardware_ids = compat.clone();
        if let Some(c) = compat.first() {
            d.description = c.clone();
        }
        let l = format!("{} {} {}", reg_name, cls, compat.join(" ")).to_lowercase();
        let pick = |needles: &[&str]| needles.iter().any(|x| l.contains(x));
        (class, kind) = if pick(&["gpu", "agx", "display", "dcp"]) {
            ("Display adapters".into(), "display".into())
        } else if pick(&["audio", "sound", "codec", "speaker", "mic"]) {
            ("Sound, video and game controllers".into(), "audio".into())
        } else if pick(&["bluetooth"]) {
            ("Bluetooth".into(), "bluetooth".into())
        } else if pick(&["wlan", "ethernet", "wifi"]) {
            ("Network adapters".into(), "net".into())
        } else if pick(&["usb", "xhci", "dwc"]) {
            ("Universal Serial Bus controllers".into(), "usb".into())
        } else if pick(&["nvme", "ans", "ahci", "sata"]) {
            ("Storage controllers".into(), "storage".into())
        } else if pick(&["cpu"]) {
            ("Processors".into(), "cpu".into())
        } else if pick(&["camera", "isp"]) {
            ("Cameras".into(), "camera".into())
        } else if pick(&["battery", "smc", "pmu", "charger"]) {
            ("Batteries".into(), "battery".into())
        } else if pick(&["sensor", "temp", "als"]) {
            ("Sensors".into(), "sensor".into())
        } else {
            ("System devices".into(), "system".into())
        };
        // Device-tree nodes nothing has matched are inactive: keep them, but hidden.
        if d.driver.is_none() {
            d.hidden = true;
        }
    }
    d.class = class;
    d.kind = kind;
    d.hardware_ids = clean_list(d.hardware_ids);

    let mut props: Vec<(String, String)> = vec![("Registry path".into(), path.to_string()), ("IOObjectClass".into(), cls)];
    if let Some(e) = int(n, "IORegistryEntryID") {
        props.push(("IORegistryEntryID".into(), format!("0x{e:x}")));
    }
    props.append(&mut d.props);
    for (k, v) in n.iter() {
        if props.len() >= MAX_PROPS {
            break;
        }
        if k == "IORegistryEntryChildren" || k == "IORegistryEntryName" || k == "IOObjectClass" || k == "IORegistryEntryID" {
            continue;
        }
        props.push((k.clone(), show(v)));
    }
    d.props = props;
    d
}

/// Parses `ioreg -a -l` output (XML property list) into devices.
pub fn parse_ioreg(xml: &[u8]) -> Result<Vec<Device>, String> {
    let v = Value::from_reader(std::io::Cursor::new(xml)).map_err(|e| format!("cannot parse ioreg output: {e}"))?;
    let mut w = Walker { out: vec![], ids: HashSet::new() };
    match &v {
        Value::Dictionary(d) => w.walk(d, ROOT_ID, ""),
        Value::Array(a) => {
            for x in a {
                if let Value::Dictionary(d) = x {
                    w.walk(d, ROOT_ID, "");
                }
            }
        }
        _ => return Err("unexpected ioreg output".into()),
    }
    if !w.out.iter().any(|d| d.id == ROOT_ID) {
        w.out.insert(0, Device { id: ROOT_ID.into(), name: "This Mac".into(), class: "Computer".into(), kind: "computer".into(), bus: "root".into(), present: true, ..Default::default() });
    }
    Ok(w.out)
}

/// Collects the live registry (only meaningful on macOS).
pub fn collect_live() -> Result<(Vec<Device>, Vec<String>), String> {
    let out = std::process::Command::new("/usr/sbin/ioreg").args(["-a", "-l", "-w0", "-p", "IOService"]).output().map_err(|e| format!("cannot run ioreg: {e}"))?;
    if !out.status.success() {
        return Err(format!("ioreg failed: {}", String::from_utf8_lossy(&out.stderr)));
    }
    Ok((parse_ioreg(&out.stdout)?, vec![]))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Trimmed from the shape of real `ioreg -a -l -p IOService` output.
    const FIXTURE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
 <key>IOObjectClass</key><string>IORegistryEntry</string>
 <key>IORegistryEntryName</key><string>Root</string>
 <key>IORegistryEntryChildren</key><array>
  <dict>
   <key>IOObjectClass</key><string>IOPlatformExpertDevice</string>
   <key>IORegistryEntryName</key><string>J314sAP</string>
   <key>model</key><data>TWFjQm9va1BybzE4LDMA</data>
   <key>manufacturer</key><data>QXBwbGUgSW5jLgA=</data>
   <key>IORegistryEntryChildren</key><array>
    <dict>
     <key>IOObjectClass</key><string>AppleARMIODevice</string>
     <key>IORegistryEntryName</key><string>gfx-asc</string>
     <key>compatible</key><data>Z3B1LGFneC1hc2MA</data>
     <key>IORegistryEntryChildren</key><array>
      <dict>
       <key>IOObjectClass</key><string>AGXAcceleratorG14X</string>
       <key>IORegistryEntryName</key><string>AGXAcceleratorG14X</string>
       <key>CFBundleIdentifier</key><string>com.apple.AGXG14X</string>
      </dict>
     </array>
    </dict>
    <dict>
     <key>IOObjectClass</key><string>IOPCIDevice</string>
     <key>IORegistryEntryName</key><string>pci14e4,4433</string>
     <key>vendor-id</key><data>5BQAAA==</data>
     <key>device-id</key><data>M0QAAA==</data>
     <key>class-code</key><data>AIACAA==</data>
     <key>IORegistryEntryID</key><integer>4294968000</integer>
    </dict>
    <dict>
     <key>IOObjectClass</key><string>AppleT8112USBXHCI</string>
     <key>IORegistryEntryName</key><string>usb-drd0</string>
     <key>CFBundleIdentifier</key><string>com.apple.driver.usb.AppleSynopsysUSBXHCI</string>
     <key>IORegistryEntryChildren</key><array>
      <dict>
       <key>IOObjectClass</key><string>IOUSBHostDevice</string>
       <key>IORegistryEntryName</key><string>USB Receiver</string>
       <key>idVendor</key><integer>1133</integer>
       <key>idProduct</key><integer>50475</integer>
       <key>bDeviceClass</key><integer>0</integer>
       <key>kUSBProductString</key><string>USB Receiver</string>
       <key>kUSBVendorString</key><string>Logitech</string>
       <key>locationID</key><integer>16777216</integer>
       <key>IORegistryEntryChildren</key><array>
        <dict>
         <key>IOObjectClass</key><string>IOUSBHostInterface</string>
         <key>IORegistryEntryName</key><string>IOUSBHostInterface@0</string>
         <key>bInterfaceClass</key><integer>3</integer>
         <key>IORegistryEntryChildren</key><array>
          <dict>
           <key>IOObjectClass</key><string>AppleUserUSBHostHIDDevice</string>
           <key>IORegistryEntryName</key><string>AppleUserUSBHostHIDDevice</string>
           <key>CFBundleIdentifier</key><string>com.apple.driverkit.AppleUserHIDDrivers</string>
          </dict>
         </array>
        </dict>
       </array>
      </dict>
     </array>
    </dict>
   </array>
  </dict>
 </array>
</dict></plist>"#;

    fn find<'a>(v: &'a [Device], suffix: &str) -> &'a Device {
        v.iter().find(|d| d.id.ends_with(suffix)).unwrap_or_else(|| panic!("missing {suffix}: {:?}", v.iter().map(|d| &d.id).collect::<Vec<_>>()))
    }

    #[test]
    fn parses_ioreg_tree() {
        let devs = parse_ioreg(FIXTURE.as_bytes()).unwrap();
        let root = &devs[0];
        assert_eq!(root.id, ROOT_ID);
        assert_eq!(root.name, "MacBookPro18,3");
        assert_eq!(root.manufacturer, "Apple Inc.");

        let gpu = find(&devs, "/gfx-asc");
        assert_eq!(gpu.kind, "display");
        assert_eq!(gpu.parent.as_deref(), Some(ROOT_ID));
        assert_eq!(gpu.driver.as_ref().unwrap().module, "com.apple.AGXG14X");
        assert_eq!(gpu.driver.as_ref().unwrap().provider, "Apple");
        assert!(!gpu.hidden);

        let wifi = find(&devs, "/pci14e4,4433");
        assert_eq!(wifi.kind, "net");
        assert_eq!(wifi.hardware_ids[0], "PCI\\VEN_14E4&DEV_4433");
        assert_eq!(wifi.status, Status::Problem, "PCI nub without a driver");

        // The USB device hangs under the root because its XHCI parent is a driver object.
        let rx = find(&devs, "/USB Receiver");
        assert_eq!(rx.manufacturer, "Logitech");
        assert_eq!(rx.hardware_ids[0], "USB\\VID_046D&PID_C52B");
        assert_eq!(rx.location, "USB location 0x01000000");

        let iface = find(&devs, "IOUSBHostInterface@0");
        assert_eq!(iface.kind, "hid");
        assert_eq!(iface.parent.as_deref(), Some(rx.id.as_str()));
        assert_eq!(iface.driver.as_ref().unwrap().name, "AppleUserUSBHostHIDDevice");

        // Driver objects never appear as devices.
        assert!(!devs.iter().any(|d| d.id.contains("AGXAccelerator") && d.id.ends_with("G14X")));
    }

    #[test]
    fn data_helpers() {
        assert_eq!(ascii(b"abc\0\0"), Some("abc".into()));
        assert_eq!(ascii(&[0xff, 0x01]), None);
        assert!(show(&Value::Data(vec![0xff, 0x01])).starts_with("<ff 01"));
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_ioreg(b"not a plist").is_err());
    }
}
