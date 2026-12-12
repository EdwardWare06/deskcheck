//! Turning focus changes into [`IntegrityEvent::Absence`] records.
//!
//! While the exam window is not in front, we periodically sample which app is
//! and when the OS last saw keyboard and pointer input. When focus returns, we
//! decide whether the student *used* the computer while away.
//!
//! Two input windows are ignored on purpose:
//! - the first [`LEAD_IGNORE`] after focus left, which can contain the tail of
//!   a keystroke that was in flight when a window stole focus;
//! - the last [`RETURN_IGNORE`] before focus came back, which contains the click
//!   or keystroke the student used to *return* to the exam. Coming back must
//!   never count against them.

use std::time::{Duration, Instant};

use deskcheck_protocol::IntegrityEvent;

pub const LEAD_IGNORE: Duration = Duration::from_millis(120);
pub const RETURN_IGNORE: Duration = Duration::from_millis(450);
/// Focus flickers shorter than this (window managers do this) are dropped.
pub const MIN_ABSENCE: Duration = Duration::from_millis(40);
/// Cap on distinct app names recorded for one absence.
const MAX_APPS: usize = 8;

/// When the OS last saw input of each kind. `None` when the platform cannot
/// tell (e.g. no permission), in which case no input is assumed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputTimes {
    pub keyboard: Option<Instant>,
    pub pointer: Option<Instant>,
}

#[derive(Debug)]
struct Away {
    since: Instant,
    apps: Vec<String>,
    earliest_keyboard: Option<Instant>,
    earliest_pointer: Option<Instant>,
}

impl Away {
    fn observe(&mut self, input: InputTimes) {
        let after_lead = |t: Instant| t > self.since + LEAD_IGNORE;
        if let Some(t) = input.keyboard.filter(|t| after_lead(*t)) {
            self.earliest_keyboard = Some(self.earliest_keyboard.map_or(t, |e| e.min(t)));
        }
        if let Some(t) = input.pointer.filter(|t| after_lead(*t)) {
            self.earliest_pointer = Some(self.earliest_pointer.map_or(t, |e| e.min(t)));
        }
    }

    fn note_app(&mut self, app: String) {
        if !self.apps.contains(&app) && self.apps.len() < MAX_APPS {
            self.apps.push(app);
        }
    }
}

#[derive(Debug, Default)]
pub struct AbsenceTracker {
    away: Option<Away>,
}

impl AbsenceTracker {
    pub fn is_away(&self) -> bool {
        self.away.is_some()
    }

    pub fn focus_lost(&mut self, now: Instant) {
        if self.away.is_none() {
            self.away = Some(Away { since: now, apps: Vec::new(), earliest_keyboard: None, earliest_pointer: None });
        }
    }

    /// Called periodically while away.
    pub fn sample(&mut self, foreground: Option<String>, input: InputTimes) {
        if let Some(away) = &mut self.away {
            if let Some(app) = foreground {
                away.note_app(app);
            }
            away.observe(input);
        }
    }

    /// Focus is back. Returns the absence, unless it was a flicker.
    pub fn focus_gained(&mut self, now: Instant, input: InputTimes) -> Option<IntegrityEvent> {
        let mut away = self.away.take()?;
        let duration = now.saturating_duration_since(away.since);
        if duration < MIN_ABSENCE {
            return None;
        }
        away.observe(input);
        let cutoff = now.checked_sub(RETURN_IGNORE).unwrap_or(away.since);
        let before_return = |t: Option<Instant>| t.is_some_and(|t| t < cutoff);
        Some(IntegrityEvent::Absence {
            duration_ms: u32::try_from(duration.as_millis()).unwrap_or(u32::MAX),
            apps: away.apps,
            keyboard: before_return(away.earliest_keyboard),
            pointer: before_return(away.earliest_pointer),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn unpack(e: IntegrityEvent) -> (u32, Vec<String>, bool, bool) {
        match e {
            IntegrityEvent::Absence { duration_ms, apps, keyboard, pointer } => (duration_ms, apps, keyboard, pointer),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn notification_with_no_input() {
        let t0 = Instant::now();
        let mut tr = AbsenceTracker::default();
        tr.focus_lost(t0);
        tr.sample(Some("com.apple.notificationcenterui".into()), InputTimes::default());
        let (d, apps, kb, ptr) = unpack(tr.focus_gained(t0 + ms(800), InputTimes::default()).unwrap());
        assert_eq!(d, 800);
        assert_eq!(apps, ["com.apple.notificationcenterui"]);
        assert!(!kb && !ptr);
    }

    #[test]
    fn the_click_that_returns_to_the_exam_does_not_count() {
        let t0 = Instant::now();
        let mut tr = AbsenceTracker::default();
        tr.focus_lost(t0);
        // Student clicks back into the exam at 3.0 s; focus arrives at 3.05 s.
        let click = InputTimes { keyboard: None, pointer: Some(t0 + ms(3_000)) };
        tr.sample(Some("SoftwareUpdate".into()), click);
        let (_, _, kb, ptr) = unpack(tr.focus_gained(t0 + ms(3_050), click).unwrap());
        assert!(!kb && !ptr);
    }

    #[test]
    fn keystroke_in_flight_when_focus_was_stolen_does_not_count() {
        let t0 = Instant::now();
        let mut tr = AbsenceTracker::default();
        tr.focus_lost(t0);
        let typing = InputTimes { keyboard: Some(t0 + ms(50)), pointer: None };
        let (_, _, kb, _) = unpack(tr.focus_gained(t0 + ms(2_000), typing).unwrap());
        assert!(!kb);
    }

    #[test]
    fn typing_while_away_is_seen() {
        let t0 = Instant::now();
        let mut tr = AbsenceTracker::default();
        tr.focus_lost(t0);
        tr.sample(Some("chrome.exe".into()), InputTimes { keyboard: Some(t0 + ms(1_000)), pointer: None });
        tr.sample(Some("chrome.exe".into()), InputTimes { keyboard: Some(t0 + ms(4_000)), pointer: Some(t0 + ms(4_500)) });
        let back = InputTimes { keyboard: Some(t0 + ms(9_900)), pointer: Some(t0 + ms(9_950)) };
        let (d, apps, kb, ptr) = unpack(tr.focus_gained(t0 + ms(10_000), back).unwrap());
        assert_eq!(d, 10_000);
        assert_eq!(apps, ["chrome.exe"], "apps are de-duplicated");
        assert!(kb && ptr);
    }

    #[test]
    fn flickers_are_dropped() {
        let t0 = Instant::now();
        let mut tr = AbsenceTracker::default();
        tr.focus_lost(t0);
        assert!(tr.focus_gained(t0 + ms(10), InputTimes::default()).is_none());
        assert!(!tr.is_away());
    }

    #[test]
    fn gaining_focus_without_losing_it_is_ignored() {
        let mut tr = AbsenceTracker::default();
        assert!(tr.focus_gained(Instant::now(), InputTimes::default()).is_none());
    }
}
