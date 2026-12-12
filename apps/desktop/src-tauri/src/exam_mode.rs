//! Entering and leaving exam mode: monitoring, lockdown and the window.
//!
//! "Monitoring" (focus tracking, display and process checks) runs for every
//! exam, including practice. "Locked" additionally engages OS lockdown and
//! makes the window fullscreen and impossible to close.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use deskcheck_lockdown::{EventSink, Lockdown, LockdownReport, NativeWindow};
use deskcheck_protocol::IntegrityEvent;
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};
use ts_rs::TS;

pub struct ExamMode {
    lockdown: Lockdown,
    sink: EventSink,
    monitoring: Arc<AtomicBool>,
    locked: AtomicBool,
    window: Mutex<NativeWindow>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LockdownStatus {
    pub locked: bool,
    /// Short label for the status bar.
    pub label: String,
    pub active: Vec<String>,
    pub degraded: Vec<String>,
}

impl ExamMode {
    pub fn new(sink: EventSink) -> Self {
        Self {
            lockdown: Lockdown::new(sink.clone()),
            sink,
            monitoring: Arc::new(AtomicBool::new(false)),
            locked: AtomicBool::new(false),
            window: Mutex::new(NativeWindow::Unsupported),
        }
    }

    pub fn is_locked(&self) -> bool {
        self.locked.load(Ordering::Acquire)
    }

    pub fn is_monitoring(&self) -> bool {
        self.monitoring.load(Ordering::Acquire)
    }

    pub fn focus_changed(&self, focused: bool) {
        if self.is_monitoring() {
            self.lockdown.focus_changed(focused);
        }
    }

    fn start_watchers<R: Runtime>(&self, app: &AppHandle<R>, extra_blocked: Vec<String>) {
        let monitoring = Arc::clone(&self.monitoring);
        let sink = self.sink.clone();
        let app = app.clone();
        thread::Builder::new()
            .name("deskcheck-watchers".into())
            .spawn(move || {
                let mut displays = app.available_monitors().map(|m| m.len()).unwrap_or(1);
                let mut reported_apps = HashSet::new();
                let mut tick = 0u32;
                while monitoring.load(Ordering::Acquire) {
                    // Displays every 2 s, processes and environment every 20 s.
                    if let Ok(now) = app.available_monitors().map(|m| m.len())
                        && now != displays {
                            displays = now;
                            sink(IntegrityEvent::DisplaysChanged { count: now as u32 });
                        }
                    if tick.is_multiple_of(10) {
                        for name in deskcheck_lockdown::running_blocked_apps(&extra_blocked) {
                            if reported_apps.insert(deskcheck_integrity::normalize_app_name(&name)) {
                                sink(IntegrityEvent::ProcessDetected { name });
                            }
                        }
                        if tick == 0 {
                            for event in deskcheck_lockdown::environment_events() {
                                sink(event);
                            }
                        }
                    }
                    tick = tick.wrapping_add(1);
                    thread::sleep(Duration::from_secs(2));
                }
            })
            .expect("spawn watchers");
    }
}

fn native_window<R: Runtime>(window: &WebviewWindow<R>) -> NativeWindow {
    #[cfg(windows)]
    {
        window.hwnd().map(|h| NativeWindow::Win32(h.0 as isize)).unwrap_or(NativeWindow::Unsupported)
    }
    #[cfg(target_os = "macos")]
    {
        window.ns_window().map(|p| NativeWindow::AppKit(p as usize)).unwrap_or(NativeWindow::Unsupported)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = window;
        NativeWindow::Unsupported
    }
}

fn set_window_locked<R: Runtime>(window: &WebviewWindow<R>, locked: bool) -> tauri::Result<()> {
    window.set_always_on_top(locked)?;
    window.set_resizable(!locked)?;
    window.set_minimizable(!locked)?;
    window.set_closable(!locked)?;
    #[cfg(target_os = "macos")]
    window.set_simple_fullscreen(locked)?;
    #[cfg(not(target_os = "macos"))]
    window.set_fullscreen(locked)?;
    if locked {
        window.set_focus()?;
    }
    Ok(())
}

/// Run `f` on the main thread and wait for its result. AppKit requires this
/// for everything lockdown does on macOS.
async fn on_main_thread<R: Runtime, T: Send + 'static>(
    app: &AppHandle<R>,
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    app.run_on_main_thread(move || {
        let _ = tx.send(f());
    })
    .map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || rx.recv())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

fn status_from(report: &LockdownReport, locked: bool) -> LockdownStatus {
    let label = if !locked {
        "Not locked".to_owned()
    } else if report.is_complete() {
        "Lockdown active".to_owned()
    } else {
        "Lockdown limited".to_owned()
    };
    LockdownStatus {
        locked,
        label,
        active: report.active.iter().map(|s| s.to_string()).collect(),
        degraded: report.degraded.clone(),
    }
}

/// Start an exam: begin monitoring and, if `lock` is set, lock the computer.
#[tauri::command]
pub async fn exam_begin<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    lock: bool,
    blocked_apps: Option<Vec<String>>,
) -> Result<LockdownStatus, String> {
    // Development builds can skip locking so the app can be debugged.
    // Release builds don't contain this check.
    #[cfg(debug_assertions)]
    let lock = lock && std::env::var_os("DESKCHECK_DEV_NO_LOCK").is_none();
    let mode = app.state::<ExamMode>();
    if mode.monitoring.swap(true, Ordering::AcqRel) {
        return Err("An exam is already in progress".into());
    }
    mode.start_watchers(&app, blocked_apps.unwrap_or_default());

    if !lock {
        return Ok(status_from(&LockdownReport::default(), false));
    }

    set_window_locked(&window, true).map_err(|e| e.to_string())?;
    let native = native_window(&window);
    *mode.window.lock().expect("window lock") = native;

    let app2 = app.clone();
    let report = on_main_thread(&app, move || app2.state::<ExamMode>().lockdown.engage(native)).await?;
    mode.locked.store(true, Ordering::Release);
    tracing::info!(active = ?report.active, degraded = ?report.degraded, "lockdown engaged");
    Ok(status_from(&report, true))
}

/// Leave exam mode (after submitting, or when the instructor ends the exam).
#[tauri::command]
pub async fn exam_end<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> Result<(), String> {
    let mode = app.state::<ExamMode>();
    mode.monitoring.store(false, Ordering::Release);
    if mode.locked.swap(false, Ordering::AcqRel) {
        let native = *mode.window.lock().expect("window lock");
        let app2 = app.clone();
        on_main_thread(&app, move || app2.state::<ExamMode>().lockdown.release(native)).await?;
        set_window_locked(&window, false).map_err(|e| e.to_string())?;
        tracing::info!("lockdown released");
    }
    Ok(())
}
