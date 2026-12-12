//! Routing integrity events.
//!
//! Every event goes to whatever exam is running (practice or live). Students
//! are never told what was recorded or how it was judged: knowing exactly what
//! the proctor will see invites rehearsed explanations. They are told once,
//! before the exam, that it is monitored. The only notices during the exam
//! explain an action that was blocked or a rule they need to follow.

use deskcheck_protocol::{IntegrityEvent, NoticeLevel};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use ts_rs::TS;

use crate::exam_mode::ExamMode;
use crate::practice::PracticeState;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct StudentNotice {
    pub message: String,
    pub level: NoticeLevel,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn on_event<R: Runtime>(app: &AppHandle<R>, event: IntegrityEvent) {
    if !app.state::<ExamMode>().is_monitoring() {
        return;
    }
    tracing::debug!(?event, "integrity event");
    let at = now_ms();

    if let Some(notice) = notice_for(&event) {
        let _ = app.emit("integrity-notice", notice);
    }
    app.state::<crate::live::LiveState>().record_integrity(event.clone());
    app.state::<PracticeState>().record(at, event);
}

/// Events the web view observes itself (pastes, large insertions).
#[tauri::command]
pub fn report_integrity<R: Runtime>(app: AppHandle<R>, event: IntegrityEvent) {
    // Only the kinds the editor can observe are accepted from the web view.
    match event {
        IntegrityEvent::ExternalPasteBlocked { .. } | IntegrityEvent::LargeInsertion { .. } => on_event(&app, event),
        other => tracing::warn!(?other, "ignored integrity event from the web view"),
    }
}

/// Student-facing wording: what was blocked, or what to do. Never whether or
/// how something was recorded.
fn notice_for(event: &IntegrityEvent) -> Option<StudentNotice> {
    use IntegrityEvent as E;
    let (message, level) = match event {
        E::ShortcutBlocked { combo } => (format!("{combo} is turned off during the exam."), NoticeLevel::Info),
        E::ExternalPasteBlocked { .. } => {
            ("Only text copied inside the exam can be pasted.".into(), NoticeLevel::Info)
        }
        E::DisplaysChanged { count } if *count > 1 => {
            ("Only one display is allowed during the exam. Please disconnect the other one.".into(), NoticeLevel::Warning)
        }
        E::ProcessDetected { name } => {
            (format!("{name} isn't allowed during the exam. Please quit it."), NoticeLevel::Warning)
        }
        _ => return None,
    };
    Some(StudentNotice { message, level })
}
