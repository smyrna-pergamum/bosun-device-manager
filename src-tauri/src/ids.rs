//! Parser for the `pci.ids` / `usb.ids` databases (vendor and product names).
//! The files are read from the system when present (hwdata / pciutils / usbutils);
//! nothing is bundled.

use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Default)]
pub struct IdDb {
    vendors: HashMap<u16, String>,
    devices: HashMap<(u16, u16), String>,
}

fn hex4(s: &str) -> Option<u16> {
    if s.len() == 4 {
        u16::from_str_radix(s, 16).ok()
    } else {
        None
    }
}

impl IdDb {
    /// Parses the text format: `vvvv  Vendor` lines, `\tdddd  Device` lines below them.
    /// Subsystem lines (two tabs) and class sections (`C xx`) are skipped.
    pub fn parse(text: &str) -> Self {
        let mut db = IdDb::default();
        let mut vendor: Option<u16> = None;
        for line in text.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with("\t\t") {
                continue;
            }
            if let Some(rest) = line.strip_prefix('\t') {
                if let (Some(v), Some((id, name))) = (vendor, rest.split_once(char::is_whitespace)) {
                    if let Some(d) = hex4(id) {
                        db.devices.insert((v, d), name.trim().to_string());
                    }
                }
                continue;
            }
            // A new top-level entry: a vendor, or a section we do not use (C, AT, HID, ...).
            vendor = None;
            if let Some((id, name)) = line.split_once(char::is_whitespace) {
                if let Some(v) = hex4(id) {
                    db.vendors.insert(v, name.trim().to_string());
                    vendor = Some(v);
                }
            }
        }
        db
    }

    pub fn load_first(paths: &[&str]) -> Self {
        for p in paths {
            if let Ok(t) = std::fs::read(Path::new(p)) {
                return Self::parse(&String::from_utf8_lossy(&t));
            }
        }
        Self::default()
    }

    pub fn vendor(&self, v: u16) -> Option<&str> {
        self.vendors.get(&v).map(String::as_str)
    }

    pub fn device(&self, v: u16, d: u16) -> Option<&str> {
        self.devices.get(&(v, d)).map(String::as_str)
    }

    pub fn is_empty(&self) -> bool {
        self.vendors.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# comment\n8086  Intel Corporation\n\t1234  Test Device\n\t\t8086 0001  Subsystem\n\t46a6  Alder Lake-P GT2 [Iris Xe Graphics]\n10de  NVIDIA Corporation\n\t2504  GA106 [GeForce RTX 3060]\nC 03  Display controller\n\t00  VGA compatible controller\n";

    #[test]
    fn parses_vendors_and_devices() {
        let db = IdDb::parse(SAMPLE);
        assert_eq!(db.vendor(0x8086), Some("Intel Corporation"));
        assert_eq!(db.device(0x8086, 0x46a6), Some("Alder Lake-P GT2 [Iris Xe Graphics]"));
        assert_eq!(db.device(0x10de, 0x2504), Some("GA106 [GeForce RTX 3060]"));
        // Class section lines must not leak into the last vendor.
        assert_eq!(db.device(0x10de, 0x0000), None);
        assert!(!db.is_empty());
    }

    #[test]
    fn missing_files_give_empty_db() {
        assert!(IdDb::load_first(&["/definitely/not/here.ids"]).is_empty());
    }
}
