//! The checks shown in the waiting room, before the clock starts, so problems
//! surface while there is still time to fix them.

use deskcheck_protocol::{IntegrityEvent, Platform};
use serde::Serialize;
use tauri::{AppHandle, Runtime};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct Preflight {
    pub displays: u32,
    /// Blocked apps that are running now.
    pub blocked_apps: Vec<String>,
    pub remote_session: bool,
    /// Whether this platform supports full lockdown.
    pub lockdown_supported: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct AppInfo {
    pub version: String,
    pub platform: Platform,
}

pub fn platform() -> Platform {
    Platform {
        os: std::env::consts::OS.to_owned(),
        os_version: deskcheck_lockdown::os_version(),
        arch: std::env::consts::ARCH.to_owned(),
    }
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo { version: env!("CARGO_PKG_VERSION").to_owned(), platform: platform() }
}

#[tauri::command]
pub async fn preflight<R: Runtime>(app: AppHandle<R>, blocked_apps: Option<Vec<String>>) -> Preflight {
    let extra = blocked_apps.unwrap_or_default();
    let displays = app.available_monitors().map(|m| m.len() as u32).unwrap_or(1);
    let running = tauri::async_runtime::spawn_blocking(move || deskcheck_lockdown::running_blocked_apps(&extra))
        .await
        .unwrap_or_default();
    let remote_session =
        deskcheck_lockdown::environment_events().iter().any(|e| matches!(e, IntegrityEvent::RemoteSession));
    Preflight {
        displays,
        blocked_apps: running,
        remote_session,
        lockdown_supported: cfg!(any(windows, target_os = "macos")),
    }
}
