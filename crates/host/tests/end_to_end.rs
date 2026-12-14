//! A real host on localhost and real WebSocket clients.

use std::time::Duration;

use deskcheck_exam_format::{Answer, FileContent, SAMPLE_EXAM, parse_exam};
use deskcheck_host::{Command, HostConfig, HostEvent, StudentStatus, start};
use deskcheck_protocol::*;
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect(port: u16) -> Ws {
    let url = format!("ws://127.0.0.1:{port}{STUDENT_WS_PATH}");
    tokio_tungstenite::connect_async(url).await.expect("connect").0
}

async fn send(ws: &mut Ws, msg: &ClientMessage) {
    ws.send(Message::Text(encode(msg).into())).await.unwrap();
}

async fn recv(ws: &mut Ws) -> HostMessage {
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("timed out waiting for the host")
            .expect("socket open")
            .unwrap();
        if let Message::Text(t) = frame {
            return decode(t.as_str()).unwrap();
        }
    }
}

async fn recv_until<T>(ws: &mut Ws, mut f: impl FnMut(HostMessage) -> Option<T>) -> T {
    loop {
        if let Some(v) = f(recv(ws).await) {
            return v;
        }
    }
}

fn hello(name: &str, id: &str, token: Option<String>) -> ClientMessage {
    ClientMessage::Hello {
        protocol: PROTOCOL_VERSION,
        client_version: "e2e".into(),
        platform: Platform { os: "windows".into(), os_version: "11".into(), arch: "x86_64".into() },
        identity: StudentIdentity { name: name.into(), student_id: id.into() },
        resume_token: token,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_student_takes_an_exam_over_the_network() {
    let dir = tempfile::tempdir().unwrap();
    let exam = parse_exam(SAMPLE_EXAM).unwrap().exam;
    let host = start(HostConfig {
        session_dir: dir.path().to_owned(),
        exam: Some(exam),
        instructor: "Dr. Hopper".into(),
        port: 0,
        advertise: false,
        roster: None,
        accommodations: None,
        runner: None,
        relay: None,
    })
    .await
    .unwrap();
    let mut events = host.subscribe();
    let port = host.port();

    // The info endpoint identifies the session.
    let info: serde_json::Value = {
        let mut ws = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        ws.write_all(b"GET /v1/info HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").await.unwrap();
        let mut body = String::new();
        ws.read_to_string(&mut body).await.unwrap();
        serde_json::from_str(body.split("\r\n\r\n").nth(1).unwrap()).unwrap()
    };
    assert_eq!(info["join_code"], host.join_code());

    // Join and wait in the lobby.
    let mut ws = connect(port).await;
    send(&mut ws, &hello("Grace", "g1", None)).await;
    let (token, phase) = recv_until(&mut ws, |m| match m {
        HostMessage::Welcome { resume_token, phase, session, .. } => {
            assert_eq!(session.instructor, "Dr. Hopper");
            Some((resume_token, phase))
        }
        _ => None,
    })
    .await;
    assert_eq!(phase, Phase::Lobby);

    // Start; the exam arrives.
    host.command(Command::Start).await.unwrap().unwrap();
    let exam = recv_until(&mut ws, |m| match m {
        HostMessage::Exam { exam, .. } => Some(exam),
        _ => None,
    })
    .await;
    assert_eq!(exam.questions.len(), 7);

    // Answer, get it acknowledged, drop the connection.
    let entry = JournalEntry {
        seq: 1,
        at: 0,
        body: JournalBody::Answer { question_id: "complexity".into(), answer: Answer::Choice { selected: vec!["b".into()] } },
    };
    send(&mut ws, &ClientMessage::Sync { entries: vec![entry] }).await;
    recv_until(&mut ws, |m| matches!(m, HostMessage::Ack { through: 1 }).then_some(())).await;
    drop(ws);

    // Reconnect with the token; the answer is still there.
    let mut ws = connect(port).await;
    send(&mut ws, &hello("Grace", "g1", Some(token))).await;
    let saved = recv_until(&mut ws, |m| match m {
        HostMessage::Exam { saved, .. } => Some(saved),
        _ => None,
    })
    .await;
    assert_eq!(saved.len(), 1);

    // Submit and get a receipt.
    send(&mut ws, &ClientMessage::Submit { through_seq: 1 }).await;
    let receipt = recv_until(&mut ws, |m| match m {
        HostMessage::Submitted { receipt } => Some(receipt),
        _ => None,
    })
    .await;
    assert_eq!(receipt.answered, 1);

    // The instructor saw it happen.
    let snapshot = host.snapshot().await.unwrap();
    assert_eq!(snapshot.students[0].status, StudentStatus::Submitted);
    let mut saw_submitted = false;
    while let Ok(e) = events.try_recv() {
        if let HostEvent::Student { student } = e {
            saw_submitted |= student.status == StudentStatus::Submitted;
        }
    }
    assert!(saw_submitted);

    host.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn forty_students_join_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let exam = parse_exam(SAMPLE_EXAM).unwrap().exam;
    let host = start(HostConfig {
        session_dir: dir.path().to_owned(),
        exam: Some(exam),
        instructor: "Dr. Hopper".into(),
        port: 0,
        advertise: false,
        roster: None,
        accommodations: None,
        runner: None,
        relay: None,
    })
    .await
    .unwrap();
    let port = host.port();

    let mut tasks = Vec::new();
    for i in 0..40 {
        tasks.push(tokio::spawn(async move {
            let mut ws = connect(port).await;
            send(&mut ws, &hello(&format!("Student {i}"), &format!("id{i}"), None)).await;
            recv_until(&mut ws, |m| matches!(m, HostMessage::Welcome { .. }).then_some(())).await;
            ws
        }));
    }
    let mut sockets = Vec::new();
    for t in tasks {
        sockets.push(t.await.unwrap());
    }
    host.command(Command::Start).await.unwrap().unwrap();

    // Everyone answers 20 times, then submits.
    let mut tasks = Vec::new();
    for mut ws in sockets {
        tasks.push(tokio::spawn(async move {
            recv_until(&mut ws, |m| matches!(m, HostMessage::Exam { .. }).then_some(())).await;
            for seq in 1..=20u64 {
                let body = JournalBody::Answer {
                    question_id: "trace-output".into(),
                    answer: Answer::Text { text: seq.to_string() },
                };
                send(&mut ws, &ClientMessage::Sync { entries: vec![JournalEntry { seq, at: 0, body }] }).await;
            }
            recv_until(&mut ws, |m| matches!(m, HostMessage::Ack { through: 20 }).then_some(())).await;
            send(&mut ws, &ClientMessage::Submit { through_seq: 20 }).await;
            recv_until(&mut ws, |m| matches!(m, HostMessage::Submitted { .. }).then_some(())).await;
        }));
    }
    for t in tasks {
        t.await.unwrap();
    }

    let snapshot = host.snapshot().await.unwrap();
    assert_eq!(snapshot.students.len(), 40);
    assert!(snapshot.students.iter().all(|s| s.status == StudentStatus::Submitted && s.answered == 1));
    host.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_session_can_be_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let exam = parse_exam(SAMPLE_EXAM).unwrap().exam;
    let host = start(HostConfig {
        session_dir: dir.path().to_owned(),
        exam: Some(exam),
        instructor: "Dr. Hopper".into(),
        port: 0,
        advertise: false,
        roster: None,
        accommodations: None,
        runner: None,
        relay: None,
    })
    .await
    .unwrap();
    let port = host.port();

    let mut ws = connect(port).await;
    send(&mut ws, &hello("Ada", "100", None)).await;
    recv_until(&mut ws, |m| matches!(m, HostMessage::Welcome { .. }).then_some(())).await;
    host.command(Command::Start).await.unwrap().unwrap();
    let qid = recv_until(&mut ws, |m| match m {
        HostMessage::Exam { exam, .. } => Some(exam.questions[0].id.clone()),
        _ => None,
    })
    .await;
    let entry = JournalEntry {
        seq: 1,
        at: 1,
        body: JournalBody::Answer { question_id: qid.clone(), answer: Answer::Choice { selected: vec!["b".into()] } },
    };
    send(&mut ws, &ClientMessage::Sync { entries: vec![entry] }).await;
    recv_until(&mut ws, |m| matches!(m, HostMessage::Ack { through: 1 }).then_some(())).await;
    let live = host.snapshot().await.unwrap();
    drop(ws);
    host.shutdown();

    let archive = deskcheck_host::Archive::open(dir.path()).unwrap();
    let snap = archive.snapshot();
    assert_eq!(snap.exam_title, live.exam_title);
    assert_eq!(snap.students.len(), 1);
    let key = &snap.students[0].key;
    let detail = archive.detail(key).unwrap();
    assert_eq!(detail.answers.len(), 1);
    assert_eq!(detail.answers[0].question_id, qid);
    assert_eq!(archive.exam().questions.len(), live.questions.len());

    // A folder that never held a session is an error, not an empty archive.
    let empty = tempfile::tempdir().unwrap();
    assert!(deskcheck_host::Archive::open(empty.path()).is_err());
}

/// Closing for good doesn't wait out the grace period: whoever hadn't
/// submitted is submitted then, connected or not.
#[tokio::test(flavor = "multi_thread")]
async fn closing_a_session_submits_everyone() {
    use deskcheck_host::StudentStatus;

    let dir = tempfile::tempdir().unwrap();
    let exam = parse_exam(SAMPLE_EXAM).unwrap().exam;
    let config = || HostConfig {
        session_dir: dir.path().to_owned(),
        exam: Some(exam.clone()),
        instructor: "Dr. Hopper".into(),
        port: 0,
        advertise: false,
        roster: None,
        accommodations: None,
        runner: None,
        relay: None,
    };

    // Ended a moment ago, then closed: the offline student is submitted.
    let host = start(config()).await.unwrap();
    let mut ws = connect(host.port()).await;
    send(&mut ws, &hello("Ada", "100", None)).await;
    recv_until(&mut ws, |m| matches!(m, HostMessage::Welcome { .. }).then_some(())).await;
    host.command(Command::Start).await.unwrap().unwrap();
    recv_until(&mut ws, |m| matches!(m, HostMessage::Exam { .. }).then_some(())).await;
    drop(ws);
    host.command(Command::End).await.unwrap().unwrap();
    host.close().await.unwrap();
    let snap = host.snapshot().await.unwrap();
    assert_eq!(snap.students[0].status, StudentStatus::Submitted);
    host.shutdown();

    // Stopped mid-exam, then closed from the session list.
    let dir2 = tempfile::tempdir().unwrap();
    let host = start(HostConfig { session_dir: dir2.path().to_owned(), ..config() }).await.unwrap();
    let mut ws = connect(host.port()).await;
    send(&mut ws, &hello("Grace", "200", None)).await;
    recv_until(&mut ws, |m| matches!(m, HostMessage::Welcome { .. }).then_some(())).await;
    host.command(Command::Start).await.unwrap().unwrap();
    recv_until(&mut ws, |m| matches!(m, HostMessage::Exam { .. }).then_some(())).await;
    drop(ws);
    host.shutdown();

    let mut archive = deskcheck_host::Archive::open(dir2.path()).unwrap();
    assert_ne!(archive.snapshot().students[0].status, StudentStatus::Submitted);
    archive.close().unwrap();
    let snap = archive.snapshot();
    assert_eq!(snap.phase, deskcheck_host::HostPhase::Ended);
    assert_eq!(snap.students[0].status, StudentStatus::Submitted);
    drop(archive);
    // And it stays that way.
    let snap = deskcheck_host::Archive::open(dir2.path()).unwrap().snapshot();
    assert_eq!(snap.students[0].status, StudentStatus::Submitted);
}

/// Stands in for Docker: echoes the input back, slowly enough to overlap.
struct EchoRunner;

impl deskcheck_host::CodeRunner for EchoRunner {
    fn run(&self, question: &deskcheck_exam_format::CodeQuestion, files: &[FileContent], stdin: &str) -> RunResult {
        std::thread::sleep(Duration::from_millis(300));
        RunResult::Finished {
            stdout: format!("{}:{}:{stdin}", question.language, files.len()),
            stderr: String::new(),
            exit_code: 0,
            duration_ms: 300,
            truncated: false,
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn students_run_code_while_the_exam_is_running() {
    let dir = tempfile::tempdir().unwrap();
    let host = start(HostConfig {
        session_dir: dir.path().to_owned(),
        exam: Some(parse_exam(SAMPLE_EXAM).unwrap().exam),
        instructor: "Dr. Hopper".into(),
        port: 0,
        advertise: false,
        roster: None,
        accommodations: None,
        runner: Some(std::sync::Arc::new(EchoRunner)),
        relay: None,
    })
    .await
    .unwrap();
    let mut ws = connect(host.port()).await;
    send(&mut ws, &hello("Grace", "g1", None)).await;
    recv_until(&mut ws, |m| matches!(m, HostMessage::Welcome { .. }).then_some(())).await;

    let run = |request_id, question_id: &str| ClientMessage::Run {
        request_id,
        question_id: question_id.into(),
        files: vec![FileContent { name: "main.cpp".into(), content: "int main() {}".into() }],
        stdin: "1 2 3".into(),
    };
    let result_of = |id: u32| {
        move |m| match m {
            HostMessage::RunResult { request_id, result } if request_id == id => Some(result),
            _ => None,
        }
    };

    // Not before the exam starts.
    send(&mut ws, &run(1, "sum-list")).await;
    assert!(matches!(recv_until(&mut ws, result_of(1)).await, RunResult::Unavailable { .. }));

    host.command(Command::Start).await.unwrap().unwrap();
    send(&mut ws, &run(2, "sum-list")).await;
    // A second press while the first is still going is turned away.
    send(&mut ws, &run(3, "sum-list")).await;
    assert_eq!(recv_until(&mut ws, result_of(3)).await, RunResult::Busy);
    match recv_until(&mut ws, result_of(2)).await {
        RunResult::Finished { stdout, .. } => assert_eq!(stdout, "cpp:1:1 2 3"),
        other => panic!("{other:?}"),
    }

    // Only code questions run.
    send(&mut ws, &run(4, "complexity")).await;
    assert!(matches!(recv_until(&mut ws, result_of(4)).await, RunResult::Unavailable { .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn students_join_through_the_relay() {
    use deskcheck_host::{RelayConfig, RelayStatus};
    use deskcheck_relay::client;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let relay = format!("http://{}", listener.local_addr().unwrap());
    let router = deskcheck_relay::server::router(deskcheck_relay::server::Config::default());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    let dir = tempfile::tempdir().unwrap();
    let host = start(HostConfig {
        session_dir: dir.path().to_owned(),
        exam: Some(parse_exam(SAMPLE_EXAM).unwrap().exam),
        instructor: "Dr. Hopper".into(),
        port: 0,
        advertise: false,
        roster: None,
        accommodations: None,
        runner: None,
        relay: Some(RelayConfig { address: relay.clone(), key: "0123456789abcdef0123456789abcdef".into(), token: None }),
    })
    .await
    .unwrap();
    for _ in 0..50 {
        if host.relay_status() == RelayStatus::Connected {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(host.relay_status(), RelayStatus::Connected);

    let client::SecureLink { mut sink, mut stream } = client::join(&relay, host.join_code()).await.expect("joins");
    let mut next = async || -> HostMessage {
        let text = tokio::time::timeout(Duration::from_secs(5), stream.next()).await.unwrap().unwrap().unwrap();
        decode(&text).unwrap()
    };
    sink.send(encode(&hello("Ada", "a1", None))).await.unwrap();
    loop {
        if let HostMessage::Welcome { session, .. } = next().await {
            assert_eq!(session.instructor, "Dr. Hopper");
            break;
        }
    }
    host.command(Command::Start).await.unwrap().unwrap();
    loop {
        if let HostMessage::Exam { exam, .. } = next().await {
            assert_eq!(exam.questions.len(), 7);
            break;
        }
    }
    let snapshot = host.snapshot().await.unwrap();
    assert_eq!(snapshot.students.len(), 1);
}
