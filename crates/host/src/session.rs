//! The session actor: all exam state lives here and is changed only by
//! [`Session::handle`], one input at a time, on a single thread. Network
//! connections and the instructor UI talk to it through messages.
//!
//! Every function takes `now` explicitly so the state machine can be tested
//! without real time passing.

use std::collections::{BTreeMap, HashMap};

use deskcheck_exam_format::{Answer, Exam, QuestionKind, StudentExam, seed_from, student_view};
use deskcheck_integrity::{Level, assess};
use deskcheck_protocol::{
    ClientMessage, HostMessage, IntegrityEvent, JournalBody, JournalEntry, PROTOCOL_VERSION, PauseReason, Phase,
    Platform, Receipt, RejectReason, SavedAnswer, SessionInfo, StudentIdentity, answers_digest,
};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc, oneshot};

use crate::run::{MAX_RUN_SOURCE, MAX_RUN_STDIN, RunPool};
use crate::store::{Store, StoreError};
use crate::types::*;

pub type ConnId = u64;

/// After a student's time runs out (or the exam is ended), answers that are
/// still in flight are accepted for this long before the submission is final.
pub const GRACE_MS: u64 = 15_000;
/// A connection that sends nothing (not even a ping) for this long is closed.
pub const IDLE_TIMEOUT_MS: u64 = 30_000;
/// Disconnections shorter than this are not worth a timeline entry.
const DISCONNECT_NOTE_MS: u64 = 5_000;

// Moved once through a channel per message; boxing would only add an allocation.
#[allow(clippy::large_enum_variant)]
pub enum Outgoing {
    Message(HostMessage),
    Close,
}

pub enum Input {
    Connected { conn: ConnId, tx: mpsc::UnboundedSender<Outgoing> },
    Message { conn: ConnId, msg: ClientMessage },
    Disconnected { conn: ConnId },
    Command { cmd: Command, reply: oneshot::Sender<Result<(), String>> },
    Snapshot { reply: oneshot::Sender<SessionSnapshot> },
    Detail { key: String, reply: oneshot::Sender<Option<StudentDetail>> },
    /// How one student wrote one answer; see [`crate::replay`].
    Replay { key: String, question_id: String, file: String, reply: oneshot::Sender<Option<EditReplay>> },
    /// The instructor closed the session for good; see [`Session::close`].
    Close { reply: oneshot::Sender<Result<(), String>> },
    Shutdown,
}

/// What the instructor can do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export, rename = "HostCommand")]
pub enum Command {
    Start,
    Pause,
    Resume,
    End,
    /// Give one student extra time (accommodations, or after a problem).
    ExtendTime { key: String, minutes: u32 },
    Announce { text: String },
    Reply { key: String, text: String },
    ReleaseHold { key: String },
    Remove { key: String },
    /// Let a student whose ID is already taken rejoin from another computer.
    AllowRejoin { key: String },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Timing {
    pub phase: Option<HostPhase>,
    pub started_at: Option<u64>,
    /// Start of the current running stretch; `None` while paused or stopped.
    pub running_since: Option<u64>,
    /// Running time accumulated before `running_since`.
    pub elapsed_before: u64,
    pub ended_at: Option<u64>,
}

impl Timing {
    fn phase(&self) -> HostPhase {
        self.phase.unwrap_or(HostPhase::Lobby)
    }
    /// Milliseconds the exam has been running, excluding pauses.
    fn elapsed(&self, now: u64) -> u64 {
        self.elapsed_before + self.running_since.map_or(0, |s| now.saturating_sub(s))
    }
}

/// The persisted part of a student.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct StudentRecord {
    pub key: String,
    pub identity: StudentIdentity,
    pub token: String,
    pub seed: u64,
    pub joined_at: u64,
    pub platform: Option<Platform>,
    pub acked: u64,
    pub extra_ms: u64,
    /// Exam-elapsed time when the current proctor hold began.
    pub hold_started_elapsed: Option<u64>,
    pub receipt: Option<Receipt>,
    pub flags: u32,
    pub notices: u32,
    pub removed: bool,
    pub rejoin_allowed: bool,
    pub rejoin_requested: bool,
    pub last_seen: u64,
}

struct Student {
    rec: StudentRecord,
    /// The questions this student was given, in exam order. Derived from
    /// `rec.seed`, so it is the same after a restart.
    questions: Vec<String>,
    answers: BTreeMap<String, Answer>,
    current_question: Option<String>,
    conn: Option<ConnId>,
    disconnected_at: Option<u64>,
    view: Option<StudentExam>,
    /// A submit that is waiting for journal entries up to this seq.
    submit_through: Option<u64>,
}

struct Conn {
    tx: mpsc::UnboundedSender<Outgoing>,
    student: Option<String>,
    last_message: u64,
}

pub struct SessionMeta {
    pub instructor: String,
    pub join_code: String,
    pub port: u16,
    pub lan_addresses: Vec<String>,
}

pub struct Session {
    exam: Exam,
    meta: SessionMeta,
    roster: Option<Vec<String>>,
    /// Extra time by student ID (normalized), given when a student first joins.
    accommodations: HashMap<String, u64>,
    store: Store,
    timing: Timing,
    students: HashMap<String, Student>,
    conns: HashMap<ConnId, Conn>,
    events: broadcast::Sender<HostEvent>,
    /// Where students' Run requests go; `None` when this computer can't run code.
    runs: Option<RunPool>,
}

fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("OS random source");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

fn id_key(student_id: &str) -> String {
    student_id.trim().to_lowercase()
}

/// The ids of the questions a student with this seed is given.
fn assigned_questions(exam: &Exam, seed: u64) -> Vec<String> {
    exam.questions_for(seed).into_iter().map(|q| q.id.clone()).collect()
}

impl Session {
    /// A new session for `exam`.
    pub fn create(exam: Exam, meta: SessionMeta, store: Store, events: broadcast::Sender<HostEvent>) -> Result<Self, StoreError> {
        store.put_exam(&exam)?;
        store.put_meta("join_code", &meta.join_code)?;
        store.put_meta("instructor", &meta.instructor)?;
        let timing = Timing::default();
        store.put_meta("timing", &timing)?;
        Ok(Self {
            exam,
            meta,
            roster: None,
            accommodations: HashMap::new(),
            store,
            timing,
            students: HashMap::new(),
            conns: HashMap::new(),
            events,
            runs: None,
        })
    }

    /// Reopen a stored session after the instructor app restarted.
    pub fn restore(mut meta: SessionMeta, store: Store, events: broadcast::Sender<HostEvent>) -> Result<Self, StoreError> {
        let exam: Exam = store.get_meta("exam")?.ok_or_else(|| {
            StoreError::Corrupt(serde::de::Error::custom("the session file has no exam"))
        })?;
        if let Some(code) = store.get_meta::<String>("join_code")? {
            meta.join_code = code;
        }
        let timing: Timing = store.get_meta("timing")?.unwrap_or_default();
        let roster = store.get_meta("roster")?;
        let accommodations = store.get_meta("accommodations")?.unwrap_or_default();
        let mut students = HashMap::new();
        for rec in store.students::<StudentRecord>()? {
            let questions = assigned_questions(&exam, rec.seed);
            let mut answers = BTreeMap::new();
            let mut current_question = None;
            for e in store.journal(&rec.key)? {
                match e.body {
                    // As when it arrived: only questions this student was given count.
                    JournalBody::Answer { question_id, answer } if questions.contains(&question_id) => {
                        answers.insert(question_id, answer);
                    }
                    JournalBody::Navigate { question_id } => current_question = Some(question_id),
                    _ => {}
                }
            }
            students.insert(
                rec.key.clone(),
                Student {
                    rec,
                    questions,
                    answers,
                    current_question,
                    conn: None,
                    disconnected_at: None,
                    view: None,
                    submit_through: None,
                },
            );
        }
        Ok(Self { exam, meta, roster, accommodations, store, timing, students, conns: HashMap::new(), events, runs: None })
    }

    pub fn join_code(&self) -> &str {
        &self.meta.join_code
    }

    pub(crate) fn set_runs(&mut self, runs: RunPool) {
        self.runs = Some(runs);
    }

    /// Code questions students may run.
    pub(crate) fn runnable_questions(&self) -> Vec<deskcheck_exam_format::CodeQuestion> {
        self.exam
            .questions
            .iter()
            .filter_map(|q| match &q.kind {
                QuestionKind::Code(c) if c.allow_run => Some(c.clone()),
                _ => None,
            })
            .collect()
    }

    /// Extra minutes for particular student IDs, given as each of them joins.
    pub fn set_accommodations(&mut self, minutes: HashMap<String, u32>) -> Result<(), StoreError> {
        let normalized: HashMap<String, u64> =
            minutes.into_iter().map(|(id, m)| (id_key(&id), u64::from(m) * 60_000)).filter(|(_, ms)| *ms > 0).collect();
        self.store.put_meta("accommodations", &normalized)?;
        self.accommodations = normalized;
        Ok(())
    }

    pub fn set_roster(&mut self, ids: Option<Vec<String>>) -> Result<(), StoreError> {
        let normalized = ids.map(|v| v.iter().map(|s| id_key(s)).collect::<Vec<_>>());
        self.store.put_meta("roster", &normalized)?;
        self.roster = normalized;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Dispatch
    // -----------------------------------------------------------------------

    /// Returns false when the actor should stop.
    pub fn handle(&mut self, input: Input, now: u64) -> bool {
        match input {
            Input::Connected { conn, tx } => {
                self.conns.insert(conn, Conn { tx, student: None, last_message: now });
            }
            Input::Message { conn, msg } => {
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.last_message = now;
                }
                if let Err(e) = self.on_message(conn, msg, now) {
                    tracing::error!(error = %e, "failed to handle a student message");
                }
            }
            Input::Disconnected { conn } => self.on_disconnect(conn, now),
            Input::Command { cmd, reply } => {
                let result = self.on_command(cmd, now).map_err(|e| e.to_string());
                let _ = reply.send(result);
            }
            Input::Snapshot { reply } => {
                let _ = reply.send(self.snapshot(now));
            }
            Input::Close { reply } => {
                let _ = reply.send(self.close(now).map_err(|e| e.to_string()));
            }
            Input::Detail { key, reply } => {
                let _ = reply.send(self.detail(&key, now));
            }
            Input::Replay { key, question_id, file, reply } => {
                let _ = reply.send(self.replay(&key, &question_id, &file));
            }
            Input::Shutdown => return false,
        }
        true
    }

    /// Close the session for good. Nobody can connect again, so the answers
    /// the host holds are final: an exam still in progress ends, and every
    /// student who hasn't submitted is submitted now, without waiting out the
    /// grace period. Students who were removed stay removed.
    pub fn close(&mut self, now: u64) -> Result<(), StoreError> {
        if matches!(self.timing.phase(), HostPhase::Running | HostPhase::Paused) {
            self.timing.elapsed_before = self.timing.elapsed(now);
            self.timing.running_since = None;
            self.timing.phase = Some(HostPhase::Ended);
            self.timing.ended_at = Some(now);
            self.save_timing()?;
            self.broadcast_phase(now);
        }
        if self.timing.phase() != HostPhase::Ended {
            // Still in the waiting room: nobody started, nothing to submit.
            return Ok(());
        }
        let open: Vec<String> = self
            .students
            .values()
            .filter(|s| s.rec.receipt.is_none() && !s.rec.removed)
            .map(|s| s.rec.key.clone())
            .collect();
        for key in open {
            self.finalize(&key, now)?;
        }
        Ok(())
    }

    /// Periodic housekeeping: deadlines and dead connections.
    pub fn tick(&mut self, now: u64) {
        let stale: Vec<ConnId> = self
            .conns
            .iter()
            .filter(|(_, c)| now.saturating_sub(c.last_message) > IDLE_TIMEOUT_MS)
            .map(|(id, _)| *id)
            .collect();
        for id in stale {
            if let Some(c) = self.conns.get(&id) {
                let _ = c.tx.send(Outgoing::Close);
            }
            self.on_disconnect(id, now);
        }

        let due: Vec<String> = self
            .students
            .values()
            .filter(|s| s.rec.receipt.is_none() && !s.rec.removed && self.is_overdue(s, now))
            .map(|s| s.rec.key.clone())
            .collect();
        for key in due {
            if let Err(e) = self.finalize(&key, now) {
                tracing::error!(error = %e, "failed to finalize a submission");
            }
        }
    }

    // -----------------------------------------------------------------------
    // Time
    // -----------------------------------------------------------------------

    fn budget_ms(&self, s: &Student) -> u64 {
        self.exam.duration_minutes as u64 * 60_000 + s.rec.extra_ms
    }

    fn used_ms(&self, s: &Student, now: u64) -> u64 {
        s.rec.hold_started_elapsed.unwrap_or_else(|| self.timing.elapsed(now))
    }

    fn remaining_ms(&self, s: &Student, now: u64) -> Option<u64> {
        match self.timing.phase() {
            HostPhase::Lobby => None,
            _ => Some(self.budget_ms(s).saturating_sub(self.used_ms(s, now))),
        }
    }

    /// Past the deadline (or the end of the exam) by more than the grace period.
    fn is_overdue(&self, s: &Student, now: u64) -> bool {
        match self.timing.phase() {
            HostPhase::Lobby => false,
            HostPhase::Ended => self.timing.ended_at.is_some_and(|t| now >= t + GRACE_MS),
            HostPhase::Running | HostPhase::Paused => {
                s.rec.hold_started_elapsed.is_none() && self.used_ms(s, now) >= self.budget_ms(s) + GRACE_MS
            }
        }
    }

    fn student_phase(&self, s: &Student, now: u64) -> Phase {
        if s.rec.receipt.is_some() {
            return Phase::Submitted;
        }
        let remaining = self.remaining_ms(s, now).unwrap_or(0);
        match self.timing.phase() {
            HostPhase::Lobby => Phase::Lobby,
            HostPhase::Ended => Phase::Ended,
            HostPhase::Paused => Phase::Paused { remaining_ms: remaining, reason: PauseReason::Instructor },
            HostPhase::Running if s.rec.hold_started_elapsed.is_some() => {
                Phase::Paused { remaining_ms: remaining, reason: PauseReason::ProctorHold }
            }
            HostPhase::Running => Phase::Running { deadline: now + remaining },
        }
    }

    // -----------------------------------------------------------------------
    // Student messages
    // -----------------------------------------------------------------------

    fn send(&self, conn: ConnId, msg: HostMessage) {
        if let Some(c) = self.conns.get(&conn) {
            let _ = c.tx.send(Outgoing::Message(msg));
        }
    }

    fn send_to_student(&self, key: &str, msg: HostMessage) {
        if let Some(conn) = self.students.get(key).and_then(|s| s.conn) {
            self.send(conn, msg);
        }
    }

    fn reject(&mut self, conn: ConnId, reason: RejectReason, message: impl Into<String>) {
        self.send(conn, HostMessage::Rejected { reason, message: message.into() });
        if let Some(c) = self.conns.get(&conn) {
            let _ = c.tx.send(Outgoing::Close);
        }
    }

    fn on_message(&mut self, conn: ConnId, msg: ClientMessage, now: u64) -> Result<(), StoreError> {
        let student_key = self.conns.get(&conn).and_then(|c| c.student.clone());

        let Some(key) = student_key else {
            return match msg {
                ClientMessage::Hello { protocol, client_version, platform, identity, resume_token } => {
                    self.on_hello(conn, protocol, client_version, platform, identity, resume_token, now)
                }
                ClientMessage::Ping { client_time } => {
                    self.send(conn, HostMessage::Pong { client_time, server_time: now });
                    Ok(())
                }
                _ => {
                    self.reject(conn, RejectReason::Malformed, "Expected a hello message first.");
                    Ok(())
                }
            };
        };

        if let Some(s) = self.students.get_mut(&key) {
            s.rec.last_seen = now;
        }

        match msg {
            ClientMessage::Hello { .. } => {}
            ClientMessage::Ping { client_time } => self.send(conn, HostMessage::Pong { client_time, server_time: now }),
            ClientMessage::Sync { entries } => self.on_sync(&key, entries, now)?,
            ClientMessage::Submit { through_seq } => {
                let s = self.students.get_mut(&key).expect("student exists");
                if through_seq > s.rec.acked {
                    // Some entries are still on their way; finish once they arrive.
                    s.submit_through = Some(through_seq);
                } else {
                    self.finalize(&key, now)?;
                }
            }
            ClientMessage::AskProctor { text } => {
                let text: String = text.chars().take(2_000).collect();
                let message = ChatMessage { at: now, from_student: true, text };
                self.store.add_message(Some(&key), &message)?;
                let _ = self.events.send(HostEvent::StudentMessage { student_key: key, message });
            }
            ClientMessage::Run { request_id, question_id, files, stdin } => {
                if let Err(result) = self.queue_run(conn, &key, request_id, &question_id, files, stdin, now) {
                    self.send(conn, HostMessage::RunResult { request_id, result });
                }
            }
        }
        Ok(())
    }

    /// Check a Run request and queue it; `Err` is the answer to send right away.
    #[allow(clippy::too_many_arguments)]
    fn queue_run(
        &self,
        conn: ConnId,
        key: &str,
        request_id: u32,
        question_id: &str,
        files: Vec<deskcheck_exam_format::FileContent>,
        stdin: String,
        now: u64,
    ) -> Result<(), deskcheck_protocol::RunResult> {
        use deskcheck_protocol::RunResult::Unavailable;
        let unavailable = |reason: &str| Err(Unavailable { reason: reason.to_owned() });

        let s = self.students.get(key).expect("student exists");
        if s.rec.receipt.is_some() || s.rec.removed {
            return unavailable("Your exam has been submitted.");
        }
        if !matches!(self.student_phase(s, now), Phase::Running { .. }) {
            return unavailable("Run works while the exam is running.");
        }
        if !s.questions.iter().any(|q| q == question_id) {
            return unavailable("That question isn't on your exam.");
        }
        let Some(QuestionKind::Code(question)) = self.exam.questions.iter().find(|q| q.id == question_id).map(|q| &q.kind)
        else {
            return unavailable("That isn't a code question.");
        };
        if !question.allow_run {
            return unavailable("Running code is turned off for this question.");
        }
        let Some(runs) = &self.runs else {
            return unavailable("Your instructor's computer can't run code in this exam.");
        };
        if files.iter().map(|f| f.content.len() + f.name.len()).sum::<usize>() > MAX_RUN_SOURCE {
            return unavailable("Your code is too large to run.");
        }
        if stdin.len() > MAX_RUN_STDIN {
            return unavailable("The input is too large; keep it under 64 KB.");
        }
        let reply = self.conns.get(&conn).map(|c| c.tx.clone()).expect("the request came on this connection");
        runs.submit(key, request_id, question.clone(), files, stdin, reply)
    }

    #[allow(clippy::too_many_arguments)]
    fn on_hello(
        &mut self,
        conn: ConnId,
        protocol: u32,
        client_version: String,
        platform: Platform,
        identity: StudentIdentity,
        resume_token: Option<String>,
        now: u64,
    ) -> Result<(), StoreError> {
        if protocol != PROTOCOL_VERSION {
            self.reject(
                conn,
                RejectReason::VersionMismatch,
                format!(
                    "This version of Deskcheck ({client_version}) can't connect to your instructor's version. Install the version your instructor uses."
                ),
            );
            return Ok(());
        }
        if self.timing.phase() == HostPhase::Ended && self.timing.ended_at.is_some_and(|t| now >= t + GRACE_MS) {
            // Students who already submitted may still reconnect to see their receipt.
            let submitted = resume_token
                .as_deref()
                .and_then(|t| self.students.values().find(|s| s.rec.token == t))
                .is_some_and(|s| s.rec.receipt.is_some());
            if !submitted {
                self.reject(conn, RejectReason::SessionClosed, "This exam has ended.");
                return Ok(());
            }
        }

        let name = identity.name.trim().to_owned();
        let student_id = identity.student_id.trim().to_owned();
        if name.is_empty() || student_id.is_empty() || name.len() > 200 || student_id.len() > 100 {
            self.reject(conn, RejectReason::Malformed, "Enter your name and student ID.");
            return Ok(());
        }

        // Resume by token: the normal path after a dropped connection or restart.
        if let Some(token) = resume_token
            && let Some(key) = self.students.values().find(|s| s.rec.token == token).map(|s| s.rec.key.clone()) {
                return self.attach(conn, &key, platform, now);
            }
            // An unknown token (e.g. from a previous session) falls through to a
            // fresh join by student ID.

        let id = id_key(&student_id);
        if let Some(existing) = self.students.values_mut().find(|s| id_key(&s.rec.identity.student_id) == id) {
            if existing.rec.removed {
                let msg = "Your instructor removed you from this exam.";
                self.reject(conn, RejectReason::Removed, msg);
                return Ok(());
            }
            if existing.rec.rejoin_allowed {
                existing.rec.rejoin_allowed = false;
                existing.rec.rejoin_requested = false;
                let key = existing.rec.key.clone();
                return self.attach(conn, &key, platform, now);
            }
            existing.rec.rejoin_requested = true;
            let key = existing.rec.key.clone();
            self.persist_student(&key)?;
            self.emit_student(&key, now);
            self.reject(
                conn,
                RejectReason::AlreadyConnected,
                "Someone with this student ID has already joined. If you restarted or switched computers, ask your instructor to let you rejoin, then try again.",
            );
            return Ok(());
        }

        if let Some(roster) = &self.roster
            && !roster.contains(&id) {
                self.reject(
                    conn,
                    RejectReason::NotOnRoster,
                    "Your student ID isn't on the class list for this exam. Check it for typos, or ask your instructor.",
                );
                return Ok(());
            }

        let key = random_hex(6);
        let token = random_hex(24);
        let seed = seed_from(&token);
        let rec = StudentRecord {
            key: key.clone(),
            identity: StudentIdentity { name, student_id },
            seed,
            token,
            joined_at: now,
            platform: None,
            acked: 0,
            extra_ms: self.accommodations.get(&id).copied().unwrap_or(0),
            hold_started_elapsed: None,
            receipt: None,
            flags: 0,
            notices: 0,
            removed: false,
            rejoin_allowed: false,
            rejoin_requested: false,
            last_seen: now,
        };
        self.students.insert(
            key.clone(),
            Student {
                rec,
                questions: assigned_questions(&self.exam, seed),
                answers: BTreeMap::new(),
                current_question: None,
                conn: None,
                disconnected_at: None,
                view: None,
                submit_through: None,
            },
        );
        self.attach(conn, &key, platform, now)
    }

    fn attach(&mut self, conn: ConnId, key: &str, platform: Platform, now: u64) -> Result<(), StoreError> {
        let Some(s) = self.students.get_mut(key) else { return Ok(()) };
        if s.rec.removed {
            self.reject(conn, RejectReason::Removed, "Your instructor removed you from this exam.");
            return Ok(());
        }

        // A newer connection replaces an older one (usually a dead socket).
        let previous = s.conn.replace(conn);
        let gone_for = s.disconnected_at.take().map(|t| now.saturating_sub(t));
        s.rec.platform = Some(platform);
        s.rec.last_seen = now;
        if let Some(old) = previous.filter(|old| *old != conn)
            && let Some(c) = self.conns.get_mut(&old) {
                c.student = None;
                let _ = c.tx.send(Outgoing::Message(HostMessage::Rejected {
                    reason: RejectReason::AlreadyConnected,
                    message: "This exam was opened on another computer.".into(),
                }));
                let _ = c.tx.send(Outgoing::Close);
            }
        if let Some(c) = self.conns.get_mut(&conn) {
            c.student = Some(key.to_owned());
        }
        self.persist_student(key)?;

        if let Some(ms) = gone_for.filter(|ms| *ms >= DISCONNECT_NOTE_MS)
            && self.timing.phase() != HostPhase::Lobby {
                self.record_integrity(key, IntegrityEvent::Disconnected { duration_ms: ms.min(u32::MAX as u64) as u32 }, now)?;
            }

        let s = &self.students[key];
        let welcome = HostMessage::Welcome {
            session: self.session_info(),
            resume_token: s.rec.token.clone(),
            acked_through: s.rec.acked,
            phase: self.student_phase(s, now),
            server_time: now,
        };
        self.send(conn, welcome);
        if let Some(receipt) = s.rec.receipt.clone() {
            self.send(conn, HostMessage::Submitted { receipt });
        } else if self.timing.phase() != HostPhase::Lobby {
            self.send_exam(key);
        }
        for m in self.store.messages(None)? {
            if self.timing.phase() != HostPhase::Lobby {
                self.send(conn, HostMessage::Announcement { text: m.text, at: m.at });
            }
        }
        self.emit_student(key, now);
        Ok(())
    }

    fn session_info(&self) -> SessionInfo {
        SessionInfo {
            join_code: self.meta.join_code.clone(),
            exam_title: self.exam.title.clone(),
            course: self.exam.course.clone(),
            instructions: self.exam.instructions.clone(),
            instructor: self.meta.instructor.clone(),
            duration_minutes: self.exam.duration_minutes,
            question_count: self.exam.questions_per_student() as u32,
            blocked_apps: self.exam.settings.integrity.blocked_apps.clone(),
        }
    }

    fn send_exam(&mut self, key: &str) {
        let Some(s) = self.students.get_mut(key) else { return };
        let view = s.view.get_or_insert_with(|| student_view(&self.exam, s.rec.seed)).clone();
        let saved = s
            .answers
            .iter()
            .map(|(id, a)| SavedAnswer { question_id: id.clone(), answer: a.clone() })
            .collect();
        self.send_to_student(key, HostMessage::Exam { exam: view, saved });
    }

    fn on_sync(&mut self, key: &str, entries: Vec<JournalEntry>, now: u64) -> Result<(), StoreError> {
        let Some(s) = self.students.get(key) else { return Ok(()) };
        // Only the next entries in sequence are accepted; anything after a gap
        // is ignored and will be resent after the ack.
        let mut next = s.rec.acked + 1;
        let fresh: Vec<JournalEntry> = entries
            .into_iter()
            .filter(|e| {
                if e.seq == next {
                    next += 1;
                    true
                } else {
                    false
                }
            })
            .collect();
        if fresh.is_empty() {
            let acked = s.rec.acked;
            self.send_to_student(key, HostMessage::Ack { through: acked });
            return Ok(());
        }

        // Answers are accepted until the submission is final.
        let accepting = s.rec.receipt.is_none() && !self.is_overdue(s, now);

        self.store.append_journal(key, now, &fresh)?;
        let last = fresh.last().map_or(0, |e| e.seq);
        let mut integrity = Vec::new();
        {
            let s = self.students.get_mut(key).expect("student exists");
            for e in fresh {
                match e.body {
                    JournalBody::Answer { question_id, answer } if accepting => {
                        // Only questions this student was given; anything else
                        // is kept in the journal but never graded.
                        if s.questions.contains(&question_id) {
                            s.answers.insert(question_id, answer);
                        }
                    }
                    JournalBody::Navigate { question_id } => s.current_question = Some(question_id),
                    JournalBody::Integrity { event } => integrity.push(event),
                    _ => {}
                }
            }
            s.rec.acked = last;
        }
        for event in integrity {
            self.record_integrity(key, event, now)?;
        }
        self.persist_student(key)?;
        self.send_to_student(key, HostMessage::Ack { through: last });
        let ready = self.students.get(key).and_then(|s| s.submit_through).is_some_and(|t| last >= t);
        if ready {
            self.finalize(key, now)?;
        } else {
            self.emit_student(key, now);
        }
        Ok(())
    }

    fn record_integrity(&mut self, key: &str, event: IntegrityEvent, now: u64) -> Result<(), StoreError> {
        let assessment = assess(&event, &self.exam.settings.integrity);
        let entry = TimelineEntry { at: now, level: assessment.level, summary: assessment.summary };
        self.store.add_timeline(key, &entry)?;

        let hold = self.exam.settings.integrity.hold_on_flag
            && assessment.level == Level::Flag
            && self.timing.phase() == HostPhase::Running;
        let elapsed = self.timing.elapsed(now);
        if let Some(s) = self.students.get_mut(key) {
            match assessment.level {
                Level::Flag => s.rec.flags += 1,
                Level::Notice => s.rec.notices += 1,
                Level::Info => {}
            }
            if hold && s.rec.hold_started_elapsed.is_none() && s.rec.receipt.is_none() {
                s.rec.hold_started_elapsed = Some(elapsed);
            }
        }
        if hold {
            self.send_phase(key, now);
        }
        let _ = self.events.send(HostEvent::Timeline { student_key: key.to_owned(), entry });
        Ok(())
    }

    fn finalize(&mut self, key: &str, now: u64) -> Result<(), StoreError> {
        let Some(s) = self.students.get_mut(key) else { return Ok(()) };
        let total = s.questions.len() as u32;
        if s.rec.receipt.is_some() {
            let receipt = s.rec.receipt.clone().expect("checked");
            self.send_to_student(key, HostMessage::Submitted { receipt });
            return Ok(());
        }
        let receipt = Receipt {
            submitted_at: now,
            answers_sha256: answers_digest(s.answers.iter().map(|(k, v)| (k.as_str(), v))),
            answered: s.answers.len() as u32,
            total,
        };
        s.rec.receipt = Some(receipt.clone());
        s.rec.hold_started_elapsed = None;
        self.persist_student(key)?;
        self.send_to_student(key, HostMessage::Submitted { receipt });
        self.send_phase(key, now);
        self.emit_student(key, now);
        Ok(())
    }

    fn on_disconnect(&mut self, conn: ConnId, now: u64) {
        let Some(c) = self.conns.remove(&conn) else { return };
        if let Some(key) = c.student {
            if let Some(s) = self.students.get_mut(&key)
                && s.conn == Some(conn) {
                    s.conn = None;
                    s.disconnected_at = Some(now);
                }
            self.emit_student(&key, now);
        }
    }

    // -----------------------------------------------------------------------
    // Instructor commands
    // -----------------------------------------------------------------------

    fn on_command(&mut self, cmd: Command, now: u64) -> Result<(), CommandError> {
        match cmd {
            Command::Start => {
                if self.timing.phase() != HostPhase::Lobby {
                    return Err(CommandError::Invalid("The exam has already started."));
                }
                self.timing.phase = Some(HostPhase::Running);
                self.timing.started_at = Some(now);
                self.timing.running_since = Some(now);
                self.save_timing()?;
                let keys: Vec<String> = self.students.keys().cloned().collect();
                for key in keys {
                    self.send_phase(&key, now);
                    self.send_exam(&key);
                }
            }
            Command::Pause => {
                if self.timing.phase() != HostPhase::Running {
                    return Err(CommandError::Invalid("The exam is not running."));
                }
                self.timing.elapsed_before = self.timing.elapsed(now);
                self.timing.running_since = None;
                self.timing.phase = Some(HostPhase::Paused);
                self.save_timing()?;
                self.broadcast_phase(now);
            }
            Command::Resume => {
                if self.timing.phase() != HostPhase::Paused {
                    return Err(CommandError::Invalid("The exam is not paused."));
                }
                self.timing.running_since = Some(now);
                self.timing.phase = Some(HostPhase::Running);
                self.save_timing()?;
                self.broadcast_phase(now);
            }
            Command::End => {
                if !matches!(self.timing.phase(), HostPhase::Running | HostPhase::Paused) {
                    return Err(CommandError::Invalid("The exam is not in progress."));
                }
                self.timing.elapsed_before = self.timing.elapsed(now);
                self.timing.running_since = None;
                self.timing.phase = Some(HostPhase::Ended);
                self.timing.ended_at = Some(now);
                self.save_timing()?;
                self.broadcast_phase(now);
            }
            Command::ExtendTime { key, minutes } => {
                let s = self.students.get_mut(&key).ok_or(CommandError::UnknownStudent)?;
                if s.rec.receipt.is_some() {
                    return Err(CommandError::Invalid("That student has already submitted."));
                }
                s.rec.extra_ms += minutes as u64 * 60_000;
                self.persist_student(&key)?;
                self.send_phase(&key, now);
                self.emit_student(&key, now);
            }
            Command::Announce { text } => {
                // Students see announcements on the exam screen only. In the
                // waiting room the student app has nowhere to show them.
                if !matches!(self.timing.phase(), HostPhase::Running | HostPhase::Paused) {
                    return Err(CommandError::Invalid("Announcements can only be sent while the exam is in progress."));
                }
                let text = text.trim().to_owned();
                if text.is_empty() {
                    return Err(CommandError::Invalid("The announcement is empty."));
                }
                self.store.add_message(None, &ChatMessage { at: now, from_student: false, text: text.clone() })?;
                for s in self.students.values() {
                    if let Some(conn) = s.conn {
                        self.send(conn, HostMessage::Announcement { text: text.clone(), at: now });
                    }
                }
            }
            Command::Reply { key, text } => {
                if !self.students.contains_key(&key) {
                    return Err(CommandError::UnknownStudent);
                }
                let message = ChatMessage { at: now, from_student: false, text: text.clone() };
                self.store.add_message(Some(&key), &message)?;
                self.send_to_student(&key, HostMessage::ProctorReply { text, at: now });
                let _ = self.events.send(HostEvent::StudentMessage { student_key: key, message });
            }
            Command::ReleaseHold { key } => {
                let elapsed = self.timing.elapsed(now);
                let s = self.students.get_mut(&key).ok_or(CommandError::UnknownStudent)?;
                let Some(started) = s.rec.hold_started_elapsed.take() else {
                    return Err(CommandError::Invalid("That student is not on hold."));
                };
                // The held student's clock was stopped: give back the time.
                s.rec.extra_ms += elapsed.saturating_sub(started);
                self.persist_student(&key)?;
                self.send_phase(&key, now);
                self.emit_student(&key, now);
            }
            Command::Remove { key } => {
                let s = self.students.get_mut(&key).ok_or(CommandError::UnknownStudent)?;
                s.rec.removed = true;
                let conn = s.conn.take();
                self.persist_student(&key)?;
                if let Some(conn) = conn {
                    self.reject(conn, RejectReason::Removed, "Your instructor removed you from this exam.");
                }
                self.emit_student(&key, now);
            }
            Command::AllowRejoin { key } => {
                let s = self.students.get_mut(&key).ok_or(CommandError::UnknownStudent)?;
                s.rec.rejoin_allowed = true;
                s.rec.rejoin_requested = false;
                self.persist_student(&key)?;
                self.emit_student(&key, now);
            }
        }
        let _ = self.events.send(HostEvent::Session {
            phase: self.timing.phase(),
            remaining_ms: self.base_remaining(now),
        });
        Ok(())
    }

    fn save_timing(&self) -> Result<(), StoreError> {
        self.store.put_meta("timing", &self.timing)
    }

    fn send_phase(&self, key: &str, now: u64) {
        if let Some(s) = self.students.get(key) {
            self.send_to_student(key, HostMessage::Phase { phase: self.student_phase(s, now) });
        }
    }

    fn broadcast_phase(&self, now: u64) {
        for key in self.students.keys() {
            self.send_phase(key, now);
        }
    }

    // -----------------------------------------------------------------------
    // Views for the instructor
    // -----------------------------------------------------------------------

    fn base_remaining(&self, now: u64) -> Option<u64> {
        match self.timing.phase() {
            HostPhase::Lobby => None,
            _ => Some((self.exam.duration_minutes as u64 * 60_000).saturating_sub(self.timing.elapsed(now))),
        }
    }

    fn summary(&self, s: &Student, now: u64) -> StudentSummary {
        let status = if s.rec.removed {
            StudentStatus::Removed
        } else if s.rec.receipt.is_some() {
            StudentStatus::Submitted
        } else if s.conn.is_none() {
            StudentStatus::Offline
        } else if s.rec.hold_started_elapsed.is_some() {
            StudentStatus::Held
        } else if self.timing.phase() == HostPhase::Lobby {
            StudentStatus::Lobby
        } else {
            StudentStatus::Working
        };
        StudentSummary {
            key: s.rec.key.clone(),
            name: s.rec.identity.name.clone(),
            student_id: s.rec.identity.student_id.clone(),
            status,
            answered: s.answers.len() as u32,
            current_question: s.current_question.clone(),
            last_seen: s.rec.last_seen,
            flags: s.rec.flags,
            notices: s.rec.notices,
            extra_minutes: (s.rec.extra_ms / 60_000) as u32,
            remaining_ms: if s.rec.receipt.is_some() { None } else { self.remaining_ms(s, now) },
            platform: s.rec.platform.clone(),
            submitted_at: s.rec.receipt.as_ref().map(|r| r.submitted_at),
            rejoin_requested: s.rec.rejoin_requested,
        }
    }

    fn emit_student(&self, key: &str, now: u64) {
        if let Some(s) = self.students.get(key) {
            let _ = self.events.send(HostEvent::Student { student: self.summary(s, now) });
        }
    }

    pub fn snapshot(&self, now: u64) -> SessionSnapshot {
        let mut students: Vec<&Student> = self.students.values().collect();
        students.sort_by_key(|a| a.rec.identity.name.to_lowercase());
        SessionSnapshot {
            join_code: self.meta.join_code.clone(),
            exam_title: self.exam.title.clone(),
            course: self.exam.course.clone(),
            duration_minutes: self.exam.duration_minutes,
            phase: self.timing.phase(),
            remaining_ms: self.base_remaining(now),
            started_at: self.timing.started_at,
            questions: self
                .exam
                .questions
                .iter()
                .map(|q| QuestionSummary {
                    id: q.id.clone(),
                    title: q.title.clone(),
                    kind: q.kind.type_name().to_owned(),
                    points: q.points,
                })
                .collect(),
            questions_per_student: self.exam.questions_per_student() as u32,
            students: students.into_iter().map(|s| self.summary(s, now)).collect(),
            lan_addresses: self.meta.lan_addresses.clone(),
            port: self.meta.port,
        }
    }

    pub fn exam(&self) -> &Exam {
        &self.exam
    }

    pub fn detail(&self, key: &str, now: u64) -> Option<StudentDetail> {
        let s = self.students.get(key)?;
        Some(StudentDetail {
            summary: self.summary(s, now),
            questions: s.questions.clone(),
            answers: s
                .answers
                .iter()
                .map(|(id, a)| QuestionAnswer { question_id: id.clone(), answer: a.clone() })
                .collect(),
            timeline: self.store.timeline(key).unwrap_or_default(),
            messages: self.store.messages(Some(key)).unwrap_or_default(),
        })
    }

    /// How student `key` wrote their answer to `question_id` (`file` is the
    /// code file, or empty for a written answer). `None` when there's no such
    /// student, they weren't given the question, or it has no typed answer.
    pub fn replay(&self, key: &str, question_id: &str, file: &str) -> Option<EditReplay> {
        let s = self.students.get(key)?;
        if !s.questions.iter().any(|q| q == question_id) {
            return None;
        }
        let question = self.exam.question(question_id)?;
        let journal = match self.store.journal(key) {
            Ok(journal) => journal,
            Err(e) => {
                tracing::error!(error = %e, "couldn't read a student's journal");
                return None;
            }
        };
        crate::replay::build(question, file, &journal, &self.exam.settings.integrity)
    }

    fn persist_student(&self, key: &str) -> Result<(), StoreError> {
        match self.students.get(key) {
            Some(s) => self.store.put_student(key, &s.rec),
            None => Ok(()),
        }
    }

    #[cfg(test)]
    pub(crate) fn student_answers(&self, key: &str) -> Option<&BTreeMap<String, Answer>> {
        self.students.get(key).map(|s| &s.answers)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CommandError {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("No student with that key.")]
    UnknownStudent,
    #[error(transparent)]
    Store(#[from] StoreError),
}
