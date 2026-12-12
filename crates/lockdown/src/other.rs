//! Platforms without a lockdown implementation (the BSDs and other Unixes).
//!
//! Focus changes are still tracked by the caller, so absences are reported;
//! there is just no foreground-app or input information, and no prevention.

use crate::absence::InputTimes;
use crate::{EventSink, LockdownReport, NativeWindow};

#[derive(Clone)]
pub struct InputMonitor;

impl InputMonitor {
    pub fn start(_sink: EventSink) -> Self {
        Self
    }
    pub fn last_input(&self) -> InputTimes {
        InputTimes::default()
    }
    pub fn set_blocking(&self, _on: bool) {}
    pub fn blocks_shortcuts(&self) -> bool {
        false
    }
}

pub fn foreground_app() -> Option<String> {
    None
}

pub fn engage(_window: NativeWindow) -> LockdownReport {
    LockdownReport {
        active: Vec::new(),
        degraded: vec!["Lockdown is not available on this system; focus changes are still recorded".into()],
    }
}

pub fn release(_window: NativeWindow) {}

pub fn clear_clipboard() -> bool {
    false
}

pub fn is_remote_session() -> bool {
    false
}
