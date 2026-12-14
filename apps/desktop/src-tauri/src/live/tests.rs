//! The student client against a real host on localhost.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use deskcheck_exam_format::{Answer, SAMPLE_EXAM, parse_exam};
use deskcheck_host::{Command, HostConfig, HostHandle, StudentStatus};
use deskcheck_protocol::{HostMessage, JournalBody, Phase};
use tokio::sync::{mpsc, oneshot};

use super::client::{Client, Cmd, LinkState, LiveEvent};
use super::journal::{LocalJournal, SavedSession};

async fn host(dir: &Path, port: u16, new: bool) -> HostHandle {
    host_with_relay(dir, port, new, None).await
}

async fn host_with_relay(dir: &Path, port: u16, new: bool, relay: Option<deskcheck_host::RelayConfig>) -> HostHandle {
    deskcheck_host::start(HostConfig {
        session_dir: dir.to_owned(),
        exam: new.then(|| parse_exam(SAMPLE_EXAM).unwrap().exam),
        instructor: "Dr. Hopper".into(),
        port,
        advertise: false,
        roster: None,
        accommodations: None,
        runner: None,
        relay,
    })
    .await
    .unwrap()
}

struct Student {
    cmds: mpsc::UnboundedSender<Cmd>,
    events: mpsc::UnboundedReceiver<LiveEvent>,
}

fn student(journal_path: &Path, code: &str, port: u16) -> Student {
    student_via(journal_path, code, format!("127.0.0.1:{port}"), None)
}

fn student_via(journal_path: &Path, code: &str, address: String, relay: Option<String>) -> Student {
    let journal = LocalJournal::open(journal_path).unwrap();
    let session = journal.session().unwrap().unwrap_or(SavedSession {
        code: code.into(),
        name: "Grace".into(),
        student_id: "g1".into(),
        address: None,
        relay: None,
        token: None,
        exam_title: None,
        started: false,
        acked: 0,
    });
    let resumed = session.token.is_some();
    let (etx, events) = mpsc::unbounded_channel();
    let emit = Arc::new(move |e: LiveEvent| {
        let _ = etx.send(e);
    });
    let mut client = Client::new(emit, journal, session, Some(address), relay).without_mdns();
    if resumed {
        client.note_restart();
    }
    let (cmds, rx) = mpsc::unbounded_channel();
    tokio::spawn(client.run(rx));
    Student { cmds, events }
}

impl Student {
    async fn wait<T>(&mut self, mut f: impl FnMut(LiveEvent) -> Option<T>) -> T {
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let e = self.events.recv().await.expect("client running");
                if let Some(v) = f(e) {
                    return v;
                }
            }
        })
        .await
        .expect("timed out waiting for the client")
    }

    async fn journal(&self, body: JournalBody) {
        let (reply, rx) = oneshot::channel();
        self.cmds.send(Cmd::Journal { bodies: vec![body], reply: Some(reply) }).unwrap();
        rx.await.unwrap().unwrap();
    }

    async fn saved(&mut self) {
        self.wait(|e| matches!(e, LiveEvent::Status { unsaved: 0, last_saved_at: Some(_), .. }).then_some(())).await;
    }
}

fn answer(text: &str) -> JournalBody {
    JournalBody::Answer { question_id: "trace-output".into(), answer: Answer::Text { text: text.into() } }
}

fn exam_saved(e: LiveEvent) -> Option<Vec<(String, Answer)>> {
    match e {
        LiveEvent::Host { message: HostMessage::Exam { saved, .. } } => {
            Some(saved.into_iter().map(|s| (s.question_id, s.answer)).collect())
        }
        _ => None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn join_answer_and_submit() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(&dir.path().join("host"), 0, true).await;
    let mut s = student(&dir.path().join("student.sqlite"), host.join_code(), host.port());

    let phase = s
        .wait(|e| match e {
            LiveEvent::Host { message: HostMessage::Welcome { phase, .. } } => Some(phase),
            _ => None,
        })
        .await;
    assert_eq!(phase, Phase::Lobby);

    host.command(Command::Start).await.unwrap().unwrap();
    s.wait(exam_saved).await;
    s.journal(answer("13")).await;
    s.saved().await;

    s.cmds.send(Cmd::Submit).unwrap();
    let receipt = s
        .wait(|e| match e {
            LiveEvent::Host { message: HostMessage::Submitted { receipt } } => Some(receipt),
            _ => None,
        })
        .await;
    assert_eq!(receipt.answered, 1);
    let snapshot = host.snapshot().await.unwrap();
    assert_eq!(snapshot.students[0].status, StudentStatus::Submitted);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restarted_student_app_resumes_where_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("student.sqlite");
    let host = host(&dir.path().join("host"), 0, true).await;
    {
        let mut s = student(&journal, host.join_code(), host.port());
        s.wait(|e| matches!(e, LiveEvent::Host { message: HostMessage::Welcome { .. } }).then_some(())).await;
        host.command(Command::Start).await.unwrap().unwrap();
        s.wait(exam_saved).await;
        s.journal(answer("13")).await;
        s.saved().await;
        // Dropping the command channel stops the client, like quitting the app.
    }

    let mut s = student(&journal, host.join_code(), host.port());
    let saved = s.wait(exam_saved).await;
    assert_eq!(saved, vec![("trace-output".into(), Answer::Text { text: "13".into() })]);

    let snapshot = host.snapshot().await.unwrap();
    assert_eq!(snapshot.students.len(), 1, "rejoined as the same student");
    s.saved().await;
    let detail = host.detail(snapshot.students[0].key.clone()).await.unwrap().unwrap();
    assert!(
        detail.timeline.iter().any(|t| t.summary.to_lowercase().contains("restart")),
        "the restart is on the timeline: {:?}",
        detail.timeline
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn work_done_while_the_host_is_down_arrives_when_it_returns() {
    let dir = tempfile::tempdir().unwrap();
    let host_dir = dir.path().join("host");
    let first = host(&host_dir, 0, true).await;
    let (code, port) = (first.join_code().to_owned(), first.port());
    let mut s = student(&dir.path().join("student.sqlite"), &code, port);
    s.wait(|e| matches!(e, LiveEvent::Host { message: HostMessage::Welcome { .. } }).then_some(())).await;
    first.command(Command::Start).await.unwrap().unwrap();
    s.wait(exam_saved).await;

    // The instructor's app quits mid-exam.
    first.shutdown();
    s.wait(|e| matches!(e, LiveEvent::Status { connection: LinkState::Reconnecting, .. }).then_some(())).await;
    s.journal(answer("13")).await;
    s.wait(|e| matches!(e, LiveEvent::Status { unsaved: 1, .. }).then_some(())).await;

    // It comes back with the same session.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let second = host(&host_dir, port, false).await;
    assert_eq!(second.join_code(), code);
    assert_eq!(second.port(), port);
    s.saved().await;

    let snapshot = second.snapshot().await.unwrap();
    assert_eq!(snapshot.students.len(), 1);
    assert_eq!(snapshot.students[0].answered, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn students_who_cant_reach_the_host_join_through_the_relay() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let relay = format!("http://{}", listener.local_addr().unwrap());
    let router = deskcheck_relay::server::router(deskcheck_relay::server::Config::default());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    let dir = tempfile::tempdir().unwrap();
    let config = deskcheck_host::RelayConfig { address: relay.clone(), key: "ab".repeat(16), token: None };
    let host = host_with_relay(&dir.path().join("host"), 0, true, Some(config)).await;
    while host.relay_status() != deskcheck_host::RelayStatus::Connected {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // The address the student has doesn't answer (a network that keeps
    // devices apart); only the relay gets through.
    let unreachable = "127.0.0.1:9".to_owned();
    let mut s = student_via(&dir.path().join("student.sqlite"), host.join_code(), unreachable, Some(relay));
    s.wait(|e| matches!(e, LiveEvent::Host { message: HostMessage::Welcome { .. } }).then_some(())).await;

    host.command(Command::Start).await.unwrap().unwrap();
    s.wait(exam_saved).await;
    s.journal(answer("13")).await;
    s.saved().await;
    let snapshot = host.snapshot().await.unwrap();
    assert_eq!(snapshot.students[0].status, StudentStatus::Working);
}
