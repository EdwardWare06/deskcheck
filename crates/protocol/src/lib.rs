//! The Deskcheck wire protocol.
//!
//! Student clients and the exam host exchange JSON messages ([`ClientMessage`],
//! [`HostMessage`]) over a WebSocket, either directly on the LAN or through the
//! relay.
//!
//! # Reliability model
//!
//! Everything a student produces (answers, edit history, integrity events)
//! is appended to a local **journal** of [`JournalEntry`]s with increasing
//! sequence numbers. The client sends unacknowledged entries in [`ClientMessage::Sync`]
//! and the host replies with [`HostMessage::Ack`] carrying the highest
//! sequence number it has durably stored. After a disconnect, the client resends
//! everything after the last ack. The host ignores entries it already has, so
//! resending is always safe. That single mechanism covers autosave, offline
//! work, crash recovery and keystroke replay.
//!
//! # Time
//!
//! All timestamps are Unix milliseconds. The host's clock is authoritative for
//! deadlines; clients estimate their offset from [`HostMessage::Pong`].

use deskcheck_exam_format::{Answer, FileContent, StudentExam};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Bumped on incompatible changes. The host rejects clients that differ.
pub const PROTOCOL_VERSION: u32 = 1;

/// WebSocket path the host serves students on.
pub const STUDENT_WS_PATH: &str = "/v1/student";
/// The port hosts listen on unless it is taken.
pub const DEFAULT_PORT: u16 = 47_820;

/// mDNS service type the host advertises on the local network.
pub const MDNS_SERVICE: &str = "_deskcheck._tcp.local.";

/// Characters used in join codes: no 0/O, 1/I/L or U, so a code read off a
/// projector cannot be mistyped as a different valid code.
pub const JOIN_CODE_ALPHABET: &str = "23456789ABCDEFGHJKMNPQRSTVWXYZ";
pub const JOIN_CODE_LENGTH: usize = 6;

/// Normalize what a student typed (`k7m-4qx`) to the canonical code
/// (`K7M4QX`), or `None` if it cannot be a valid code.
pub fn normalize_join_code(input: &str) -> Option<String> {
    let code: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (code.len() == JOIN_CODE_LENGTH && code.chars().all(|c| JOIN_CODE_ALPHABET.contains(c))).then_some(code)
}

// ---------------------------------------------------------------------------
// Client -> host
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "t", rename_all = "snake_case")]
#[ts(export)]
pub enum ClientMessage {
    /// First message on every connection.
    Hello {
        protocol: u32,
        client_version: String,
        platform: Platform,
        identity: StudentIdentity,
        /// Present when rejoining a session this client was already part of.
        #[ts(optional)]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resume_token: Option<String>,
    },
    /// Journal entries the host has not acknowledged yet, in order.
    Sync { entries: Vec<JournalEntry> },
    /// Compile and run the student's code against custom input.
    Run {
        request_id: u32,
        question_id: String,
        files: Vec<FileContent>,
        stdin: String,
    },
    /// The student is done. `through_seq` is the last journal entry that is
    /// part of the submission; the host replies with a receipt once it has
    /// stored everything up to it.
    Submit {
        #[ts(type = "number")]
        through_seq: u64,
    },
    /// A private message to the proctor ("Is Q3 supposed to say ≤?").
    AskProctor { text: String },
    Ping {
        #[ts(type = "number")]
        client_time: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StudentIdentity {
    pub name: String,
    pub student_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Platform {
    /// `macos`, `windows` or `linux`.
    pub os: String,
    pub os_version: String,
    pub arch: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct JournalEntry {
    /// Strictly increasing per student, starting at 1.
    #[ts(type = "number")]
    pub seq: u64,
    /// When the client recorded the entry (client clock).
    #[ts(type = "number")]
    pub at: u64,
    #[serde(flatten)]
    pub body: JournalBody,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum JournalBody {
    /// The full current answer to a question. Last one wins.
    Answer { question_id: String, answer: Answer },
    /// Fine-grained edits, for the instructor's replay: to one file of a code
    /// question, or to a written answer (`file` empty).
    Edits { question_id: String, file: String, changes: Vec<TextChange> },
    /// The student opened a question.
    Navigate { question_id: String },
    Integrity { event: IntegrityEvent },
}

/// One edit in the editor's coordinates: replace the UTF-16 range
/// `[offset, offset + deleted)` with `text`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TextChange {
    #[ts(type = "number")]
    pub at: u64,
    pub offset: u32,
    pub deleted: u32,
    pub text: String,
    /// Where inserted text came from, when it was not typed.
    #[ts(optional)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<InsertSource>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum InsertSource {
    /// Pasted from text copied inside the exam.
    InternalPaste,
    /// Accepted from editor word suggestions or snippets.
    Suggestion,
    /// Inserted by the editor itself (auto-closed bracket, auto-indent).
    Editor,
}

/// Raw integrity observations from the client. The host decides how serious
/// each one is (see the `deskcheck-integrity` crate) so that the policy cannot
/// be changed by tampering with the client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum IntegrityEvent {
    /// The exam window lost focus and later regained it.
    Absence {
        duration_ms: u32,
        /// Applications that were in front while the exam was not, as reported
        /// by the OS (process names or bundle ids).
        apps: Vec<String>,
        /// Whether the OS saw keyboard input while the exam was not in front.
        keyboard: bool,
        /// Whether the OS saw mouse or trackpad input while away.
        pointer: bool,
    },
    /// The student tried to paste text that was copied outside the exam. The
    /// paste was blocked.
    ExternalPasteBlocked { chars: u32 },
    /// A large block of text appeared in one edit without coming from a paste
    /// inside the exam.
    LargeInsertion { question_id: String, chars: u32 },
    /// The number of connected displays changed.
    DisplaysChanged { count: u32 },
    /// A process from the blocked list is running.
    ProcessDetected { name: String },
    VirtualMachine { evidence: String },
    RemoteSession,
    /// A system shortcut was pressed and swallowed (e.g. Cmd+Tab).
    ShortcutBlocked { combo: String },
    /// Some lockdown feature could not be enabled on this machine.
    LockdownDegraded { reason: String },
    /// The client was restarted during the exam and resumed.
    ClientRestarted,
    /// Recorded by the host: the student's connection was gone for a while.
    Disconnected { duration_ms: u32 },
}

// ---------------------------------------------------------------------------
// Host -> client
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "t", rename_all = "snake_case")]
#[ts(export)]
pub enum HostMessage {
    /// Reply to `Hello`.
    Welcome {
        session: SessionInfo,
        /// Store this; send it in `Hello` to resume after a disconnect.
        resume_token: String,
        /// Highest journal seq the host has stored for this student.
        #[ts(type = "number")]
        acked_through: u64,
        phase: Phase,
        #[ts(type = "number")]
        server_time: u64,
    },
    /// The exam content. Sent only once the exam has started, so nobody can
    /// read questions in the lobby.
    Exam {
        exam: StudentExam,
        /// Answers the host already has (e.g. after a reinstall or crash).
        saved: Vec<SavedAnswer>,
    },
    Phase { phase: Phase },
    Ack {
        #[ts(type = "number")]
        through: u64,
    },
    Announcement {
        text: String,
        #[ts(type = "number")]
        at: u64,
    },
    ProctorReply {
        text: String,
        #[ts(type = "number")]
        at: u64,
    },
    RunResult { request_id: u32, result: RunResult },
    Submitted { receipt: Receipt },
    /// The connection is refused or ended. The client should show `message`.
    Rejected { reason: RejectReason, message: String },
    Pong {
        #[ts(type = "number")]
        client_time: u64,
        #[ts(type = "number")]
        server_time: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionInfo {
    /// Lets a client that connected by address confirm it reached the exam
    /// whose code the student typed.
    pub join_code: String,
    pub exam_title: String,
    #[ts(optional)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub course: Option<String>,
    /// Instructions to show in the lobby (Markdown).
    #[ts(optional)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    pub instructor: String,
    pub duration_minutes: u32,
    pub question_count: u32,
    /// Apps the student must quit before the exam starts, in addition to the
    /// built-in list every client already knows.
    pub blocked_apps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
#[ts(export)]
pub enum Phase {
    /// Waiting for the instructor to start.
    Lobby,
    Running {
        /// This student's deadline (includes any extra time they were given).
        #[ts(type = "number")]
        deadline: u64,
    },
    /// Paused for everyone, or held for this student pending the proctor.
    Paused {
        #[ts(type = "number")]
        remaining_ms: u64,
        reason: PauseReason,
    },
    /// This student has submitted.
    Submitted,
    /// The instructor ended the exam.
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PauseReason {
    /// The instructor paused the whole exam.
    Instructor,
    /// This student is waiting for the proctor after an integrity flag.
    ProctorHold,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SavedAnswer {
    pub question_id: String,
    pub answer: Answer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum NoticeLevel {
    Info,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum RejectReason {
    /// Client and host speak different protocol versions.
    VersionMismatch,
    /// The roster does not contain this student.
    NotOnRoster,
    /// The same student is already connected from another computer.
    AlreadyConnected,
    /// The resume token is not valid for this session.
    InvalidResume,
    /// The instructor removed this student.
    Removed,
    /// The session is over and no longer accepts connections.
    SessionClosed,
    Malformed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
#[ts(export)]
pub enum RunResult {
    /// The code did not compile. `output` is the compiler's output.
    CompileError { output: String },
    Finished {
        stdout: String,
        stderr: String,
        exit_code: i32,
        duration_ms: u32,
        /// Output was cut off at the size limit.
        truncated: bool,
    },
    TimedOut { stdout: String, stderr: String, limit_ms: u32 },
    /// Running code is turned off for this question or the host has no runner.
    Unavailable { reason: String },
    /// Another run for this student is still in progress.
    Busy,
}

/// Proof of submission shown to the student.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Receipt {
    #[ts(type = "number")]
    pub submitted_at: u64,
    /// SHA-256 over the canonical encoding of the student's final answers,
    /// hex encoded. The instructor's records show the same value.
    pub answers_sha256: String,
    pub answered: u32,
    pub total: u32,
}

/// The digest printed on a submission receipt.
///
/// SHA-256 over the final answers, encoded canonically: questions in id order,
/// each as `id`, a newline, the answer's JSON, a newline. Both the client and
/// the host compute it, so a student can show their receipt and the instructor
/// can confirm it matches what was graded.
pub fn answers_digest<'a>(answers: impl IntoIterator<Item = (&'a str, &'a Answer)>) -> String {
    use sha2::{Digest, Sha256};

    let mut sorted: Vec<(&str, &Answer)> = answers.into_iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    let mut hasher = Sha256::new();
    for (id, answer) in sorted {
        hasher.update(id.as_bytes());
        hasher.update(b"\n");
        hasher.update(serde_json::to_vec(answer).expect("answers serialize"));
        hasher.update(b"\n");
    }
    hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

// ---------------------------------------------------------------------------
// Encoding
// ---------------------------------------------------------------------------

/// Upper bound on one message. A whole exam's worth of answers is far smaller;
/// this stops a misbehaving peer from making the other side buffer gigabytes.
pub const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug)]
pub enum DecodeError {
    TooLarge(usize),
    Json(serde_json::Error),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge(n) => write!(f, "message of {n} bytes exceeds the {MAX_MESSAGE_BYTES}-byte limit"),
            Self::Json(e) => write!(f, "malformed message: {e}"),
        }
    }
}

impl std::error::Error for DecodeError {}

pub fn encode<T: Serialize>(msg: &T) -> String {
    serde_json::to_string(msg).expect("protocol messages always serialize")
}

pub fn decode<T: for<'de> Deserialize<'de>>(text: &str) -> Result<T, DecodeError> {
    if text.len() > MAX_MESSAGE_BYTES {
        return Err(DecodeError::TooLarge(text.len()));
    }
    serde_json::from_str(text).map_err(DecodeError::Json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_messages_round_trip() {
        let msgs = vec![
            ClientMessage::Hello {
                protocol: PROTOCOL_VERSION,
                client_version: "0.1.0".into(),
                platform: Platform { os: "macos".into(), os_version: "26.1".into(), arch: "aarch64".into() },
                identity: StudentIdentity { name: "Ada".into(), student_id: "cwid123".into() },
                resume_token: None,
            },
            ClientMessage::Sync {
                entries: vec![
                    JournalEntry {
                        seq: 1,
                        at: 1_700_000_000_000,
                        body: JournalBody::Answer {
                            question_id: "q1".into(),
                            answer: Answer::Choice { selected: vec!["b".into()] },
                        },
                    },
                    JournalEntry {
                        seq: 2,
                        at: 1_700_000_000_500,
                        body: JournalBody::Edits {
                            question_id: "q2".into(),
                            file: "main.cpp".into(),
                            changes: vec![TextChange {
                                at: 1_700_000_000_400,
                                offset: 10,
                                deleted: 0,
                                text: "()".into(),
                                source: Some(InsertSource::Editor),
                            }],
                        },
                    },
                    JournalEntry {
                        seq: 3,
                        at: 1_700_000_001_000,
                        body: JournalBody::Integrity {
                            event: IntegrityEvent::Absence {
                                duration_ms: 800,
                                apps: vec!["com.apple.notificationcenterui".into()],
                                keyboard: false,
                                pointer: false,
                            },
                        },
                    },
                ],
            },
            ClientMessage::Submit { through_seq: 3 },
        ];
        for m in msgs {
            let back: ClientMessage = decode(&encode(&m)).unwrap();
            assert_eq!(m, back);
        }
    }

    #[test]
    fn wire_shape_is_flat_and_tagged() {
        let entry = JournalEntry {
            seq: 7,
            at: 1,
            body: JournalBody::Navigate { question_id: "q3".into() },
        };
        let v: serde_json::Value = serde_json::from_str(&encode(&entry)).unwrap();
        assert_eq!(v, serde_json::json!({ "seq": 7, "at": 1, "kind": "navigate", "question_id": "q3" }));

        let phase = HostMessage::Phase { phase: Phase::Running { deadline: 5 } };
        let v: serde_json::Value = serde_json::from_str(&encode(&phase)).unwrap();
        assert_eq!(v, serde_json::json!({ "t": "phase", "phase": { "state": "running", "deadline": 5 } }));
    }

    #[test]
    fn oversized_messages_are_refused_before_parsing() {
        let huge = "x".repeat(MAX_MESSAGE_BYTES + 1);
        assert!(matches!(decode::<ClientMessage>(&huge), Err(DecodeError::TooLarge(_))));
    }

    #[test]
    fn digest_is_order_independent_and_sensitive_to_content() {
        let a = Answer::Text { text: "42".into() };
        let b = Answer::Boolean { value: true };
        let d1 = answers_digest([("q1", &a), ("q2", &b)]);
        let d2 = answers_digest([("q2", &b), ("q1", &a)]);
        assert_eq!(d1, d2);
        assert_eq!(d1.len(), 64);
        let c = Answer::Text { text: "43".into() };
        assert_ne!(d1, answers_digest([("q1", &c), ("q2", &b)]));
    }

    #[test]
    fn unknown_message_type_is_an_error() {
        assert!(decode::<ClientMessage>(r#"{"t":"launch_missiles"}"#).is_err());
    }
}
