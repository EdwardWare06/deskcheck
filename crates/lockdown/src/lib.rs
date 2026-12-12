//! Exam lockdown and integrity signals.
//!
//! Three layers, in this order of preference:
//!
//! 1. **Prevent**: keep the student in the exam (kiosk presentation on macOS,
//!    swallowed system shortcuts on Windows, screen-capture exclusion, a clean
//!    clipboard). Linux has only the window manager's fullscreen; see
//!    `linux.rs` for what X11 and Wayland allow.
//! 2. **Detect**: when prevention is incomplete, notice what happened (focus
//!    left the exam, input while away, a second display, a blocked app).
//! 3. **Report**: hand raw [`IntegrityEvent`]s to the caller. Judging them is
//!    the host's job (`deskcheck-integrity`), never this crate's.
//!
//! The crate does not depend on any UI framework: callers pass native window
//! handles and forward focus changes.
//!
//! # Privacy
//!
//! Input monitoring records only *when* the keyboard or pointer was last used,
//! never which keys were pressed. The only keys ever inspected are the system
//! shortcuts being blocked.

mod absence;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "linux", test))]
mod linux_session;
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
mod other;

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
use other as platform;
#[cfg(windows)]
use windows as platform;

pub use absence::{AbsenceTracker, InputTimes};

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use deskcheck_protocol::IntegrityEvent;

/// Receives integrity events. Called from background threads.
pub type EventSink = Arc<dyn Fn(IntegrityEvent) + Send + Sync>;

/// A native window, as a plain address so it can cross threads. The caller
/// keeps the window alive while it is locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeWindow {
    /// `HWND`.
    Win32(isize),
    /// `NSWindow *`.
    AppKit(usize),
    Unsupported,
}

/// What lockdown achieved on this machine, shown to the student before the
/// exam and reported to the host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LockdownReport {
    /// Features that are active.
    pub active: Vec<&'static str>,
    /// Features that could not be enabled, with a reason a person can read.
    pub degraded: Vec<String>,
}

impl LockdownReport {
    pub fn is_complete(&self) -> bool {
        self.degraded.is_empty()
    }
}

/// How often the foreground app and input times are sampled while the exam is
/// not in front.
const SAMPLE_EVERY: Duration = Duration::from_millis(150);

/// Owns input monitoring and absence tracking for one exam session.
pub struct Lockdown {
    tracker: Arc<Mutex<AbsenceTracker>>,
    sink: EventSink,
    input: platform::InputMonitor,
}

impl Lockdown {
    /// Starts input monitoring. Lockdown itself is not engaged until
    /// [`Lockdown::engage`].
    pub fn new(sink: EventSink) -> Self {
        let input = platform::InputMonitor::start(sink.clone());
        Self { tracker: Arc::new(Mutex::new(AbsenceTracker::default())), sink, input }
    }

    /// Forward every focus change of the exam window here.
    pub fn focus_changed(&self, focused: bool) {
        let now = Instant::now();
        if focused {
            let input = self.input.last_input();
            let event = self.tracker.lock().expect("tracker lock").focus_gained(now, input);
            if let Some(event) = event {
                (self.sink)(event);
            }
            return;
        }

        let mut tracker = self.tracker.lock().expect("tracker lock");
        if tracker.is_away() {
            return;
        }
        tracker.focus_lost(now);
        tracker.sample(platform::foreground_app(), self.input.last_input());
        drop(tracker);

        // Sample until focus comes back.
        let tracker = Arc::clone(&self.tracker);
        let input = self.input.clone();
        thread::Builder::new()
            .name("deskcheck-absence".into())
            .spawn(move || {
                loop {
                    thread::sleep(SAMPLE_EVERY);
                    let mut t = tracker.lock().expect("tracker lock");
                    if !t.is_away() {
                        break;
                    }
                    t.sample(platform::foreground_app(), input.last_input());
                }
            })
            .expect("spawn absence sampler");
    }

    /// Engage lockdown on `window`.
    ///
    /// On macOS this must be called on the main thread.
    pub fn engage(&self, window: NativeWindow) -> LockdownReport {
        let mut report = platform::engage(window);
        self.input.set_blocking(true);
        if self.input.blocks_shortcuts() {
            report.active.push("System shortcuts blocked");
        }
        if platform::clear_clipboard() {
            report.active.push("Clipboard cleared");
        }
        for reason in &report.degraded {
            (self.sink)(IntegrityEvent::LockdownDegraded { reason: reason.clone() });
        }
        report
    }

    /// Release lockdown. On macOS, call on the main thread.
    pub fn release(&self, window: NativeWindow) {
        self.input.set_blocking(false);
        platform::release(window);
        platform::clear_clipboard();
    }
}

/// Checks run before the exam and periodically during it.
pub fn environment_events() -> Vec<IntegrityEvent> {
    let mut events = Vec::new();
    if platform::is_remote_session() {
        events.push(IntegrityEvent::RemoteSession);
    }
    events
}

/// Names of running processes that are on the blocked list.
pub fn running_blocked_apps(extra: &[String]) -> Vec<String> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

    let Ok(mut sys) = System::new() else {
        return Vec::new();
    };
    // Names only: skip CPU, memory and disk sampling, which are slow.
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let mut found: Vec<String> = sys
        .processes()
        .values()
        .map(|p| p.name().to_string_lossy().into_owned())
        .filter(|name| deskcheck_integrity::is_blocked(name, extra))
        .collect();
    found.sort_by_key(|n| deskcheck_integrity::normalize_app_name(n));
    found.dedup_by_key(|n| deskcheck_integrity::normalize_app_name(n));
    found
}

/// Human-readable OS version, e.g. "macOS 26.1 Tahoe" or "Windows 11 Pro 26300".
pub fn os_version() -> String {
    sysinfo::System::long_os_version().unwrap_or_else(|_| "unknown".to_owned())
}
