//! Simulated students, to check that one instructor's computer can run an
//! exam for a full class.
//!
//! Each student joins, waits for the start, then saves a growing written
//! answer every second or so, the way the real app autosaves. Halfway through,
//! every student drops their connection at once and reconnects with their
//! resume token (a Wi-Fi blip in a lecture hall), resending whatever the host
//! hadn't acknowledged. At the end everyone submits.
//!
//! With an in-process host, the run then checks the host's records: every
//! student submitted, and every student's saved answer is the last one they
//! sent. Against another computer (`--connect`), it reports timings only.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use deskcheck_exam_format::{Answer, StudentExam, StudentQuestionKind};
use deskcheck_host::{Command, HostConfig, StudentStatus};
use deskcheck_protocol::{
    ClientMessage, HostMessage, JournalBody, JournalEntry, PROTOCOL_VERSION, Platform, STUDENT_WS_PATH,
    StudentIdentity, decode, encode,
};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::Message;

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// How long any single step may take before a student counts as failed.
const STEP_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
pub struct Options {
    pub students: usize,
    /// How long students keep working after the exam starts.
    pub duration: Duration,
    /// Average time between saves, per student.
    pub save_every: Duration,
    /// Drop and resume every connection halfway through.
    pub storm: bool,
    /// Another computer's host (`address:port` and join code); the instructor
    /// starts the exam there. `None` runs a host in this process.
    pub remote: Option<(String, String)>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            students: 100,
            duration: Duration::from_secs(60),
            save_every: Duration::from_secs(1),
            storm: true,
            remote: None,
        }
    }
}

/// Latencies in milliseconds.
#[derive(Debug, Default, Clone)]
pub struct Timings(Vec<f64>);

impl Timings {
    fn push(&mut self, d: Duration) {
        self.0.push(d.as_secs_f64() * 1000.0);
    }

    fn extend(&mut self, other: Timings) {
        self.0.extend(other.0);
    }

    pub fn count(&self) -> usize {
        self.0.len()
    }

    /// The `p`th percentile (0–100), or 0 with no samples.
    pub fn percentile(&self, p: f64) -> f64 {
        if self.0.is_empty() {
            return 0.0;
        }
        let mut sorted = self.0.clone();
        sorted.sort_by(f64::total_cmp);
        let rank = ((p / 100.0) * (sorted.len() - 1) as f64).round() as usize;
        sorted[rank.min(sorted.len() - 1)]
    }
}

#[derive(Debug, Default)]
pub struct Report {
    pub students: usize,
    pub join: Timings,
    pub ack: Timings,
    pub reconnect: Timings,
    pub submit: Timings,
    /// Saves sent, counting resends after the reconnect once.
    pub saves: usize,
    /// Students that didn't finish, with what went wrong.
    pub failures: Vec<String>,
    /// Problems found in the host's records afterwards (in-process host only).
    pub mismatches: Vec<String>,
    pub elapsed: Duration,
}

impl Report {
    pub fn passed(&self) -> bool {
        self.failures.is_empty() && self.mismatches.is_empty()
    }
}

impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "{} students, {} saves, {:.1} s", self.students, self.saves, self.elapsed.as_secs_f64())?;
        writeln!(f, "{:<12}{:>8}{:>10}{:>10}{:>10}", "", "count", "p50 ms", "p95 ms", "p99 ms")?;
        for (name, t) in [("join", &self.join), ("save ack", &self.ack), ("reconnect", &self.reconnect), ("submit", &self.submit)]
        {
            if t.count() > 0 {
                writeln!(
                    f,
                    "{name:<12}{:>8}{:>10.1}{:>10.1}{:>10.1}",
                    t.count(),
                    t.percentile(50.0),
                    t.percentile(95.0),
                    t.percentile(99.0)
                )?;
            }
        }
        for failure in &self.failures {
            writeln!(f, "FAILED  {failure}")?;
        }
        for mismatch in &self.mismatches {
            writeln!(f, "WRONG   {mismatch}")?;
        }
        if self.passed() {
            writeln!(f, "ok")?;
        }
        Ok(())
    }
}

/// What one student did.
#[derive(Default)]
struct Outcome {
    join: Timings,
    ack: Timings,
    reconnect: Timings,
    submit: Timings,
    saves: usize,
    /// The question answered and the last text sent.
    last: Option<(String, String)>,
}

pub async fn run(options: Options) -> Report {
    let started = Instant::now();
    let local = match &options.remote {
        Some(_) => None,
        None => Some(LocalHost::start().await),
    };
    let (address, code) = match (&options.remote, &local) {
        (Some((address, code)), _) => (address.clone(), code.clone()),
        (None, Some(host)) => (format!("127.0.0.1:{}", host.handle.port()), host.handle.join_code().to_owned()),
        (None, None) => unreachable!("a host was started"),
    };

    // Students start working when the exam arrives; with a local host, this
    // run starts it once everyone has joined.
    let (joined_tx, joined_rx) = watch::channel(0usize);
    let mut tasks = Vec::with_capacity(options.students);
    for i in 0..options.students {
        let student = Student::new(i, &address, &code, &options);
        let joined = joined_tx.clone();
        tasks.push(tokio::spawn(async move {
            let outcome = student.take_exam(joined).await;
            (i, outcome)
        }));
    }
    drop(joined_tx);

    if let Some(host) = &local {
        let mut joined = joined_rx;
        let everyone = options.students;
        let _ = tokio::time::timeout(STEP_TIMEOUT, joined.wait_for(|n| *n >= everyone)).await;
        if let Ok(Err(e)) = host.handle.command(Command::Start).await {
            eprintln!("couldn't start the exam: {e}");
        }
    }

    let mut report = Report { students: options.students, ..Report::default() };
    let mut last_sent = BTreeMap::new();
    for task in tasks {
        match task.await {
            Ok((i, Ok(outcome))) => {
                report.join.extend(outcome.join);
                report.ack.extend(outcome.ack);
                report.reconnect.extend(outcome.reconnect);
                report.submit.extend(outcome.submit);
                report.saves += outcome.saves;
                if let Some(last) = outcome.last {
                    last_sent.insert(student_id(i), last);
                }
            }
            Ok((i, Err(e))) => report.failures.push(format!("{}: {e}", student_id(i))),
            Err(e) => report.failures.push(format!("a student task panicked: {e}")),
        }
    }

    if let Some(host) = local {
        report.mismatches = host.verify(&last_sent).await;
        host.stop();
    }
    report.elapsed = started.elapsed();
    report
}

fn student_id(i: usize) -> String {
    format!("load-{:03}", i + 1)
}

// ---------------------------------------------------------------------------
// One student
// ---------------------------------------------------------------------------

struct Student {
    index: usize,
    url: String,
    code: String,
    duration: Duration,
    save_every: Duration,
    storm: bool,
}

/// A student's connection and the state needed to resume it.
struct Session {
    ws: Ws,
    token: String,
    /// The last entry the host had when it welcomed us.
    acked: u64,
}

impl Student {
    fn new(index: usize, address: &str, code: &str, options: &Options) -> Self {
        Self {
            index,
            url: format!("ws://{address}{STUDENT_WS_PATH}"),
            code: code.to_owned(),
            duration: options.duration,
            save_every: options.save_every,
            storm: options.storm,
        }
    }

    fn hello(&self, token: Option<String>) -> ClientMessage {
        ClientMessage::Hello {
            protocol: PROTOCOL_VERSION,
            client_version: concat!("loadtest-", env!("CARGO_PKG_VERSION")).into(),
            platform: Platform { os: "loadtest".into(), os_version: String::new(), arch: std::env::consts::ARCH.into() },
            identity: StudentIdentity { name: format!("Load test {:03}", self.index + 1), student_id: student_id(self.index) },
            resume_token: token,
        }
    }

    /// Connects and waits for the welcome.
    async fn connect(&self, token: Option<String>) -> Result<Session, String> {
        let (mut ws, _) = step(tokio_tungstenite::connect_async(self.url.as_str()), "connecting")
            .await?
            .map_err(|e| format!("couldn't connect: {e}"))?;
        send(&mut ws, &self.hello(token)).await?;
        let (token, code, acked) = recv_until(&mut ws, "the welcome", |m| match m {
            HostMessage::Welcome { resume_token, session, acked_through, .. } => {
                Some(Ok((resume_token, session.join_code, acked_through)))
            }
            HostMessage::Rejected { message, .. } => Some(Err(message)),
            _ => None,
        })
        .await??;
        if deskcheck_protocol::normalize_join_code(&code) != deskcheck_protocol::normalize_join_code(&self.code) {
            return Err("joined a different exam".into());
        }
        Ok(Session { ws, token, acked })
    }

    async fn take_exam(self, joined: watch::Sender<usize>) -> Result<Outcome, String> {
        let mut outcome = Outcome::default();

        // Spread the arrivals over a second, like a class entering a code.
        tokio::time::sleep(jitter(self.index, Duration::from_millis(1000))).await;
        let t = Instant::now();
        let mut session = self.connect(None).await?;
        outcome.join.push(t.elapsed());
        joined.send_modify(|n| *n += 1);

        let exam = recv_until(&mut session.ws, "the exam to start", |m| match m {
            HostMessage::Exam { exam, .. } => Some(exam),
            _ => None,
        })
        .await?;
        let question = written_question(&exam).ok_or("the exam has no written question to answer")?;

        // Entries the host hasn't acknowledged yet, with when they were sent.
        let mut unacked: Vec<(JournalEntry, Instant)> = Vec::new();
        let mut seq = 0u64;
        let mut text = String::new();
        let working = Instant::now();
        let deadline = working + self.duration;
        let mut storm_at = self.storm.then(|| working + self.duration / 2);
        let mut next_save = working + jitter(self.index, self.save_every);

        loop {
            tokio::select! {
                () = tokio::time::sleep_until(deadline.into()) => break,
                () = tokio::time::sleep_until(storm_at.unwrap_or(deadline).into()), if storm_at.is_some() => {
                    storm_at = None;
                    let token = session.token.clone();
                    drop(session);
                    let t = Instant::now();
                    session = self.connect(Some(token)).await?;
                    outcome.reconnect.push(t.elapsed());
                    acknowledge(&mut unacked, session.acked, &mut outcome.ack);
                    // Resend what the host hadn't acknowledged, as the app does.
                    if !unacked.is_empty() {
                        let entries = unacked.iter().map(|(e, _)| e.clone()).collect();
                        send(&mut session.ws, &ClientMessage::Sync { entries }).await?;
                    }
                }
                () = tokio::time::sleep_until(next_save.into()) => {
                    seq += 1;
                    text.push_str(&format!("line {seq}: the quick brown fox jumps over the lazy dog\n"));
                    let answer = Answer::Text { text: text.clone() };
                    let entry = JournalEntry { seq, at: 0, body: JournalBody::Answer { question_id: question.clone(), answer } };
                    send(&mut session.ws, &ClientMessage::Sync { entries: vec![entry.clone()] }).await?;
                    unacked.push((entry, Instant::now()));
                    outcome.saves += 1;
                    next_save += self.save_every;
                }
                frame = session.ws.next() => match parse(frame)? {
                    Some(HostMessage::Ack { through }) => acknowledge(&mut unacked, through, &mut outcome.ack),
                    Some(HostMessage::Rejected { message, .. }) => return Err(message),
                    _ => {}
                },
            }
        }

        let t = Instant::now();
        send(&mut session.ws, &ClientMessage::Submit { through_seq: seq }).await?;
        recv_until(&mut session.ws, "the receipt", |m| match m {
            HostMessage::Ack { through } => {
                acknowledge(&mut unacked, through, &mut outcome.ack);
                None
            }
            HostMessage::Submitted { .. } => Some(Ok(())),
            HostMessage::Rejected { message, .. } => Some(Err(message)),
            _ => None,
        })
        .await??;
        outcome.submit.push(t.elapsed());
        if !unacked.is_empty() {
            return Err(format!("{} saves were never acknowledged", unacked.len()));
        }
        if seq > 0 {
            outcome.last = Some((question, text));
        }
        Ok(outcome)
    }
}

/// Drops the entries the host has acknowledged, recording how long each took.
fn acknowledge(unacked: &mut Vec<(JournalEntry, Instant)>, through: u64, latencies: &mut Timings) {
    unacked.retain(|(entry, sent)| {
        let done = entry.seq <= through;
        if done {
            latencies.push(sent.elapsed());
        }
        !done
    });
}

/// The first question answered with text, which every exam worth
/// load-testing has.
fn written_question(exam: &StudentExam) -> Option<String> {
    exam.questions
        .iter()
        .find(|q| matches!(q.kind, StudentQuestionKind::LongAnswer { .. } | StudentQuestionKind::ShortAnswer))
        .map(|q| q.id.clone())
}

/// A deterministic spread in `0..span` per student, so runs are comparable.
fn jitter(index: usize, span: Duration) -> Duration {
    let fraction = ((index as u64).wrapping_mul(2_654_435_761) % 1000) as u32;
    span * fraction / 1000
}

async fn step<F: std::future::Future>(f: F, what: &str) -> Result<F::Output, String> {
    tokio::time::timeout(STEP_TIMEOUT, f).await.map_err(|_| format!("timed out {what}"))
}

async fn send(ws: &mut Ws, msg: &ClientMessage) -> Result<(), String> {
    ws.send(Message::Text(encode(msg).into())).await.map_err(|e| format!("couldn't send: {e}"))
}

fn parse(frame: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>) -> Result<Option<HostMessage>, String> {
    match frame {
        Some(Ok(Message::Text(text))) => decode(text.as_str()).map(Some).map_err(|e| format!("bad message: {e}")),
        Some(Ok(Message::Close(_))) | None => Err("the host closed the connection".into()),
        Some(Ok(_)) => Ok(None),
        Some(Err(e)) => Err(format!("connection error: {e}")),
    }
}

async fn recv_until<T>(ws: &mut Ws, what: &str, mut f: impl FnMut(HostMessage) -> Option<T>) -> Result<T, String> {
    step(
        async {
            loop {
                if let Some(msg) = parse(ws.next().await)?
                    && let Some(v) = f(msg)
                {
                    return Ok(v);
                }
            }
        },
        &format!("waiting for {what}"),
    )
    .await?
}

// ---------------------------------------------------------------------------
// The in-process host
// ---------------------------------------------------------------------------

struct LocalHost {
    handle: deskcheck_host::HostHandle,
    dir: PathBuf,
}

impl LocalHost {
    async fn start() -> Self {
        let dir = std::env::temp_dir().join(format!("deskcheck-loadtest-{}-{}", std::process::id(), deskcheck_host::now_ms()));
        let exam = deskcheck_exam_format::parse_exam(deskcheck_exam_format::SAMPLE_EXAM).expect("sample exam parses").exam;
        let handle = deskcheck_host::start(HostConfig {
            session_dir: dir.clone(),
            exam: Some(exam),
            instructor: "Load test".into(),
            port: 0,
            advertise: false,
            roster: None,
            accommodations: None,
            runner: None,
            relay: None,
        })
        .await
        .expect("the host starts");
        Self { handle, dir }
    }

    /// Compares the host's records with what each student last sent.
    async fn verify(&self, last_sent: &BTreeMap<String, (String, String)>) -> Vec<String> {
        let mut problems = Vec::new();
        let Ok(snapshot) = self.handle.snapshot().await else {
            return vec!["the host stopped".into()];
        };
        for student in &snapshot.students {
            if student.status != StudentStatus::Submitted {
                problems.push(format!("{} is {:?}, not submitted", student.student_id, student.status));
            }
            let Some((question, text)) = last_sent.get(&student.student_id) else { continue };
            let saved = match self.handle.detail(student.key.clone()).await {
                Ok(Some(detail)) => detail.answers.into_iter().find(|a| &a.question_id == question).map(|a| a.answer),
                _ => None,
            };
            if saved != Some(Answer::Text { text: text.clone() }) {
                problems.push(format!("{}'s saved answer isn't the last one sent", student.student_id));
            }
        }
        let missing = last_sent.len().saturating_sub(snapshot.students.len());
        if missing > 0 {
            problems.push(format!("{missing} students are missing from the host"));
        }
        problems
    }

    fn stop(self) {
        let dir = self.dir.clone();
        drop(self.handle);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_pick_from_sorted_samples() {
        let mut t = Timings::default();
        for ms in [5, 1, 4, 2, 3] {
            t.push(Duration::from_millis(ms));
        }
        assert_eq!(t.percentile(0.0), 1.0);
        assert_eq!(t.percentile(50.0), 3.0);
        assert_eq!(t.percentile(100.0), 5.0);
        assert_eq!(Timings::default().percentile(50.0), 0.0);
    }

    #[test]
    fn jitter_stays_in_range() {
        for i in 0..500 {
            assert!(jitter(i, Duration::from_secs(1)) < Duration::from_secs(1));
        }
    }
}
