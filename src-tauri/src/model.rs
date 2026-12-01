//! Platform-neutral device model shared by every backend and the UI.

use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// Overall state of one device, as shown by the status column and the tree icons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    #[default]
    Ok,
    /// The device reports a problem (a Windows CM_PROB_* code, or a missing driver elsewhere).
    Problem,
    /// Disabled by the user or by policy.
    Disabled,
    /// Known to the OS but not currently connected ("ghost" / phantom device).
    NotPresent,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Driver {
    pub name: String,
    pub provider: String,
    pub version: String,
    pub date: String,
    pub inf: String,
    pub service: String,
    /// Kernel module / kext bundle id / driver path, when the platform reports one.
    pub module: String,
}

impl Driver {
    pub fn is_empty(&self) -> bool {
        self.name.is_empty() && self.service.is_empty() && self.module.is_empty() && self.inf.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    /// Stable identifier: Windows device instance ID, sysfs path or IOKit registry path.
    pub id: String,
    /// Parent device `id` in the connection tree (`None` for the root).
    pub parent: Option<String>,
    pub name: String,
    pub description: String,
    /// Human readable device class ("Display adapters", "USB controllers", ...).
    pub class: String,
    /// Short icon key used by the UI ("display", "usb", "net", ...).
    pub kind: String,
    pub manufacturer: String,
    /// Bus / enumerator: PCI, USB, ACPI, HID, ROOT, SWD, platform, ...
    pub bus: String,
    pub location: String,
    pub hardware_ids: Vec<String>,
    pub compatible_ids: Vec<String>,
    pub driver: Option<Driver>,
    pub status: Status,
    pub problem_code: Option<u32>,
    pub problem_text: String,
    /// Suggested fix shown next to the problem text.
    pub problem_remedy: String,
    pub present: bool,
    /// Devices Windows hides by default (non-present, NoDisplayClass, DN_NO_SHOW_IN_DM),
    /// Linux virtual devices, or IOKit nubs without a matched driver.
    pub hidden: bool,
    /// Every raw property collected, for the "Details" tab.
    pub props: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub platform: String,
    pub source: String,
    pub host: String,
    pub os: String,
    pub collected_at: u64,
    pub elapsed_ms: u64,
    pub elevated: bool,
    /// True when enable / disable / rescan is supported on this platform.
    pub can_modify: bool,
    pub warnings: Vec<String>,
    pub devices: Vec<Device>,
}

/// Turns a raw multi-string into a clean vector (drops empties and duplicates, keeps order).
pub fn clean_list<I: IntoIterator<Item = String>>(items: I) -> Vec<String> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && seen.insert(s.clone()))
        .collect()
}

/// Repairs the tree so the UI can always render it: parents that do not exist are
/// dropped (the device becomes a root child) and parent cycles are broken.
pub fn normalize_tree(devices: &mut [Device]) {
    let ids: HashSet<String> = devices.iter().map(|d| d.id.clone()).collect();
    for d in devices.iter_mut() {
        if let Some(p) = &d.parent {
            if !ids.contains(p) || *p == d.id {
                d.parent = None;
            }
        }
    }
    let parent_of: HashMap<String, Option<String>> = devices.iter().map(|d| (d.id.clone(), d.parent.clone())).collect();
    for d in devices.iter_mut() {
        let mut seen = HashSet::new();
        seen.insert(d.id.clone());
        let mut cur = d.parent.clone();
        while let Some(p) = cur {
            if !seen.insert(p.clone()) {
                d.parent = None;
                break;
            }
            cur = parent_of.get(&p).cloned().flatten();
        }
    }
}

/// Formats Unix seconds as `YYYY-MM-DD` (UTC), without pulling in a date crate.
pub fn ymd(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    // Howard Hinnant's civil-from-days algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Number of devices per status, for the overview tiles and tests.
pub fn count_by_status(devices: &[Device]) -> HashMap<Status, usize> {
    let mut m = HashMap::new();
    for d in devices {
        *m.entry(d.status).or_insert(0) += 1;
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(id: &str, parent: Option<&str>) -> Device {
        Device { id: id.into(), parent: parent.map(Into::into), ..Default::default() }
    }

    #[test]
    fn clean_list_trims_and_dedupes() {
        let v = clean_list(vec![" A ".into(), "".into(), "B".into(), "A".into()]);
        assert_eq!(v, vec!["A", "B"]);
    }

    #[test]
    fn normalize_drops_missing_parents_and_cycles() {
        let mut d = vec![dev("root", None), dev("a", Some("root")), dev("b", Some("ghost")), dev("x", Some("y")), dev("y", Some("x")), dev("s", Some("s"))];
        normalize_tree(&mut d);
        assert_eq!(d[1].parent.as_deref(), Some("root"));
        assert_eq!(d[2].parent, None);
        // One side of the x <-> y cycle is cut so the walk terminates.
        assert!(d[3].parent.is_none() || d[4].parent.is_none());
        assert_eq!(d[5].parent, None);
    }

    #[test]
    fn status_counts() {
        let mut a = dev("a", None);
        a.status = Status::Problem;
        let b = dev("b", None);
        let m = count_by_status(&[a, b]);
        assert_eq!(m[&Status::Problem], 1);
        assert_eq!(m[&Status::Ok], 1);
    }

    #[test]
    fn ymd_formats_dates() {
        assert_eq!(ymd(0), "1970-01-01");
        assert_eq!(ymd(1_704_067_200), "2024-01-01");
        assert_eq!(ymd(951_782_400), "2000-02-29");
    }

    #[test]
    fn status_serializes_camel_case() {
        assert_eq!(serde_json::to_string(&Status::NotPresent).unwrap(), "\"notPresent\"");
    }
}
