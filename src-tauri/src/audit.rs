//! Append-only JSON-lines audit log of every state-changing action.

use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn entry(action: &str, target: &str, ok: bool, message: &str, elevated: bool) -> Value {
    json!({
        "ts": now_secs(),
        "action": action,
        "target": target,
        "ok": ok,
        "message": message,
        "elevated": elevated,
        "user": std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_default(),
    })
}

pub fn append(dir: &Path, line: &Value) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("audit.log"))?;
    writeln!(f, "{line}")
}

/// Newest first.
pub fn read(dir: &Path, limit: usize) -> Vec<Value> {
    let text = std::fs::read_to_string(dir.join("audit.log")).unwrap_or_default();
    let mut v: Vec<Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    v.reverse();
    v.truncate(limit);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_newest_first() {
        let t = tempfile::tempdir().unwrap();
        append(t.path(), &entry("device.disable", r"USB\VID_1", true, "ok", true)).unwrap();
        append(t.path(), &entry("devices.rescan", "", false, "denied", false)).unwrap();
        let v = read(t.path(), 10);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0]["action"], "devices.rescan");
        assert_eq!(v[1]["target"], r"USB\VID_1");
        assert_eq!(read(t.path(), 1).len(), 1);
    }
}
