//! Judging integrity events.
//!
//! The lockdown layer reports raw observations ([`IntegrityEvent`]). This
//! crate decides how much attention each deserves. The guiding rules:
//!
//! 1. **Nothing here changes a grade.** The output is a level for the
//!    proctor's dashboard, and a person decides what it means.
//! 2. **Don't penalize what the student didn't do.** A notification or a
//!    system dialog that grabs focus for a moment, with no input from the
//!    student, is noise. The strongest signal is whether the student was
//!    *using* the computer while the exam was not in front.
//! 3. **Explain every judgment** in a sentence a professor can read.

mod apps;

pub use apps::{DEFAULT_BLOCKED_APPS, SYSTEM_APPS, is_blocked, is_system_app, normalize_app_name};

use deskcheck_exam_format::IntegrityPolicy;
use deskcheck_protocol::IntegrityEvent;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Level {
    /// Recorded for completeness; not shown unless the proctor looks.
    Info,
    /// Shown on the student's timeline.
    Notice,
    /// Highlighted on the dashboard; may put the student on hold.
    Flag,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Assessment {
    pub level: Level,
    /// For the proctor, e.g. "Away 14.2 s in Google Chrome while typing".
    pub summary: String,
}

impl Assessment {
    fn new(level: Level, summary: impl Into<String>) -> Self {
        Self { level, summary: summary.into() }
    }
}

pub fn assess(event: &IntegrityEvent, policy: &IntegrityPolicy) -> Assessment {
    use IntegrityEvent as E;
    use Level::*;

    match event {
        E::Absence { duration_ms, apps, keyboard, pointer } => {
            assess_absence(*duration_ms, apps, *keyboard, *pointer, policy)
        }
        E::ExternalPasteBlocked { chars } => {
            Assessment::new(Notice, format!("Tried to paste {chars} characters copied outside the exam (blocked)"))
        }
        E::LargeInsertion { question_id, chars } => Assessment::new(
            Flag,
            format!("{chars} characters appeared at once in {question_id} without being pasted from the exam"),
        ),
        E::DisplaysChanged { count } if *count > 1 => {
            Assessment::new(Flag, format!("A display was connected ({count} displays)"))
        }
        E::DisplaysChanged { .. } => Assessment::new(Info, "Back to a single display"),
        E::ProcessDetected { name } => {
            if is_blocked(name, &policy.blocked_apps) {
                Assessment::new(Flag, format!("A blocked app is running: {name}"))
            } else {
                Assessment::new(Info, format!("App running: {name}"))
            }
        }
        E::VirtualMachine { evidence } => Assessment::new(Flag, format!("Running inside a virtual machine ({evidence})")),
        E::RemoteSession => Assessment::new(Flag, "Connected through a remote desktop session"),
        E::ShortcutBlocked { combo } => Assessment::new(Info, format!("Pressed {combo} (blocked)")),
        E::LockdownDegraded { reason } => Assessment::new(Notice, format!("Lockdown is limited on this computer: {reason}")),
        E::ClientRestarted => Assessment::new(Notice, "The exam app was restarted and resumed"),
        E::Disconnected { duration_ms } => {
            let level = if *duration_ms as u64 > policy.flag_after_ms as u64 * 6 { Notice } else { Info };
            Assessment::new(level, format!("Lost connection for {}", seconds(*duration_ms)))
        }
    }
}

fn assess_absence(
    duration_ms: u32,
    apps: &[String],
    keyboard: bool,
    pointer: bool,
    policy: &IntegrityPolicy,
) -> Assessment {
    use Level::*;

    let shown: Vec<String> = apps.iter().map(|a| display_app(a)).collect();
    let where_ = if shown.is_empty() { String::new() } else { format!(" in {}", shown.join(", ")) };
    let input = match (keyboard, pointer) {
        (true, true) => " while typing and using the mouse",
        (true, false) => " while typing",
        (false, true) => " while using the mouse",
        (false, false) => "",
    };
    let summary = format!("Away {}{where_}{input}", seconds(duration_ms));

    let blocked: Vec<&String> = apps.iter().filter(|a| is_blocked(a, &policy.blocked_apps)).collect();
    if !blocked.is_empty() {
        return Assessment::new(Flag, summary);
    }

    let used_computer = keyboard || pointer;
    let only_system = apps.iter().all(|a| is_system_app(a));
    let within_grace = duration_ms <= policy.grace_ms;

    let level = if duration_ms > policy.flag_after_ms {
        Flag
    } else if used_computer && !within_grace {
        // Actively using something else for longer than a stray keystroke.
        Flag
    } else if used_computer {
        // A window stole focus and a keystroke or two landed in it before the
        // student noticed. Worth a look, not an accusation.
        Notice
    } else if within_grace && only_system {
        Info
    } else {
        Notice
    };
    Assessment::new(level, summary)
}

/// "0.8 s", "14 s", "2 min 5 s".
fn seconds(ms: u32) -> String {
    if ms < 10_000 {
        format!("{:.1} s", ms as f64 / 1000.0)
    } else if ms < 60_000 {
        format!("{} s", ms / 1000)
    } else {
        let s = ms / 1000;
        format!("{} min {} s", s / 60, s % 60)
    }
}

/// A friendlier name for an app identifier, for summaries.
fn display_app(id: &str) -> String {
    match normalize_app_name(id).as_str() {
        "com.apple.notificationcenterui" => "Notification Center".into(),
        "com.apple.usernotificationcenter" => "a system alert".into(),
        "com.apple.securityagent" => "a password prompt".into(),
        "shellexperiencehost" | "shellhost" => "Windows notifications".into(),
        "consent" => "a Windows permission prompt".into(),
        "lockapp" | "com.apple.loginwindow" => "the lock screen".into(),
        _ => id.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn absence(ms: u32, apps: &[&str], keyboard: bool, pointer: bool) -> IntegrityEvent {
        IntegrityEvent::Absence {
            duration_ms: ms,
            apps: apps.iter().map(|s| s.to_string()).collect(),
            keyboard,
            pointer,
        }
    }

    fn level(event: IntegrityEvent) -> Level {
        assess(&event, &IntegrityPolicy::default()).level
    }

    /// The scenarios this crate exists for, as a table.
    #[test]
    fn absence_table() {
        use Level::*;
        let cases: &[(&str, IntegrityEvent, Level)] = &[
            (
                "macOS notification banner, hands off the keyboard",
                absence(800, &["com.apple.notificationcenterui"], false, false),
                Info,
            ),
            ("Windows toast", absence(1_500, &["ShellExperienceHost.exe"], false, false), Info),
            (
                "unknown app grabbed focus briefly, no input",
                absence(1_200, &["SoftwareUpdater"], false, false),
                Notice,
            ),
            (
                "update dialog stole focus, two keystrokes landed in it",
                absence(900, &["SoftwareUpdater"], true, false),
                Notice,
            ),
            (
                "system prompt sat there for 6 s, student waited",
                absence(6_000, &["com.apple.securityagent"], false, false),
                Notice,
            ),
            ("switched to a browser and typed", absence(14_000, &["Google Chrome"], true, true), Flag),
            ("used the mouse elsewhere for 4 s", absence(4_000, &["Finder"], false, true), Flag),
            ("away a long time with no input", absence(45_000, &["Finder"], false, false), Flag),
            ("blocked app, even briefly", absence(500, &["Discord"], false, false), Flag),
        ];
        for (name, event, expected) in cases {
            assert_eq!(level(event.clone()), *expected, "case: {name}");
        }
    }

    #[test]
    fn thresholds_come_from_the_policy() {
        let lenient = IntegrityPolicy { grace_ms: 5_000, ..Default::default() };
        let e = absence(4_000, &["Finder"], true, false);
        assert_eq!(assess(&e, &IntegrityPolicy::default()).level, Level::Flag);
        assert_eq!(assess(&e, &lenient).level, Level::Notice);
    }

    #[test]
    fn extra_blocked_apps_from_policy() {
        let policy = IntegrityPolicy { blocked_apps: vec!["Notes".into()], ..Default::default() };
        let e = IntegrityEvent::ProcessDetected { name: "Notes".into() };
        assert_eq!(assess(&e, &IntegrityPolicy::default()).level, Level::Info);
        assert_eq!(assess(&e, &policy).level, Level::Flag);
    }

    #[test]
    fn summaries_read_like_sentences() {
        let a = assess(&absence(14_200, &["Google Chrome"], true, false), &IntegrityPolicy::default());
        assert_eq!(a.summary, "Away 14 s in Google Chrome while typing");
        let a = assess(&absence(800, &["com.apple.notificationcenterui"], false, false), &IntegrityPolicy::default());
        assert_eq!(a.summary, "Away 0.8 s in Notification Center");
    }

    #[test]
    fn second_display_is_flagged_and_removal_is_not() {
        assert_eq!(level(IntegrityEvent::DisplaysChanged { count: 2 }), Level::Flag);
        assert_eq!(level(IntegrityEvent::DisplaysChanged { count: 1 }), Level::Info);
    }
}
