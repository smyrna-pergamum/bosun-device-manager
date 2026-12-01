//! Bosun Device Manager — devices and drivers for Windows, Linux and macOS.

pub mod audit;
pub mod classify;
pub mod ids;
pub mod model;
pub mod platform;

use model::{normalize_tree, Snapshot};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Instant;
use tauri::{AppHandle, Manager};

const ACTIONS: &[&str] = &["device.enable", "device.disable", "devices.rescan"];

fn data_dir(app: &AppHandle) -> PathBuf {
    app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir().join("bosun-device-manager"))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

fn host_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok().map(|s| s.trim().to_string()))
        .or_else(|| {
            std::process::Command::new("hostname").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        })
        .unwrap_or_else(|| "This computer".into())
}

fn os_name() -> String {
    if cfg!(target_os = "linux") {
        if let Ok(t) = std::fs::read_to_string("/etc/os-release") {
            if let Some(l) = t.lines().find(|l| l.starts_with("PRETTY_NAME=")) {
                return l.trim_start_matches("PRETTY_NAME=").trim_matches('"').to_string();
            }
        }
        return "Linux".into();
    }
    if cfg!(target_os = "macos") {
        let v = std::process::Command::new("sw_vers").arg("-productVersion").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        return format!("macOS {v}").trim().to_string();
    }
    format!("Windows ({})", std::env::consts::ARCH)
}

/// Builds a full snapshot of the device tree. Pure collection, no state changes.
pub fn take_snapshot() -> Result<Snapshot, String> {
    let t = Instant::now();
    let c = platform::collect()?;
    let mut devices = c.devices;
    normalize_tree(&mut devices);
    Ok(Snapshot {
        platform: std::env::consts::OS.into(),
        source: c.source.into(),
        host: host_name(),
        os: os_name(),
        collected_at: audit::now_secs(),
        elapsed_ms: t.elapsed().as_millis() as u64,
        elevated: platform::is_elevated(),
        can_modify: platform::CAN_MODIFY,
        warnings: c.warnings,
        devices,
    })
}

#[tauri::command]
async fn app_info(app: AppHandle) -> Result<Value, String> {
    let elevated = blocking(platform::is_elevated).await?;
    Ok(json!({
        "name": "Bosun Device Manager",
        "version": app.package_info().version.to_string(),
        "platform": std::env::consts::OS,
        "elevated": elevated,
        "canModify": platform::CAN_MODIFY,
        "dataDir": data_dir(&app).display().to_string(),
    }))
}

#[tauri::command]
async fn snapshot() -> Result<Snapshot, String> {
    blocking(take_snapshot).await?
}

/// Runs a state-changing action. The UI has already shown a confirmation dialog;
/// the backend still validates the request and records it in the audit log.
#[tauri::command]
async fn action(app: AppHandle, kind: String, id: Option<String>) -> Result<Value, String> {
    if !ACTIONS.contains(&kind.as_str()) {
        return Err(format!("Unknown action {kind}"));
    }
    let id = id.unwrap_or_default();
    if id.len() > 512 || id.contains('\0') || (kind != "devices.rescan" && id.trim().is_empty()) {
        return Err("Invalid device instance ID".into());
    }
    let dir = data_dir(&app);
    let (k, i) = (kind.clone(), id.clone());
    let r = blocking(move || platform::act(&k, &i)).await?;
    let elevated = platform::is_elevated();
    let (ok, message) = match &r {
        Ok(m) => (true, m.clone()),
        Err(e) => (false, e.clone()),
    };
    if let Err(e) = audit::append(&dir, &audit::entry(&kind, &id, ok, &message, elevated)) {
        eprintln!("audit log write failed: {e}");
    }
    r.map(|m| json!({ "ok": true, "message": m }))
}

#[tauri::command]
fn audit_log(app: AppHandle) -> Vec<Value> {
    audit::read(&data_dir(&app), 500)
}

#[tauri::command]
async fn relaunch_elevated(app: AppHandle) -> Result<(), String> {
    blocking(platform::relaunch_elevated).await??;
    app.exit(0);
    Ok(())
}

fn sanitize(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || "-_. ".contains(c) { c } else { '_' }).take(120).collect();
    if s.trim_matches('.').is_empty() { "report.txt".into() } else { s }
}

#[tauri::command]
fn save_report(app: AppHandle, name: String, content: String) -> Result<String, String> {
    let base = app
        .path()
        .document_dir()
        .map(|d| d.join("Bosun Device Manager"))
        .unwrap_or_else(|_| data_dir(&app).join("reports"));
    std::fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    let file = base.join(sanitize(&name));
    std::fs::write(&file, content).map_err(|e| e.to_string())?;
    Ok(file.display().to_string())
}

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![app_info, snapshot, action, audit_log, relaunch_elevated, save_report])
        .run(tauri::generate_context!())
        .expect("error while running Bosun Device Manager");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_blocks_paths() {
        assert_eq!(sanitize("../../evil.html"), ".._.._evil.html");
        assert_eq!(sanitize(r"a\b:c.csv"), "a_b_c.csv");
        assert_eq!(sanitize(".."), "report.txt");
    }

    #[test]
    fn live_snapshot_is_consistent() {
        // Runs on every CI OS: the tree must be non-empty and every parent must exist.
        let s = take_snapshot().expect("snapshot");
        assert!(!s.devices.is_empty());
        let ids: std::collections::HashSet<_> = s.devices.iter().map(|d| d.id.as_str()).collect();
        assert!(s.devices.iter().all(|d| d.parent.as_deref().map_or(true, |p| ids.contains(p))));
    }
}
