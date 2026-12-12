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
    /// How many questions each student gets: fewer than `questions` when the
    /// exam has question pools.
    pub questions_per_student: u32,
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
    /// The questions this student was given, in exam order: every question,
    /// unless the exam has question pools.
    pub questions: Vec<String>,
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

/// How one answer was written, rebuilt from the student's journal for the
/// instructor to play back. Never sent to students.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EditReplay {
    pub question_id: String,
    /// The file, for a code question; empty for a written answer.
    pub file: String,
    /// The exam's language id (e.g. `cpp`) for a code question, for highlighting.
    #[ts(optional)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// The text before the first step: the starter file, or nothing.
    pub initial: String,
    /// Applied in order to `initial`, each to the result of the one before.
    pub steps: Vec<ReplayStep>,
    /// Whether the student's app recorded individual edits for this answer.
    /// When it didn't (written answers before edit recording existed), every
    /// step is a saved answer and the replay is coarser.
    pub edits_recorded: bool,
    /// Times the exam lost focus while this question was open.
    pub away: Vec<ReplayAway>,
}

/// One change to the text: replace the UTF-16 range `[offset, offset +
/// deleted)` with `text`, as the student's editor reported it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReplayStep {
    /// The student's clock, in milliseconds.
    #[ts(type = "number")]
    pub at: u64,
    pub offset: u32,
    pub deleted: u32,
    pub text: String,
    pub source: StepSource,
    /// A block of text that appeared at once and wasn't pasted from inside the
    /// exam: possibly copied in from somewhere else.
    pub large: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum StepSource {
    /// Typed, or an editor command such as undo or delete line.
    Typed,
    /// Pasted from text copied inside the exam.
    InternalPaste,
    /// Accepted from word suggestions or snippets.
    Suggestion,
    /// Inserted by the editor itself (a closing bracket, indentation).
    Editor,
    /// Not from a recorded edit: the text jumps to the next answer the student
    /// saved. Used when edits weren't recorded, or didn't match what was saved.
    SavedAnswer,
}

/// The exam window lost focus.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReplayAway {
    /// When focus came back, on the student's clock.
    #[ts(type = "number")]
    pub at: u64,
    pub duration_ms: u32,
    /// As judged for the activity log.
    pub level: Level,
    pub summary: String,
}
