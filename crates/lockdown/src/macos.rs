//! macOS: kiosk presentation options, capture exclusion, frontmost-app lookup
//! and input idle times.
//!
//! Kiosk mode (`NSApplicationPresentationOptions`) disables Cmd+Tab, Force
//! Quit, the Apple menu, logging out, and hides the Dock and menu bar. It does
//! not suppress notification banners or Spotlight. Those are caught by the
//! detection layer, and banners do not take focus anyway.
//!
//! Apple's Automatic Assessment Configuration (`AEAssessmentSession`)
//! suppresses notifications as well, but requires an entitlement granted by
//! Apple. It will replace the presentation options here once that is
//! available; see docs/lockdown.md.
//!
//! Input idle times come from `CGEventSourceSecondsSinceLastEventType`, which
//! reports only *when* input happened (never which keys) and needs no Input
//! Monitoring permission.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSApplicationPresentationOptions, NSPasteboard, NSWindow, NSWindowSharingType, NSWorkspace,
};

use crate::absence::InputTimes;
use crate::{EventSink, LockdownReport, NativeWindow};

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state_id: i32, event_type: u32) -> f64;
}

const COMBINED_SESSION_STATE: i32 = 0;
const KEY_DOWN: u32 = 10;
const POINTER_EVENTS: [u32; 6] = [
    1,  // left mouse down
    3,  // right mouse down
    5,  // mouse moved
    6,  // left mouse dragged
    22, // scroll wheel
    25, // other mouse down
];

fn seconds_since(event_type: u32) -> f64 {
    unsafe { CGEventSourceSecondsSinceLastEventType(COMBINED_SESSION_STATE, event_type) }
}

#[derive(Clone)]
pub struct InputMonitor {
    blocking: Arc<AtomicBool>,
}

impl InputMonitor {
    pub fn start(_sink: EventSink) -> Self {
        Self { blocking: Arc::new(AtomicBool::new(false)) }
    }

    pub fn last_input(&self) -> InputTimes {
        let now = Instant::now();
        let at = |secs: f64| {
            (0.0..86_400.0).contains(&secs)
                .then(|| now.checked_sub(Duration::from_secs_f64(secs)))
                .flatten()
        };
        let pointer = POINTER_EVENTS.iter().map(|t| seconds_since(*t)).fold(f64::INFINITY, f64::min);
        InputTimes { keyboard: at(seconds_since(KEY_DOWN)), pointer: at(pointer) }
    }

    pub fn set_blocking(&self, on: bool) {
        self.blocking.store(on, Ordering::Release);
    }

    /// Shortcut blocking on macOS comes from the presentation options set in
    /// `engage`, not from this monitor.
    pub fn blocks_shortcuts(&self) -> bool {
        false
    }
}

/// Bundle identifier (or name) of the frontmost application, if it is not us.
pub fn foreground_app() -> Option<String> {
    let workspace = NSWorkspace::sharedWorkspace();
    let app = workspace.frontmostApplication()?;
    if app.processIdentifier() == std::process::id() as i32 {
        return None;
    }
    app.bundleIdentifier().map(|s| s.to_string()).or_else(|| app.localizedName().map(|s| s.to_string()))
}

fn kiosk_options() -> NSApplicationPresentationOptions {
    NSApplicationPresentationOptions::HideDock
        | NSApplicationPresentationOptions::HideMenuBar
        | NSApplicationPresentationOptions::DisableProcessSwitching
        | NSApplicationPresentationOptions::DisableForceQuit
        | NSApplicationPresentationOptions::DisableSessionTermination
        | NSApplicationPresentationOptions::DisableHideApplication
        | NSApplicationPresentationOptions::DisableAppleMenu
}

pub fn engage(window: NativeWindow) -> LockdownReport {
    let mut report = LockdownReport::default();
    let Some(mtm) = MainThreadMarker::new() else {
        report.degraded.push("Internal error: lockdown must start on the main thread".into());
        return report;
    };

    let app = NSApplication::sharedApplication(mtm);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);

    let wanted = kiosk_options();
    app.setPresentationOptions(wanted);
    if app.presentationOptions() == wanted {
        report.active.push("App switching disabled");
        report.active.push("Dock and menu bar hidden");
        report.active.push("Force Quit disabled");
    } else {
        report.degraded.push("macOS did not accept kiosk mode; app switching is only detected, not blocked".into());
    }

    if let NativeWindow::AppKit(ptr) = window
        && ptr != 0
    {
        // SAFETY: the caller passes the NSWindow of a live window and we are
        // on the main thread.
        let ns_window = unsafe { &*(ptr as *const NSWindow) };
        ns_window.setSharingType(NSWindowSharingType::None);
        report.active.push("Hidden from screen capture");
    }

    report
}

pub fn release(window: NativeWindow) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    NSApplication::sharedApplication(mtm).setPresentationOptions(NSApplicationPresentationOptions::Default);
    if let NativeWindow::AppKit(ptr) = window
        && ptr != 0
    {
        // SAFETY: as in `engage`.
        let ns_window = unsafe { &*(ptr as *const NSWindow) };
        ns_window.setSharingType(NSWindowSharingType::ReadOnly);
    }
}

pub fn clear_clipboard() -> bool {
    NSPasteboard::generalPasteboard().clearContents();
    true
}

pub fn is_remote_session() -> bool {
    // Screen Sharing / ARD detection is part of the hardening phase.
    false
}
