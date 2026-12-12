//! What the instructor app sees: snapshots of the session and students, and
//! the events that update them.

use deskcheck_exam_format::Answer;
use deskcheck_integrity::Level;
use deskcheck_protocol::Platform;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum HostPhase {
    Lobby,
    Running,
    Paused,
    /// The instructor ended the exam; late submissions are still accepted for
    /// a short grace period.
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum StudentStatus {
    /// Joined, waiting for the exam to start.
    Lobby,
    Working,
    /// Waiting for the proctor after an integrity flag.
    Held,
    /// Not connected right now.
    Offline,
    Submitted,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StudentSummary {
    pub key: String,
    pub name: String,
    pub student_id: String,
    pub status: StudentStatus,
    pub answered: u32,
    #[ts(optional)]
    pub current_question: Option<String>,
    #[ts(type = "number")]
    pub last_seen: u64,
    pub flags: u32,
    pub notices: u32,
    /// Extra time granted, in minutes.
    pub extra_minutes: u32,
    /// Time left for this student, when the exam is running or paused.
    #[ts(optional, type = "number")]
    pub remaining_ms: Option<u64>,
    #[ts(optional)]
    pub platform: Option<Platform>,
    #[ts(optional, type = "number")]
    pub submitted_at: Option<u64>,
    /// Someone tried to join with this student ID from another computer and
    /// is waiting for the instructor to allow it.
    pub rejoin_requested: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct QuestionSummary {
    pub id: String,
    #[ts(optional)]
    pub title: Option<String>,
    pub kind: String,
    pub points: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionSnapshot {
    pub join_code: String,
    pub exam_title: String,
    #[ts(optional)]
    pub course: Option<String>,
    pub duration_minutes: u32,
    pub phase: HostPhase,
    /// Time left for students without extra time.
    #[ts(optional, type = "number")]
    pub remaining_ms: Option<u64>,
    #[ts(optional, type = "number")]
    pub started_at: Option<u64>,
    pub questions: Vec<QuestionSummary>,
    pub students: Vec<StudentSummary>,
    /// Addresses students on the same network can reach directly.
    pub lan_addresses: Vec<String>,
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TimelineEntry {
    #[ts(type = "number")]
    pub at: u64,
    pub level: Level,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StudentDetail {
    pub summary: StudentSummary,
    pub answers: Vec<QuestionAnswer>,
    pub timeline: Vec<TimelineEntry>,
    pub messages: Vec<ChatMessage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct QuestionAnswer {
    pub question_id: String,
    pub answer: Answer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ChatMessage {
    #[ts(type = "number")]
    pub at: u64,
    /// True when sent by the student.
    pub from_student: bool,
    pub text: String,
}

/// Pushed to the instructor app as things change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum HostEvent {
    /// Session-wide change (phase, timing).
    Session { phase: HostPhase, #[ts(optional, type = "number")] remaining_ms: Option<u64> },
    Student { student: StudentSummary },
    Timeline { student_key: String, entry: TimelineEntry },
    StudentMessage { student_key: String, message: ChatMessage },
}
