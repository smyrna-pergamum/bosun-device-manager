//! Linux backend: walks sysfs (`/sys/devices`) and builds the connection tree from the
//! directory hierarchy itself. Read-only.
//!
//! The parser takes a sysfs root so tests can run against a fixture tree. Fixtures cannot
//! rely on symlinks (they need privileges on Windows), so `subsystem` and `driver` may also
//! be regular files that contain the link target.

use crate::classify::{pci_class, usb_class};
use crate::ids::IdDb;
use crate::model::{clean_list, Device, Driver, Status};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_DEVICES: usize = 8000;
const MAX_DEPTH: usize = 24;

/// Class-only subsystems that would flood the tree with hundreds of entries.
const NOISE: &[&str] = &[
    "memory", "wakeup", "bdi", "workqueue", "msr", "cpuid", "event_source", "machinecheck", "clockevents", "clocksource",
    "scsi_disk", "scsi_device", "bsg", "scsi_generic", "vc", "mem", "tty", "graphics", "dma_heap", "nvme-generic", "hidraw", "edac",
];

pub const ROOT_ID: &str = "/sys/devices";

pub struct Sysfs<'a> {
    root: PathBuf,
    pci: &'a IdDb,
    usb: &'a IdDb,
}

fn read(p: &Path) -> String {
    fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default()
}

/// Final path component of a sysfs link (or of the path written into a fixture file).
fn link_name(p: &Path) -> String {
    if let Ok(t) = fs::read_link(p) {
        return t.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    }
    let s = read(p);
    s.rsplit(['/', '\\']).next().unwrap_or("").to_string()
}

fn parse_uevent(text: &str) -> BTreeMap<String, String> {
    text.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect()
}

fn hex(s: &str) -> Option<u32> {
    u32::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok()
}

fn acpi_name(hid: &str) -> Option<&'static str> {
    Some(match hid {
        "PNP0A03" | "PNP0A08" => "PCI Express Root Complex",
        "PNP0C0A" => "ACPI Battery",
        "PNP0C0C" => "ACPI Power Button",
        "PNP0C0D" => "ACPI Lid",
        "PNP0C0E" => "ACPI Sleep Button",
        "PNP0C09" => "Embedded Controller",
        "PNP0C14" => "WMI Interface",
        "PNP0B00" => "System CMOS / real time clock",
        "PNP0103" => "High Precision Event Timer",
        "PNP0C02" => "Motherboard resources",
        "PNP0C01" => "System board",
        "PNP0303" => "PS/2 keyboard",
        "PNP0F13" => "PS/2 mouse",
        "PNP0200" => "DMA controller",
        "PNP0000" => "Programmable interrupt controller",
        "PNP0100" => "System timer",
        "PNP0800" => "System speaker",
        "ACPI0003" => "AC Adapter",
        "ACPI0007" | "LNXCPU" => "Processor",
        "ACPI000E" => "Time and alarm device",
        "LNXSYSTM" => "ACPI x64-based PC",
        "LNXSYBUS" => "ACPI system bus",
        "LNXPWRBN" => "ACPI Power Button",
        "LNXTHERM" => "ACPI Thermal Zone",
        "LNXVIDEO" => "ACPI Video",
        "MSFT0101" => "Trusted Platform Module 2.0",
        _ => return None,
    })
}

impl<'a> Sysfs<'a> {
    pub fn new(root: impl Into<PathBuf>, pci: &'a IdDb, usb: &'a IdDb) -> Self {
        Self { root: root.into(), pci, usb }
    }

    fn computer(&self) -> Device {
        let dmi = self.root.join("class/dmi/id");
        let vendor = read(&dmi.join("sys_vendor"));
        let product = read(&dmi.join("product_name"));
        let name = match (vendor.is_empty(), product.is_empty()) {
            (false, false) => format!("{vendor} {product}"),
            (true, false) => product.clone(),
            _ => "This computer".to_string(),
        };
        let mut props = vec![];
        for k in ["sys_vendor", "product_name", "product_version", "board_vendor", "board_name", "bios_vendor", "bios_version", "bios_date"] {
            let v = read(&dmi.join(k));
            if !v.is_empty() {
                props.push((format!("DMI {k}"), v));
            }
        }
        Device {
            id: ROOT_ID.into(),
            name,
            description: "Computer".into(),
            class: "Computer".into(),
            kind: "computer".into(),
            manufacturer: vendor,
            bus: "root".into(),
            present: true,
            props,
            ..Default::default()
        }
    }

    /// Walks the tree and returns every device, the synthetic computer node first.
    pub fn collect(&self) -> Vec<Device> {
        let mut out = vec![self.computer()];
        let top = self.root.join("devices");
        self.walk(&top, ROOT_ID, 0, &mut out);
        out
    }

    fn walk(&self, dir: &Path, parent: &str, depth: usize, out: &mut Vec<Device>) {
        if depth > MAX_DEPTH || out.len() >= MAX_DEVICES {
            return;
        }
        let Ok(rd) = fs::read_dir(dir) else { return };
        let mut entries: Vec<PathBuf> = rd
            .flatten()
            .filter(|e| e.file_type().map(|t| t.is_dir() && !t.is_symlink()).unwrap_or(false))
            .map(|e| e.path())
            .collect();
        entries.sort();
        for p in entries {
            let name = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if matches!(name.as_str(), "power" | "driver" | "subsystem" | "firmware_node" | "of_node" | "iommu" | "msi_irqs" | "holders" | "slaves" | "queue" | "mq" | "trace") {
                continue;
            }
            let mut next_parent = parent.to_string();
            if p.join("uevent").is_file() {
                if let Some(d) = self.device(&p, parent) {
                    next_parent = d.id.clone();
                    out.push(d);
                    if out.len() >= MAX_DEVICES {
                        return;
                    }
                } else {
                    // Filtered (noise) devices hide their whole subtree.
                    continue;
                }
            }
            self.walk(&p, &next_parent, depth + 1, out);
        }
    }

    fn rel_id(&self, p: &Path) -> String {
        let rel = p.strip_prefix(&self.root).unwrap_or(p);
        let mut s = String::from("/sys");
        for c in rel.components() {
            s.push('/');
            s.push_str(&c.as_os_str().to_string_lossy());
        }
        s
    }

    fn device(&self, p: &Path, parent: &str) -> Option<Device> {
        let dir_name = p.file_name()?.to_string_lossy().into_owned();
        let uevent = parse_uevent(&fs::read_to_string(p.join("uevent")).unwrap_or_default());
        let subsystem = {
            let s = link_name(&p.join("subsystem"));
            if s.is_empty() { uevent.get("SUBSYSTEM").cloned().unwrap_or_default() } else { s }
        };
        if NOISE.contains(&subsystem.as_str()) {
            return None;
        }
        let driver_name = {
            let d = link_name(&p.join("driver"));
            if d.is_empty() { uevent.get("DRIVER").cloned().unwrap_or_default() } else { d }
        };
        let id = self.rel_id(p);
        let virt = id.starts_with("/sys/devices/virtual");
        let devtype = uevent.get("DEVTYPE").cloned().unwrap_or_default();

        let mut d = Device {
            id,
            parent: Some(parent.to_string()),
            name: dir_name.clone(),
            bus: subsystem.clone(),
            location: dir_name.clone(),
            present: true,
            hidden: virt,
            ..Default::default()
        };
        let (mut class, mut kind) = ("System devices".to_string(), "system".to_string());

        match subsystem.as_str() {
            "pci" => {
                let v = hex(&read(&p.join("vendor"))).unwrap_or(0) as u16;
                let dv = hex(&read(&p.join("device"))).unwrap_or(0) as u16;
                let cc = hex(&read(&p.join("class"))).or_else(|| uevent.get("PCI_CLASS").and_then(|c| hex(c))).unwrap_or(0);
                let (c, k) = pci_class(cc);
                (class, kind) = (c.into(), k.into());
                d.manufacturer = self.pci.vendor(v).unwrap_or_default().to_string();
                d.name = self.pci.device(v, dv).map(str::to_string).unwrap_or_else(|| format!("PCI device {v:04x}:{dv:04x}"));
                d.description = format!("PCI class {cc:06x}");
                d.hardware_ids.push(format!("PCI\\VEN_{v:04X}&DEV_{dv:04X}"));
                if let Some(s) = uevent.get("PCI_SUBSYS_ID") {
                    d.hardware_ids.push(format!("PCI\\VEN_{v:04X}&DEV_{dv:04X}&SUBSYS_{}", s.replace(':', "").to_uppercase()));
                }
                d.compatible_ids.push(format!("PCI\\CC_{cc:06X}"));
            }
            "usb" if devtype == "usb_device" || p.join("idVendor").is_file() => {
                let v = hex(&read(&p.join("idVendor"))).unwrap_or(0) as u16;
                let pr = hex(&read(&p.join("idProduct"))).unwrap_or(0) as u16;
                let cls = hex(&read(&p.join("bDeviceClass"))).unwrap_or(0) as u8;
                let product = read(&p.join("product"));
                let manu = read(&p.join("manufacturer"));
                d.name = if !product.is_empty() {
                    product
                } else {
                    self.usb.device(v, pr).map(str::to_string).unwrap_or_else(|| format!("USB device {v:04x}:{pr:04x}"))
                };
                d.manufacturer = if manu.is_empty() { self.usb.vendor(v).unwrap_or_default().to_string() } else { manu };
                let (c, k) = if cls == 0 || cls == 0xef { ("Universal Serial Bus devices", "usb") } else { usb_class(cls) };
                (class, kind) = (c.into(), k.into());
                if cls == 9 {
                    d.name = if d.name.contains("Hub") || d.name.contains("hub") { d.name } else { format!("{} (USB hub)", d.name) };
                }
                d.hardware_ids.push(format!("USB\\VID_{v:04X}&PID_{pr:04X}"));
                let speed = read(&p.join("speed"));
                if !speed.is_empty() {
                    d.description = format!("USB {speed} Mbit/s");
                }
            }
            "usb" => {
                let cls = hex(&read(&p.join("bInterfaceClass"))).unwrap_or(0) as u8;
                let (c, k) = usb_class(cls);
                (class, kind) = (c.into(), k.into());
                let iface = read(&p.join("interface"));
                d.name = if iface.is_empty() { format!("USB interface {dir_name}") } else { iface };
                d.description = format!("USB interface class {cls:02x}");
                if let Some(m) = uevent.get("INTERFACE") {
                    d.compatible_ids.push(format!("USB\\Class_{}", m.replace('/', "&")));
                }
            }
            "acpi" => {
                let hid = read(&p.join("hid"));
                let hid = if hid.is_empty() { dir_name.split(':').next().unwrap_or("").to_string() } else { hid };
                d.name = acpi_name(&hid).map(str::to_string).unwrap_or_else(|| format!("ACPI device {hid}"));
                d.bus = "ACPI".into();
                d.hardware_ids.push(format!("ACPI\\{hid}"));
                let path = read(&p.join("path"));
                if !path.is_empty() {
                    d.location = path;
                }
                // `status` is the _STA value; bit 0 = present.
                if let Some(sta) = hex(&read(&p.join("status"))).or_else(|| read(&p.join("status")).parse().ok()) {
                    if sta & 1 == 0 {
                        d.present = false;
                        d.hidden = true;
                    }
                }
                if hid.starts_with("LNXCPU") || hid == "ACPI0007" {
                    (class, kind) = ("Processors".into(), "cpu".into());
                } else if hid == "PNP0C0A" {
                    (class, kind) = ("Batteries".into(), "battery".into());
                } else if hid == "MSFT0101" {
                    (class, kind) = ("Security devices".into(), "security".into());
                }
            }
            "net" => {
                (class, kind) = ("Network adapters".into(), "net".into());
                d.description = format!("Network interface {dir_name}");
                let mac = read(&p.join("address"));
                if !mac.is_empty() {
                    d.props.push(("MAC address".into(), mac));
                }
                let op = read(&p.join("operstate"));
                if !op.is_empty() {
                    d.props.push(("Link state".into(), op));
                }
            }
            "block" => {
                let sectors: u64 = read(&p.join("size")).parse().unwrap_or(0);
                let model = read(&p.join("device/model"));
                if devtype == "partition" {
                    (class, kind) = ("Storage volumes".into(), "disk".into());
                } else {
                    (class, kind) = ("Disk drives".into(), "disk".into());
                    if !model.is_empty() {
                        d.name = format!("{model} ({dir_name})");
                    }
                }
                if sectors > 0 {
                    d.description = format!("{:.1} GB", sectors as f64 * 512.0 / 1e9);
                }
            }
            "nvme" => {
                (class, kind) = ("Storage controllers".into(), "storage".into());
                let model = read(&p.join("model"));
                if !model.is_empty() {
                    d.name = format!("{model} ({dir_name})");
                }
            }
            "input" => {
                (class, kind) = ("Human Interface Devices".into(), "hid".into());
                let n = read(&p.join("name"));
                if !n.is_empty() {
                    d.name = n;
                }
                let l = d.name.to_lowercase();
                if l.contains("mouse") || l.contains("touchpad") {
                    (class, kind) = ("Mice and other pointing devices".into(), "mouse".into());
                } else if l.contains("keyboard") {
                    (class, kind) = ("Keyboards".into(), "keyboard".into());
                }
            }
            "hid" => {
                (class, kind) = ("Human Interface Devices".into(), "hid".into());
                if let Some(n) = uevent.get("HID_NAME") {
                    d.name = n.clone();
                }
            }
            "sound" => {
                (class, kind) = ("Sound, video and game controllers".into(), "audio".into());
                let id = read(&p.join("id"));
                if !id.is_empty() {
                    d.name = format!("{id} ({dir_name})");
                }
            }
            "drm" => {
                if dir_name.contains('-') {
                    (class, kind) = ("Monitors".into(), "monitor".into());
                    let st = read(&p.join("status"));
                    if st == "disconnected" {
                        d.present = false;
                        d.hidden = true;
                    }
                } else {
                    (class, kind) = ("Display adapters".into(), "display".into());
                }
            }
            "power_supply" => (class, kind) = ("Batteries".into(), "battery".into()),
            "bluetooth" => (class, kind) = ("Bluetooth".into(), "bluetooth".into()),
            "hwmon" | "thermal" => {
                (class, kind) = ("Sensors".into(), "sensor".into());
                let n = read(&p.join("name"));
                if !n.is_empty() {
                    d.name = format!("{n} ({dir_name})");
                }
            }
            "cpu" => (class, kind) = ("Processors".into(), "cpu".into()),
            "video4linux" | "media" => {
                (class, kind) = ("Cameras".into(), "camera".into());
                let n = read(&p.join("name"));
                if !n.is_empty() {
                    d.name = n;
                }
            }
            "tpm" | "tpmrm" => (class, kind) = ("Security devices".into(), "security".into()),
            "printer" | "usbmisc" => (class, kind) = ("Print queues".into(), "printer".into()),
            "platform" | "" => {}
            other => {
                let mut c = other.replace('_', " ");
                if let Some(f) = c.get(0..1) {
                    c = f.to_uppercase() + &c[1..];
                }
                class = c;
            }
        }
        if virt && class == "System devices" {
            (class, kind) = ("Software devices".into(), "software".into());
        }
        d.class = class;
        d.kind = kind;

        if let Some(m) = uevent.get("MODALIAS") {
            d.hardware_ids.push(m.clone());
        }
        d.hardware_ids = clean_list(d.hardware_ids);

        if !driver_name.is_empty() {
            let module = {
                let m = link_name(&p.join("driver/module"));
                if m.is_empty() { driver_name.clone() } else { m }
            };
            let version = read(&self.root.join("module").join(&module).join("version"));
            let srcver = read(&self.root.join("module").join(&module).join("srcversion"));
            let intree = self.root.join("module").join(&module).join("intree").exists() || read(&self.root.join("module").join(&module).join("taint")).is_empty();
            d.driver = Some(Driver {
                name: driver_name.clone(),
                provider: if intree { "Linux kernel".into() } else { "Out-of-tree module".into() },
                version: if version.is_empty() { srcver } else { version },
                module,
                service: driver_name.clone(),
                ..Default::default()
            });
        } else if subsystem == "pci" || (subsystem == "usb" && devtype == "usb_interface") {
            d.status = Status::Problem;
            d.problem_text = "No driver is bound to this device.".into();
            d.problem_remedy = "Load or install a kernel module that matches the device's modalias (see Hardware IDs).".into();
        }
        if !d.present && d.status == Status::Ok {
            d.status = Status::NotPresent;
        }

        let mut props: Vec<(String, String)> = vec![("Sysfs path".into(), d.id.clone()), ("Subsystem".into(), subsystem.clone())];
        if !driver_name.is_empty() {
            props.push(("Driver".into(), driver_name));
        }
        props.extend(uevent.into_iter().map(|(k, v)| (format!("uevent {k}"), v)));
        props.append(&mut d.props);
        d.props = props;
        Some(d)
    }
}

/// Collects the live system (only meaningful on Linux).
pub fn collect_live() -> (Vec<Device>, Vec<String>) {
    let pci = IdDb::load_first(&["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids", "/usr/share/pci.ids"]);
    let usb = IdDb::load_first(&["/usr/share/hwdata/usb.ids", "/usr/share/misc/usb.ids", "/usr/share/usb.ids", "/var/lib/usbutils/usb.ids"]);
    let mut warnings = vec![];
    if pci.is_empty() {
        warnings.push("pci.ids not found: PCI devices are shown by vendor:device ID. Install the hwdata or pciutils package for names.".to_string());
    }
    let devs = Sysfs::new("/sys", &pci, &usb).collect();
    (devs, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{create_dir_all, write};

    /// Windows forbids ':' in file names; fixtures there use '_' instead (Linux CI keeps ':').
    fn n(s: &str) -> String {
        if cfg!(windows) { s.replace(':', "_") } else { s.to_string() }
    }

    fn put(root: &Path, rel: &str, content: &str) {
        let p = root.join(n(rel));
        create_dir_all(p.parent().unwrap()).unwrap();
        write(p, content).unwrap();
    }

    /// A small but realistic sysfs: PCI root → GPU (driver i915), xHCI → USB hub → mouse
    /// (+ interface bound to usbhid), a PCI device with no driver, an ACPI node that is
    /// absent, a virtual network device and a noisy memory block.
    fn fixture() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        put(r, "class/dmi/id/sys_vendor", "LENOVO\n");
        put(r, "class/dmi/id/product_name", "ThinkPad X1\n");
        put(r, "devices/pci0000:00/uevent", "");
        let gpu = "devices/pci0000:00/0000:00:02.0";
        put(r, &format!("{gpu}/uevent"), "DRIVER=i915\nPCI_CLASS=30000\nPCI_ID=8086:46A6\nPCI_SUBSYS_ID=17AA:22E4\nMODALIAS=pci:v00008086d000046A6sv000017AAsd000022E4bc03sc00i00\n");
        put(r, &format!("{gpu}/subsystem"), "../../../bus/pci\n");
        put(r, &format!("{gpu}/driver"), "../../../bus/pci/drivers/i915\n");
        put(r, &format!("{gpu}/vendor"), "0x8086\n");
        put(r, &format!("{gpu}/device"), "0x46a6\n");
        put(r, &format!("{gpu}/class"), "0x030000\n");
        put(r, &format!("{gpu}/power/uevent"), "");
        let x = "devices/pci0000:00/0000:00:14.0";
        put(r, &format!("{x}/uevent"), "DRIVER=xhci_hcd\nPCI_CLASS=C0330\n");
        put(r, &format!("{x}/subsystem"), "/sys/bus/pci");
        put(r, &format!("{x}/driver"), "/sys/bus/pci/drivers/xhci_hcd");
        put(r, &format!("{x}/vendor"), "0x8086");
        put(r, &format!("{x}/device"), "0x51ed");
        put(r, &format!("{x}/class"), "0x0c0330");
        let hub = format!("{x}/usb1");
        put(r, &format!("{hub}/uevent"), "DEVTYPE=usb_device\nDRIVER=usb\n");
        put(r, &format!("{hub}/subsystem"), "/sys/bus/usb");
        put(r, &format!("{hub}/driver"), "/sys/bus/usb/drivers/usb");
        put(r, &format!("{hub}/idVendor"), "1d6b");
        put(r, &format!("{hub}/idProduct"), "0002");
        put(r, &format!("{hub}/bDeviceClass"), "09");
        put(r, &format!("{hub}/product"), "xHCI Host Controller");
        let m = format!("{hub}/1-2");
        put(r, &format!("{m}/uevent"), "DEVTYPE=usb_device\nDRIVER=usb\nPRODUCT=46d/c077/7200\n");
        put(r, &format!("{m}/subsystem"), "/sys/bus/usb");
        put(r, &format!("{m}/idVendor"), "046d");
        put(r, &format!("{m}/idProduct"), "c077");
        put(r, &format!("{m}/bDeviceClass"), "00");
        put(r, &format!("{m}/product"), "USB Optical Mouse");
        put(r, &format!("{m}/manufacturer"), "Logitech");
        put(r, &format!("{m}/speed"), "1.5");
        let i = format!("{m}/1-2:1.0");
        put(r, &format!("{i}/uevent"), "DEVTYPE=usb_interface\nDRIVER=usbhid\nINTERFACE=3/1/2\n");
        put(r, &format!("{i}/subsystem"), "/sys/bus/usb");
        put(r, &format!("{i}/driver"), "/sys/bus/usb/drivers/usbhid");
        put(r, &format!("{i}/bInterfaceClass"), "03");
        let nd = "devices/pci0000:00/0000:00:1f.4";
        put(r, &format!("{nd}/uevent"), "PCI_CLASS=C0500\n");
        put(r, &format!("{nd}/subsystem"), "/sys/bus/pci");
        put(r, &format!("{nd}/vendor"), "0x8086");
        put(r, &format!("{nd}/device"), "0x51a3");
        put(r, &format!("{nd}/class"), "0x0c0500");
        put(r, "devices/LNXSYSTM:00/uevent", "MODALIAS=acpi:LNXSYSTM:\n");
        put(r, "devices/LNXSYSTM:00/subsystem", "/sys/bus/acpi");
        put(r, "devices/LNXSYSTM:00/hid", "LNXSYSTM");
        put(r, "devices/LNXSYSTM:00/PNP0C0A:00/uevent", "");
        put(r, "devices/LNXSYSTM:00/PNP0C0A:00/subsystem", "/sys/bus/acpi");
        put(r, "devices/LNXSYSTM:00/PNP0C0A:00/hid", "PNP0C0A");
        put(r, "devices/LNXSYSTM:00/PNP0C0A:00/status", "0");
        put(r, "devices/virtual/net/lo/uevent", "INTERFACE=lo\nIFINDEX=1\n");
        put(r, "devices/virtual/net/lo/subsystem", "/sys/class/net");
        put(r, "devices/virtual/net/lo/address", "00:00:00:00:00:00");
        put(r, "devices/system/memory/memory0/uevent", "");
        put(r, "devices/system/memory/memory0/subsystem", "/sys/bus/memory");
        put(r, "module/i915/srcversion", "ABC123");
        t
    }

    fn by_id<'b>(v: &'b [Device], suffix: &str) -> &'b Device {
        let suffix = n(suffix);
        v.iter().find(|d| d.id.ends_with(&suffix)).unwrap_or_else(|| panic!("missing {suffix}"))
    }

    #[test]
    fn builds_connection_tree_with_names_and_drivers() {
        let t = fixture();
        let pci = IdDb::parse("8086  Intel Corporation\n\t46a6  Alder Lake-P GT2 [Iris Xe Graphics]\n");
        let usb = IdDb::default();
        let devs = Sysfs::new(t.path(), &pci, &usb).collect();

        let root = &devs[0];
        assert_eq!(root.id, ROOT_ID);
        assert_eq!(root.name, "LENOVO ThinkPad X1");

        let gpu = by_id(&devs, "0000:00:02.0");
        assert_eq!(gpu.name, "Alder Lake-P GT2 [Iris Xe Graphics]");
        assert_eq!(gpu.manufacturer, "Intel Corporation");
        assert_eq!(gpu.class, "Display adapters");
        assert_eq!(gpu.kind, "display");
        assert_eq!(gpu.parent.as_deref(), Some(n("/sys/devices/pci0000:00").as_str()));
        let drv = gpu.driver.as_ref().unwrap();
        assert_eq!(drv.name, "i915");
        assert_eq!(drv.version, "ABC123");
        assert!(gpu.hardware_ids.contains(&"PCI\\VEN_8086&DEV_46A6".to_string()));
        assert!(gpu.hardware_ids.iter().any(|h| h.contains("SUBSYS_17AA22E4")));
        assert_eq!(gpu.status, Status::Ok);

        let mouse = by_id(&devs, "/1-2");
        assert_eq!(mouse.name, "USB Optical Mouse");
        assert_eq!(mouse.manufacturer, "Logitech");
        assert!(mouse.parent.as_deref().unwrap().ends_with("/usb1"));
        assert_eq!(mouse.hardware_ids[0], "USB\\VID_046D&PID_C077");

        let iface = by_id(&devs, "1-2:1.0");
        assert_eq!(iface.kind, "hid");
        assert_eq!(iface.driver.as_ref().unwrap().name, "usbhid");

        let hub = by_id(&devs, "/usb1");
        assert_eq!(hub.class, "Universal Serial Bus controllers");
    }

    #[test]
    fn flags_problems_hidden_and_filters_noise() {
        let t = fixture();
        let (pci, usb) = (IdDb::default(), IdDb::default());
        let devs = Sysfs::new(t.path(), &pci, &usb).collect();

        let nodrv = by_id(&devs, "0000:00:1f.4");
        assert_eq!(nodrv.status, Status::Problem);
        assert_eq!(nodrv.name, "PCI device 8086:51a3");

        let bat = by_id(&devs, "PNP0C0A:00");
        assert_eq!(bat.class, "Batteries");
        assert!(!bat.present && bat.hidden);
        assert_eq!(bat.status, Status::NotPresent);

        let lo = by_id(&devs, "virtual/net/lo");
        assert!(lo.hidden);
        assert_eq!(lo.kind, "net");

        assert!(!devs.iter().any(|d| d.id.contains("memory0")), "memory blocks are noise");
        assert!(!devs.iter().any(|d| d.id.ends_with("/power")), "power dirs are not devices");
    }

    #[test]
    fn uevent_parsing() {
        let m = parse_uevent("A=1\nB = two\nbad line\n");
        assert_eq!(m["A"], "1");
        assert_eq!(m["B"], "two");
        assert_eq!(m.len(), 2);
    }
}
