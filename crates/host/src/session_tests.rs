//! Session state machine tests, driven with a fake clock and in-memory
//! connections.

use std::collections::HashMap;

use deskcheck_exam_format::{Answer, Exam, SAMPLE_EXAM, parse_exam};
use deskcheck_protocol::*;
use tokio::sync::{broadcast, mpsc, oneshot};

use crate::session::*;
use crate::store::Store;
use crate::types::*;

const T0: u64 = 1_700_000_000_000;
const MIN: u64 = 60_000;

struct Harness {
    session: Session,
    now: u64,
    outboxes: HashMap<ConnId, mpsc::UnboundedReceiver<Outgoing>>,
    events: broadcast::Receiver<HostEvent>,
}

fn sample_exam() -> Exam {
    parse_exam(SAMPLE_EXAM).unwrap().exam
}

fn platform() -> Platform {
    Platform { os: "macos".into(), os_version: "26".into(), arch: "aarch64".into() }
}

fn meta() -> SessionMeta {
    SessionMeta { instructor: "Dr. Turing".into(), join_code: "K7M4QX".into(), port: 47820, lan_addresses: vec![] }
}

impl Harness {
    fn new(exam: Exam) -> Self {
        Self::with_store(exam, Store::in_memory().unwrap())
    }

    fn with_store(exam: Exam, store: Store) -> Self {
        let (tx, events) = broadcast::channel(4096);
        let session = Session::create(exam, meta(), store, tx).unwrap();
        Self { session, now: T0, outboxes: HashMap::new(), events }
    }

    /// Move the clock forward the way real time passes: in small steps, with
    /// every connected client pinging as the real client does.
    fn advance(&mut self, ms: u64) {
        let target = self.now + ms;
        while self.now < target {
            self.now = (self.now + 5_000).min(target);
            let conns: Vec<ConnId> = self.outboxes.keys().copied().collect();
            for conn in conns {
                self.send(conn, ClientMessage::Ping { client_time: self.now });
            }
            self.session.tick(self.now);
        }
    }

    fn connect(&mut self, conn: ConnId) {
        let (tx, rx) = mpsc::unbounded_channel();
        self.outboxes.insert(conn, rx);
        self.session.handle(Input::Connected { conn, tx }, self.now);
    }

    fn disconnect(&mut self, conn: ConnId) {
        self.session.handle(Input::Disconnected { conn }, self.now);
        self.outboxes.remove(&conn);
    }

    fn send(&mut self, conn: ConnId, msg: ClientMessage) {
        self.session.handle(Input::Message { conn, msg }, self.now);
    }

    fn drain(&mut self, conn: ConnId) -> Vec<HostMessage> {
        let mut out = Vec::new();
        if let Some(rx) = self.outboxes.get_mut(&conn) {
            while let Ok(o) = rx.try_recv() {
                if let Outgoing::Message(m) = o {
                    out.push(m);
                }
            }
        }
        out
    }

    fn hello(&mut self, conn: ConnId, name: &str, id: &str, token: Option<String>) -> Vec<HostMessage> {
        self.connect(conn);
        self.send(
            conn,
            ClientMessage::Hello {
                protocol: PROTOCOL_VERSION,
                client_version: "test".into(),
                platform: platform(),
                identity: StudentIdentity { name: name.into(), student_id: id.into() },
                resume_token: token,
            },
        );
        self.drain(conn)
    }

    fn command(&mut self, cmd: Command) -> Result<(), String> {
        let (tx, rx) = oneshot::channel();
        self.session.handle(Input::Command { cmd, reply: tx }, self.now);
        rx.blocking_recv().unwrap()
    }

    fn snapshot(&self) -> SessionSnapshot {
        self.session.snapshot(self.now)
    }

    fn student(&self, id: &str) -> StudentSummary {
        self.snapshot().students.into_iter().find(|s| s.student_id == id).expect("student exists")
    }

    fn sync(&mut self, conn: ConnId, entries: Vec<(u64, JournalBody)>) -> Vec<HostMessage> {
        let now = self.now;
        let entries = entries.into_iter().map(|(seq, body)| JournalEntry { seq, at: now, body }).collect();
        self.send(conn, ClientMessage::Sync { entries });
        self.drain(conn)
    }
}

fn token_of(msgs: &[HostMessage]) -> String {
    msgs.iter()
        .find_map(|m| match m {
            HostMessage::Welcome { resume_token, .. } => Some(resume_token.clone()),
            _ => None,
        })
        .expect("welcome")
}

fn phase_of(msgs: &[HostMessage]) -> Option<Phase> {
    msgs.iter().rev().find_map(|m| match m {
        HostMessage::Welcome { phase, .. } | HostMessage::Phase { phase } => Some(phase.clone()),
        _ => None,
    })
}

fn answer(text: &str) -> JournalBody {
    JournalBody::Answer { question_id: "trace-output".into(), answer: Answer::Text { text: text.into() } }
}

#[test]
fn questions_are_only_sent_once_the_exam_starts() {
    let mut h = Harness::new(sample_exam());
    let msgs = h.hello(1, "Ada Lovelace", "cwid001", None);
    assert_eq!(phase_of(&msgs), Some(Phase::Lobby));
    assert!(!msgs.iter().any(|m| matches!(m, HostMessage::Exam { .. })), "no questions in the lobby");
    assert_eq!(h.student("cwid001").status, StudentStatus::Lobby);

    h.command(Command::Start).unwrap();
    let msgs = h.drain(1);
    assert_eq!(phase_of(&msgs), Some(Phase::Running { deadline: T0 + 50 * MIN }));
    let exam = msgs.iter().find_map(|m| match m {
        HostMessage::Exam { exam, .. } => Some(exam),
        _ => None,
    });
    assert_eq!(exam.expect("exam sent on start").questions.len(), 7);
    assert_eq!(h.student("cwid001").status, StudentStatus::Working);
}

#[test]
fn announcements_are_only_sent_during_the_exam() {
    let mut h = Harness::new(sample_exam());
    h.hello(1, "Ada Lovelace", "cwid001", None);
    assert!(h.command(Command::Announce { text: "Starting soon".into() }).is_err());

    h.command(Command::Start).unwrap();
    h.drain(1);
    h.command(Command::Announce { text: "Question 3 has a typo".into() }).unwrap();
    let msgs = h.drain(1);
    assert!(msgs.iter().any(|m| matches!(m, HostMessage::Announcement { text, .. } if text == "Question 3 has a typo")));

    h.command(Command::End).unwrap();
    assert!(h.command(Command::Announce { text: "Too late".into() }).is_err());
}

#[test]
fn journal_entries_are_acked_once_and_in_order() {
    let mut h = Harness::new(sample_exam());
    h.hello(1, "Ada", "a1", None);
    h.command(Command::Start).unwrap();
    h.drain(1);

    let msgs = h.sync(1, vec![(1, answer("12")), (2, answer("13"))]);
    assert!(msgs.contains(&HostMessage::Ack { through: 2 }));
    assert_eq!(h.student("a1").answered, 1);

    // A resend of old entries plus a gap: nothing new is accepted.
    let msgs = h.sync(1, vec![(2, answer("x")), (4, answer("y"))]);
    assert!(msgs.contains(&HostMessage::Ack { through: 2 }));

    let key = h.student("a1").key;
    assert_eq!(
        h.session.student_answers(&key).unwrap()["trace-output"],
        Answer::Text { text: "13".into() },
        "the resent and out-of-order entries were ignored"
    );
}

#[test]
fn reconnecting_with_the_token_resumes_with_saved_answers() {
    let mut h = Harness::new(sample_exam());
    let token = token_of(&h.hello(1, "Ada", "a1", None));
    h.command(Command::Start).unwrap();
    h.sync(1, vec![(1, answer("13"))]);
    h.disconnect(1);
    assert_eq!(h.student("a1").status, StudentStatus::Offline);

    h.advance(8_000);
    let msgs = h.hello(2, "Ada", "a1", Some(token.clone()));
    let welcome = msgs.iter().find_map(|m| match m {
        HostMessage::Welcome { acked_through, resume_token, .. } => Some((*acked_through, resume_token.clone())),
        _ => None,
    });
    assert_eq!(welcome, Some((1, token)));
    let saved = msgs.iter().find_map(|m| match m {
        HostMessage::Exam { saved, .. } => Some(saved.clone()),
        _ => None,
    });
    assert_eq!(saved.unwrap().len(), 1);
    assert_eq!(h.student("a1").status, StudentStatus::Working);

    // The 8-second gap shows on the timeline.
    let timeline: Vec<_> = std::iter::from_fn(|| h.events.try_recv().ok())
        .filter_map(|e| match e {
            HostEvent::Timeline { entry, .. } => Some(entry.summary),
            _ => None,
        })
        .collect();
    assert!(timeline.iter().any(|s| s.contains("Lost connection for 8.0 s")), "{timeline:?}");
}

#[test]
fn a_second_computer_cannot_take_over_without_the_instructor() {
    let mut h = Harness::new(sample_exam());
    h.hello(1, "Ada", "a1", None);
    let msgs = h.hello(2, "Not Ada", "A1 ", None);
    assert!(matches!(
        msgs.last(),
        Some(HostMessage::Rejected { reason: RejectReason::AlreadyConnected, .. })
    ));
    assert!(h.student("a1").rejoin_requested);

    let key = h.student("a1").key;
    h.command(Command::AllowRejoin { key }).unwrap();
    let msgs = h.hello(3, "Ada", "a1", None);
    assert!(matches!(msgs.first(), Some(HostMessage::Welcome { .. })));
    // The old connection is told it was replaced.
    assert!(matches!(
        h.drain(1).last(),
        Some(HostMessage::Rejected { reason: RejectReason::AlreadyConnected, .. })
    ));
}

#[test]
fn roster_limits_who_can_join() {
    let mut h = Harness::new(sample_exam());
    h.session.set_roster(Some(vec!["CWID001".into()])).unwrap();
    let msgs = h.hello(1, "Eve", "cwid999", None);
    assert!(matches!(msgs.last(), Some(HostMessage::Rejected { reason: RejectReason::NotOnRoster, .. })));
    let msgs = h.hello(2, "Ada", "cwid001", None);
    assert!(matches!(msgs.first(), Some(HostMessage::Welcome { .. })));
}

#[test]
fn pausing_stops_the_clock() {
    let mut h = Harness::new(sample_exam());
    h.hello(1, "Ada", "a1", None);
    h.command(Command::Start).unwrap();
    h.advance(10 * MIN);
    h.command(Command::Pause).unwrap();
    assert_eq!(
        phase_of(&h.drain(1)),
        Some(Phase::Paused { remaining_ms: 40 * MIN, reason: PauseReason::Instructor })
    );
    h.advance(30 * MIN);
    h.command(Command::Resume).unwrap();
    assert_eq!(phase_of(&h.drain(1)), Some(Phase::Running { deadline: h.now + 40 * MIN }));
}

#[test]
fn time_running_out_finalizes_after_the_grace_period() {
    let mut h = Harness::new(sample_exam());
    h.hello(1, "Ada", "a1", None);
    h.command(Command::Start).unwrap();
    h.sync(1, vec![(1, answer("13"))]);

    h.advance(50 * MIN + 5_000);
    // In-flight answers within the grace period still count.
    h.sync(1, vec![(2, answer("14"))]);
    assert!(h.student("a1").submitted_at.is_none());

    h.advance(GRACE_MS);
    let msgs = h.drain(1);
    let receipt = msgs.iter().find_map(|m| match m {
        HostMessage::Submitted { receipt } => Some(receipt.clone()),
        _ => None,
    });
    let receipt = receipt.expect("auto-submitted");
    let key = h.student("a1").key;
    let expected = answers_digest(h.session.student_answers(&key).unwrap().iter().map(|(k, v)| (k.as_str(), v)));
    assert_eq!(receipt.answers_sha256, expected);
    assert_eq!(h.student("a1").status, StudentStatus::Submitted);

    // Late entries are acknowledged (so the client stops resending) but not applied.
    h.sync(1, vec![(3, answer("15"))]);
    assert_eq!(h.session.student_answers(&key).unwrap()["trace-output"], Answer::Text { text: "14".into() });
}

#[test]
fn extra_time_moves_one_students_deadline() {
    let mut h = Harness::new(sample_exam());
    h.hello(1, "Ada", "a1", None);
    h.hello(2, "Bob", "b2", None);
    h.command(Command::Start).unwrap();
    h.drain(1);
    h.drain(2);
    let key = h.student("a1").key;
    h.command(Command::ExtendTime { key, minutes: 25 }).unwrap();
    assert_eq!(phase_of(&h.drain(1)), Some(Phase::Running { deadline: T0 + 75 * MIN }));
    assert!(h.drain(2).is_empty(), "other students are unaffected");

    h.advance(50 * MIN + GRACE_MS);
    assert_eq!(h.student("b2").status, StudentStatus::Submitted);
    assert_eq!(h.student("a1").status, StudentStatus::Working);
}

#[test]
fn saved_accommodations_apply_when_a_student_joins() {
    let mut h = Harness::new(sample_exam());
    h.session.set_accommodations([("A1".to_owned(), 25)].into_iter().collect()).unwrap();
    h.hello(1, "Ada", " a1 ", None);
    h.hello(2, "Bob", "b2", None);
    h.command(Command::Start).unwrap();
    assert_eq!(phase_of(&h.drain(1)), Some(Phase::Running { deadline: T0 + 75 * MIN }));
    assert_eq!(phase_of(&h.drain(2)), Some(Phase::Running { deadline: T0 + 50 * MIN }));
}

#[test]
fn hold_on_flag_pauses_one_student_and_gives_the_time_back() {
    let mut exam = sample_exam();
    exam.settings.integrity.hold_on_flag = true;
    let mut h = Harness::new(exam);
    h.hello(1, "Ada", "a1", None);
    h.command(Command::Start).unwrap();
    h.advance(5 * MIN);
    h.drain(1);

    let away = IntegrityEvent::Absence { duration_ms: 20_000, apps: vec!["chrome.exe".into()], keyboard: true, pointer: true };
    let msgs = h.sync(1, vec![(1, JournalBody::Integrity { event: away })]);
    assert_eq!(
        phase_of(&msgs),
        Some(Phase::Paused { remaining_ms: 45 * MIN, reason: PauseReason::ProctorHold })
    );
    assert_eq!(h.student("a1").status, StudentStatus::Held);
    assert_eq!(h.student("a1").flags, 1);

    h.advance(3 * MIN);
    let key = h.student("a1").key;
    h.command(Command::ReleaseHold { key }).unwrap();
    assert_eq!(phase_of(&h.drain(1)), Some(Phase::Running { deadline: h.now + 45 * MIN }));
}

#[test]
fn a_brief_notification_is_not_flagged() {
    let mut h = Harness::new(sample_exam());
    h.hello(1, "Ada", "a1", None);
    h.command(Command::Start).unwrap();
    let banner = IntegrityEvent::Absence {
        duration_ms: 700,
        apps: vec!["com.apple.notificationcenterui".into()],
        keyboard: false,
        pointer: false,
    };
    h.sync(1, vec![(1, JournalBody::Integrity { event: banner })]);
    let s = h.student("a1");
    assert_eq!((s.flags, s.notices), (0, 0));
}

#[test]
fn ending_the_exam_collects_everyone() {
    let mut h = Harness::new(sample_exam());
    h.hello(1, "Ada", "a1", None);
    h.hello(2, "Bob", "b2", None);
    h.command(Command::Start).unwrap();
    h.send(1, ClientMessage::Submit { through_seq: 0 });
    h.advance(MIN);
    h.command(Command::End).unwrap();
    assert_eq!(phase_of(&h.drain(2)), Some(Phase::Ended));
    h.advance(GRACE_MS);
    assert!(h.snapshot().students.iter().all(|s| s.status == StudentStatus::Submitted));

    // Late joiners are turned away.
    let msgs = h.hello(3, "Late", "c3", None);
    assert!(matches!(msgs.last(), Some(HostMessage::Rejected { reason: RejectReason::SessionClosed, .. })));
}

#[test]
fn session_survives_an_instructor_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.sqlite");
    let token;
    {
        let mut h = Harness::with_store(sample_exam(), Store::open(&path).unwrap());
        token = token_of(&h.hello(1, "Ada", "a1", None));
        h.command(Command::Start).unwrap();
        h.sync(1, vec![(1, answer("13"))]);
        h.advance(4 * MIN);
    }

    let (tx, _rx) = broadcast::channel(16);
    let mut session = Session::restore(meta(), Store::open(&path).unwrap(), tx).unwrap();
    let now = T0 + 6 * MIN;
    let (otx, mut orx) = mpsc::unbounded_channel();
    session.handle(Input::Connected { conn: 9, tx: otx }, now);
    session.handle(
        Input::Message {
            conn: 9,
            msg: ClientMessage::Hello {
                protocol: PROTOCOL_VERSION,
                client_version: "test".into(),
                platform: platform(),
                identity: StudentIdentity { name: "Ada".into(), student_id: "a1".into() },
                resume_token: Some(token),
            },
        },
        now,
    );
    let mut msgs = Vec::new();
    while let Ok(Outgoing::Message(m)) = orx.try_recv() {
        msgs.push(m);
    }
    match &msgs[0] {
        HostMessage::Welcome { acked_through, phase, .. } => {
            assert_eq!(*acked_through, 1);
            // The clock kept running while the instructor's app was closed.
            assert_eq!(*phase, Phase::Running { deadline: T0 + 50 * MIN });
        }
        other => panic!("expected welcome, got {other:?}"),
    }
    let saved = msgs.iter().find_map(|m| match m {
        HostMessage::Exam { saved, .. } => Some(saved.len()),
        _ => None,
    });
    assert_eq!(saved, Some(1));
}

#[test]
fn wrong_protocol_version_is_refused_with_an_explanation() {
    let mut h = Harness::new(sample_exam());
    h.connect(1);
    h.send(
        1,
        ClientMessage::Hello {
            protocol: PROTOCOL_VERSION + 1,
            client_version: "9.9".into(),
            platform: platform(),
            identity: StudentIdentity { name: "Ada".into(), student_id: "a1".into() },
            resume_token: None,
        },
    );
    assert!(matches!(h.drain(1).last(), Some(HostMessage::Rejected { reason: RejectReason::VersionMismatch, .. })));
}

#[test]
fn messages_before_hello_are_rejected() {
    let mut h = Harness::new(sample_exam());
    h.connect(1);
    h.send(1, ClientMessage::Submit { through_seq: 0 });
    assert!(matches!(h.drain(1).last(), Some(HostMessage::Rejected { reason: RejectReason::Malformed, .. })));
}

#[test]
fn submit_waits_for_entries_still_in_flight() {
    let mut h = Harness::new(sample_exam());
    h.hello(1, "Ada", "a1", None);
    h.command(Command::Start).unwrap();
    h.send(1, ClientMessage::Submit { through_seq: 2 });
    assert!(h.student("a1").submitted_at.is_none(), "entries 1 and 2 haven't arrived");
    let msgs = h.sync(1, vec![(1, answer("12")), (2, answer("13"))]);
    let receipt = msgs.iter().find_map(|m| match m {
        HostMessage::Submitted { receipt } => Some(receipt.clone()),
        _ => None,
    });
    assert_eq!(receipt.expect("submitted after the entries arrived").answered, 1);
}

/// The sample exam with its first three questions in a pool, of which each
/// student gets one.
fn pooled_exam() -> Exam {
    let mut exam = sample_exam();
    exam.pools = vec![deskcheck_exam_format::QuestionPool { id: "warm-up".into(), pick: 1 }];
    for q in &mut exam.questions[..3] {
        q.pool = Some("warm-up".into());
    }
    exam
}

fn exam_of(msgs: &[HostMessage]) -> Vec<String> {
    msgs.iter()
        .find_map(|m| match m {
            HostMessage::Exam { exam, .. } => Some(exam.questions.iter().map(|q| q.id.clone()).collect()),
            _ => None,
        })
        .expect("exam sent")
}

#[test]
fn pooled_questions_are_assigned_per_student_and_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.sqlite");
    let mut given = Vec::new();
    {
        let mut h = Harness::with_store(pooled_exam(), Store::open(&path).unwrap());
        for i in 0..12 {
            h.hello(i, &format!("Student {i}"), &format!("s{i}"), None);
        }
        h.command(Command::Start).unwrap();
        assert_eq!(h.snapshot().questions_per_student, 5);
        assert_eq!(h.snapshot().questions.len(), 7, "the instructor still sees every question");
        for i in 0..12 {
            let sent = exam_of(&h.drain(i));
            assert_eq!(sent.len(), 5, "{sent:?}");
            let key = h.student(&format!("s{i}")).key;
            let detail = h.session.detail(&key, h.now).unwrap();
            assert_eq!(detail.questions, sent, "the instructor sees what the student got");
            given.push((key, sent));
        }
        let first_questions: std::collections::HashSet<_> = given.iter().map(|(_, q)| q[0].clone()).collect();
        assert!(first_questions.len() > 1, "students should get different pool questions");
    }

    let (tx, _rx) = broadcast::channel(16);
    let session = Session::restore(meta(), Store::open(&path).unwrap(), tx).unwrap();
    for (key, sent) in &given {
        assert_eq!(&session.detail(key, T0).unwrap().questions, sent, "same questions after a restart");
    }
}

#[test]
fn answers_to_questions_a_student_was_not_given_are_ignored() {
    let mut h = Harness::new(pooled_exam());
    h.hello(1, "Ada", "a1", None);
    h.command(Command::Start).unwrap();
    let sent = exam_of(&h.drain(1));
    let not_given = pooled_exam().questions.into_iter().find(|q| !sent.contains(&q.id)).unwrap().id;
    let true_ = |id: &str| JournalBody::Answer { question_id: id.into(), answer: Answer::Boolean { value: true } };

    h.sync(1, vec![(1, true_(&not_given)), (2, answer("13"))]);
    let key = h.student("a1").key;
    let answers = h.session.student_answers(&key).unwrap();
    assert!(!answers.contains_key(&not_given));
    assert!(answers.contains_key("trace-output"));

    h.send(1, ClientMessage::Submit { through_seq: 2 });
    let receipt = h.drain(1).into_iter().find_map(|m| match m {
        HostMessage::Submitted { receipt } => Some(receipt),
        _ => None,
    });
    assert_eq!(receipt.map(|r| (r.answered, r.total)), Some((1, 5)), "out of this student's questions");
}

#[test]
fn replay_comes_from_the_students_journal() {
    let mut h = Harness::new(pooled_exam());
    h.hello(1, "Ada", "a1", None);
    h.command(Command::Start).unwrap();
    let sent = exam_of(&h.drain(1));
    let typed = |offset, text: &str| TextChange { at: T0, offset, deleted: 0, text: text.into(), source: None };
    h.sync(
        1,
        vec![
            (1, JournalBody::Edits { question_id: "trace-output".into(), file: String::new(), changes: vec![typed(0, "1")] }),
            (2, JournalBody::Edits { question_id: "trace-output".into(), file: String::new(), changes: vec![typed(1, "3")] }),
            (3, answer("13")),
        ],
    );
    let key = h.student("a1").key;
    let replay = h.session.replay(&key, "trace-output", "").expect("a replay");
    assert!(replay.edits_recorded);
    assert_eq!(replay.steps.iter().map(|s| s.text.as_str()).collect::<String>(), "13");

    let not_given = pooled_exam().questions.into_iter().find(|q| !sent.contains(&q.id)).unwrap().id;
    assert!(h.session.replay(&key, &not_given, "").is_none());
    assert!(h.session.replay("nobody", "trace-output", "").is_none());
}
