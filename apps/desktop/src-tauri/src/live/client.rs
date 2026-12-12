//! The connection to the instructor's computer, as one task that owns the
//! socket and the local journal.
//!
//! The loop never blocks on the network: while disconnected it keeps writing
//! the student's work to disk, and on reconnect it resends whatever the host
//! hasn't acknowledged.

use std::collections::{BTreeMap, HashMap};
use std::future::{Future, pending, ready};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use deskcheck_exam_format::{Answer, FileContent};
use deskcheck_protocol::{
    ClientMessage, HostMessage, IntegrityEvent, JournalBody, PROTOCOL_VERSION, Phase, Receipt, RejectReason, RunResult,
    STUDENT_WS_PATH, SavedAnswer, StudentIdentity, decode, encode, normalize_join_code,
};
use deskcheck_relay::client::{LinkError, TextSink};
use futures_util::{SinkExt, Stream, StreamExt};
use serde::Serialize;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep_until, timeout};
use tokio_tungstenite::tungstenite::Message;
use ts_rs::TS;

use super::discover;
use super::journal::{LocalJournal, SavedSession};
use crate::integrity::now_ms;

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
type Sink = Option<TextSink>;
/// Messages from the host, as text; ends when the connection does.
type Incoming = Pin<Box<dyn Stream<Item = String> + Send>>;
type Connecting = Pin<Box<dyn Future<Output = Option<Link>> + Send>>;

/// A connection to the host, however it was made.
struct Link {
    sink: TextSink,
    incoming: Incoming,
    route: Route,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Route {
    /// On the same network, at this address.
    Direct(String),
    Relay,
}

/// The relay is the fallback: the local network is faster and keeps traffic
/// in the room, so it gets this long to answer first.
const RELAY_HEAD_START: Duration = Duration::from_millis(1200);

/// The host closes connections that are silent for 30 s.
const PING_EVERY: Duration = Duration::from_secs(8);
/// How long a disconnection is "reconnecting" before it's shown as offline.
const OFFLINE_AFTER: Duration = Duration::from_secs(12);
/// Entries per sync message when catching up after a disconnection.
const SYNC_CHUNK: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LinkState {
    /// Looking for the exam for the first time.
    Searching,
    Online,
    Reconnecting,
    Offline,
}

/// Everything the web view hears about the live exam.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum LiveEvent {
    Status {
        connection: LinkState,
        /// Journal entries the host hasn't acknowledged yet.
        unsaved: u32,
        #[ts(type = "number | null")]
        last_saved_at: Option<u64>,
        /// `server time - local time`, in ms.
        #[ts(type = "number")]
        clock_offset: i64,
    },
    Host {
        message: HostMessage,
    },
    /// The session is over for this client: rejected, removed or left.
    Closed {
        reason: Option<RejectReason>,
        message: String,
    },
}

pub type Emitter = Arc<dyn Fn(LiveEvent) + Send + Sync>;

pub enum Cmd {
    Journal { bodies: Vec<JournalBody>, reply: Option<oneshot::Sender<Result<(), String>>> },
    Run { question_id: String, files: Vec<FileContent>, stdin: String, reply: oneshot::Sender<RunResult> },
    Submit,
    Ask { text: String, reply: oneshot::Sender<bool> },
    /// Send the current state again (the web view reloaded).
    Replay,
    Leave { reply: oneshot::Sender<()> },
}

pub struct Client {
    emit: Emitter,
    journal: LocalJournal,
    session: SavedSession,
    /// An address the student typed; always tried.
    manual_address: Option<String>,
    /// The relay to try when the host isn't reachable directly.
    relay: Option<String>,
    /// How the last connection was made.
    route: Option<Route>,
    mdns: bool,
    next_seq: u64,
    runs: HashMap<u32, oneshot::Sender<RunResult>>,
    next_run: u32,
    submit_requested: bool,
    link: LinkState,
    ever_connected: bool,
    last_saved_at: Option<u64>,
    clock_offset: i64,
    // The latest state, for `Replay`.
    welcome: Option<HostMessage>,
    exam: Option<deskcheck_exam_format::StudentExam>,
    answers: BTreeMap<String, Answer>,
    phase: Option<Phase>,
    receipt: Option<Receipt>,
    announcements: Vec<HostMessage>,
    closed: bool,
}

impl Client {
    pub fn new(
        emit: Emitter,
        journal: LocalJournal,
        session: SavedSession,
        manual_address: Option<String>,
        relay: Option<String>,
    ) -> Self {
        let next_seq = journal.last_seq().unwrap_or(0).max(session.acked) + 1;
        let ever_connected = session.token.is_some();
        Self {
            emit,
            journal,
            session,
            manual_address,
            relay,
            route: None,
            mdns: true,
            next_seq,
            runs: HashMap::new(),
            next_run: 1,
            submit_requested: false,
            link: if ever_connected { LinkState::Reconnecting } else { LinkState::Searching },
            ever_connected,
            last_saved_at: None,
            clock_offset: 0,
            welcome: None,
            exam: None,
            answers: BTreeMap::new(),
            phase: None,
            receipt: None,
            announcements: Vec::new(),
            closed: false,
        }
    }

    /// Only try known addresses (tests, and networks where multicast is off).
    #[cfg(test)]
    pub fn without_mdns(mut self) -> Self {
        self.mdns = false;
        self
    }

    pub async fn run(mut self, mut cmds: mpsc::UnboundedReceiver<Cmd>) {
        let mut sink: Sink = None;
        let mut stream: Option<Incoming> = None;
        let mut connecting: Option<Connecting> = Some(self.connect(false));
        let mut retry_at: Option<Instant> = None;
        let mut failures = 0u32;
        let mut down_since = Instant::now();
        let mut ping = tokio::time::interval(PING_EVERY);
        ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        self.emit_status();

        while !self.closed {
            tokio::select! {
                cmd = cmds.recv() => match cmd {
                    Some(cmd) => self.on_cmd(cmd, &mut sink).await,
                    None => break,
                },
                result = async {
                    match connecting.as_mut() {
                        Some(f) => f.await,
                        None => pending().await,
                    }
                } => {
                    connecting = None;
                    match result {
                        Some(link) => {
                            sink = Some(link.sink);
                            stream = Some(link.incoming);
                            failures = 0;
                            if let Route::Direct(addr) = &link.route {
                                self.session.address = Some(addr.clone());
                            }
                            tracing::info!(route = ?link.route, "connected to the host");
                            self.route = Some(link.route);
                            self.send_hello(&mut sink).await;
                        }
                        None => {
                            failures += 1;
                            retry_at = Some(Instant::now() + backoff(failures));
                            self.refresh_link(down_since);
                        }
                    }
                }
                () = async {
                    match retry_at {
                        Some(t) => sleep_until(t).await,
                        None => pending().await,
                    }
                } => {
                    retry_at = None;
                    // After a few failures the host may have moved (new port
                    // after a restart, new Wi-Fi address): look for it again.
                    connecting = Some(self.connect(failures >= 3));
                    self.refresh_link(down_since);
                }
                frame = async {
                    match stream.as_mut() {
                        Some(s) => s.next().await,
                        None => pending().await,
                    }
                } => match frame {
                    Some(text) => match decode::<HostMessage>(&text) {
                        Ok(msg) => self.on_host(msg, &mut sink).await,
                        Err(e) => tracing::warn!(error = %e, "ignored a malformed message from the host"),
                    },
                    None => {
                        sink = None;
                        stream = None;
                        down_since = Instant::now();
                        retry_at = Some(Instant::now() + Duration::from_millis(500));
                        self.on_disconnected();
                    }
                },
                _ = ping.tick(), if sink.is_some() => {
                    send(&mut sink, &ClientMessage::Ping { client_time: now_ms() }).await;
                }
            }
        }

        if let Some(mut s) = sink {
            let _ = s.close().await;
        }
    }

    fn connect(&self, rediscover: bool) -> Connecting {
        let code = self.session.code.clone();
        let mut hints: Vec<String> = self.manual_address.iter().cloned().collect();
        if !rediscover {
            hints.extend(self.session.address.iter().cloned());
        }
        let mdns = self.mdns;
        let relay = self.relay.clone();
        let head_start = if self.route == Some(Route::Relay) { Duration::ZERO } else { RELAY_HEAD_START };
        Box::pin(async move {
            let direct = async {
                let addr = discover::find(&code, hints, mdns, Duration::from_secs(4)).await?;
                let url = format!("ws://{addr}{STUDENT_WS_PATH}");
                let (ws, _) = timeout(Duration::from_secs(5), tokio_tungstenite::connect_async(url)).await.ok()?.ok()?;
                let (sink, incoming) = direct_link(ws);
                Some(Link { sink, incoming, route: Route::Direct(addr) })
            };
            let Some(relay) = relay else { return direct.await };
            let relayed = async {
                tokio::time::sleep(head_start).await;
                match deskcheck_relay::client::join(&relay, &code).await {
                    Ok(link) => {
                        // A message that fails to decrypt ends the connection;
                        // reconnecting starts a fresh handshake.
                        let incoming = link.stream.take_while(|r| ready(r.is_ok())).filter_map(|r| ready(r.ok()));
                        Some(Link { sink: link.sink, incoming: Box::pin(incoming), route: Route::Relay })
                    }
                    Err(e) => {
                        tracing::info!(error = %e, "the relay didn't connect");
                        None
                    }
                }
            };
            // Whichever connects first wins; a failure waits for the other.
            tokio::pin!(direct, relayed);
            let (mut direct_failed, mut relay_failed) = (false, false);
            loop {
                tokio::select! {
                    link = &mut direct, if !direct_failed => match link {
                        Some(link) => return Some(link),
                        None => direct_failed = true,
                    },
                    link = &mut relayed, if !relay_failed => match link {
                        Some(link) => return Some(link),
                        None => relay_failed = true,
                    },
                    else => return None,
                }
            }
        })
    }

    async fn send_hello(&mut self, sink: &mut Sink) {
        let hello = ClientMessage::Hello {
            protocol: PROTOCOL_VERSION,
            client_version: env!("CARGO_PKG_VERSION").to_owned(),
            platform: crate::preflight::platform(),
            identity: StudentIdentity { name: self.session.name.clone(), student_id: self.session.student_id.clone() },
            resume_token: self.session.token.clone(),
        };
        send(sink, &hello).await;
    }

    // -----------------------------------------------------------------------
    // Link state
    // -----------------------------------------------------------------------

    fn set_link(&mut self, link: LinkState) {
        if self.link != link {
            self.link = link;
            self.emit_status();
        }
    }

    fn refresh_link(&mut self, down_since: Instant) {
        if !self.ever_connected {
            self.set_link(LinkState::Searching);
        } else if down_since.elapsed() >= OFFLINE_AFTER {
            self.set_link(LinkState::Offline);
        } else {
            self.set_link(LinkState::Reconnecting);
        }
    }

    fn on_disconnected(&mut self) {
        for (_, reply) in self.runs.drain() {
            let _ = reply.send(RunResult::Unavailable {
                reason: "The connection to your instructor's computer dropped while your code was running. Try again in a moment.".into(),
            });
        }
        self.set_link(if self.ever_connected { LinkState::Reconnecting } else { LinkState::Searching });
    }

    fn emit_status(&self) {
        (self.emit)(LiveEvent::Status {
            connection: self.link,
            unsaved: self.journal.pending_count().unwrap_or(0),
            last_saved_at: self.last_saved_at,
            clock_offset: self.clock_offset,
        });
    }

    fn emit_host(&self, message: HostMessage) {
        (self.emit)(LiveEvent::Host { message });
    }

    fn close(&mut self, reason: Option<RejectReason>, message: String) {
        if let Err(e) = self.journal.clear() {
            tracing::error!(error = %e, "couldn't clear the local journal");
        }
        self.closed = true;
        (self.emit)(LiveEvent::Closed { reason, message });
    }

    fn save_session(&self) {
        if let Err(e) = self.journal.save_session(&self.session) {
            tracing::error!(error = %e, "couldn't save the session locally");
        }
    }

    // -----------------------------------------------------------------------
    // From the host
    // -----------------------------------------------------------------------

    async fn on_host(&mut self, msg: HostMessage, sink: &mut Sink) {
        match msg {
            HostMessage::Welcome { ref session, ref resume_token, acked_through, ref phase, server_time } => {
                if normalize_join_code(&session.join_code).as_deref() != Some(self.session.code.as_str()) {
                    self.close(None, "Connected to a different exam than the code you entered.".into());
                    return;
                }
                self.ever_connected = true;
                self.clock_offset = server_time as i64 - now_ms() as i64;
                self.session.token = Some(resume_token.clone());
                self.session.exam_title = Some(session.exam_title.clone());
                self.session.started |= !matches!(phase, Phase::Lobby);
                self.phase = Some(phase.clone());
                self.acknowledge(acked_through);
                self.welcome = Some(msg.clone());
                self.emit_host(msg);
                self.link = LinkState::Online;
                self.emit_status();

                // Catch the host up on everything it is missing.
                let pending = self.journal.pending().unwrap_or_default();
                for chunk in pending.chunks(SYNC_CHUNK) {
                    send(sink, &ClientMessage::Sync { entries: chunk.to_vec() }).await;
                }
                if self.submit_requested {
                    self.send_submit(sink).await;
                }
            }
            HostMessage::Exam { exam, saved } => {
                // The host's copy, plus anything newer that it hasn't received yet.
                self.answers = saved.into_iter().map(|s| (s.question_id, s.answer)).collect();
                for entry in self.journal.pending().unwrap_or_default() {
                    if let JournalBody::Answer { question_id, answer } = entry.body {
                        self.answers.insert(question_id, answer);
                    }
                }
                self.session.started = true;
                self.save_session();
                self.exam = Some(exam);
                self.emit_exam();
            }
            HostMessage::Ack { through } => {
                self.acknowledge(through);
                self.emit_status();
            }
            HostMessage::Phase { ref phase } => {
                self.session.started |= !matches!(phase, Phase::Lobby);
                self.phase = Some(phase.clone());
                self.emit_host(msg);
            }
            HostMessage::Submitted { ref receipt } => {
                self.receipt = Some(receipt.clone());
                self.submit_requested = false;
                // The host has everything; there is nothing left to resume.
                if let Err(e) = self.journal.clear() {
                    tracing::error!(error = %e, "couldn't clear the local journal");
                }
                self.emit_host(msg);
                self.emit_status();
            }
            HostMessage::Rejected { reason, message } => self.close(Some(reason), message),
            HostMessage::RunResult { request_id, result } => {
                if let Some(reply) = self.runs.remove(&request_id) {
                    let _ = reply.send(result);
                }
            }
            HostMessage::Pong { client_time, server_time } => {
                let midpoint = (client_time + now_ms()) / 2;
                self.clock_offset = server_time as i64 - midpoint as i64;
            }
            HostMessage::Announcement { .. } | HostMessage::ProctorReply { .. } => {
                self.announcements.push(msg.clone());
                self.emit_host(msg);
            }
        }
    }

    fn acknowledge(&mut self, through: u64) {
        if through > self.session.acked || self.journal.pending_count().unwrap_or(0) > 0 {
            if let Err(e) = self.journal.ack(through) {
                tracing::error!(error = %e, "couldn't update the local journal");
            }
            if through > self.session.acked {
                self.session.acked = through;
                self.last_saved_at = Some(now_ms());
            }
            self.save_session();
        }
        // After a reinstall the host may be ahead of this computer.
        self.next_seq = self.next_seq.max(through + 1);
    }

    fn emit_exam(&self) {
        if let Some(exam) = &self.exam {
            let saved = self
                .answers
                .iter()
                .map(|(id, a)| SavedAnswer { question_id: id.clone(), answer: a.clone() })
                .collect();
            self.emit_host(HostMessage::Exam { exam: exam.clone(), saved });
        }
    }

    async fn send_submit(&mut self, sink: &mut Sink) {
        send(sink, &ClientMessage::Submit { through_seq: self.next_seq - 1 }).await;
    }

    // -----------------------------------------------------------------------
    // From the web view
    // -----------------------------------------------------------------------

    async fn on_cmd(&mut self, cmd: Cmd, sink: &mut Sink) {
        match cmd {
            Cmd::Journal { bodies, reply } => {
                let result = self.append(bodies, sink).await;
                if let Some(reply) = reply {
                    let _ = reply.send(result);
                }
            }
            Cmd::Run { question_id, files, stdin, reply } => {
                if sink.is_none() {
                    let _ = reply.send(RunResult::Unavailable {
                        reason: "You're offline right now. Your work is saved; Run will work again once you reconnect."
                            .into(),
                    });
                    return;
                }
                let request_id = self.next_run;
                self.next_run += 1;
                self.runs.insert(request_id, reply);
                send(sink, &ClientMessage::Run { request_id, question_id, files, stdin }).await;
            }
            Cmd::Submit => {
                if self.receipt.is_some() {
                    return;
                }
                self.submit_requested = true;
                self.send_submit(sink).await;
            }
            Cmd::Ask { text, reply } => {
                let online = sink.is_some();
                if online {
                    send(sink, &ClientMessage::AskProctor { text }).await;
                }
                let _ = reply.send(online);
            }
            Cmd::Replay => {
                self.emit_status();
                if let Some(w) = self.welcome.clone() {
                    self.emit_host(w);
                }
                self.emit_exam();
                if let Some(phase) = self.phase.clone() {
                    self.emit_host(HostMessage::Phase { phase });
                }
                for a in self.announcements.clone() {
                    self.emit_host(a);
                }
                if let Some(receipt) = self.receipt.clone() {
                    self.emit_host(HostMessage::Submitted { receipt });
                }
            }
            Cmd::Leave { reply } => {
                if let Err(e) = self.journal.clear() {
                    tracing::error!(error = %e, "couldn't clear the local journal");
                }
                self.closed = true;
                let _ = reply.send(());
            }
        }
    }

    async fn append(&mut self, bodies: Vec<JournalBody>, sink: &mut Sink) -> Result<(), String> {
        if bodies.is_empty() || self.receipt.is_some() {
            return Ok(());
        }
        for body in &bodies {
            if let JournalBody::Answer { question_id, answer } = body {
                self.answers.insert(question_id.clone(), answer.clone());
            }
        }
        let first = self.next_seq;
        let entries = self
            .journal
            .append(first, now_ms(), bodies)
            .map_err(|e| format!("Couldn't save your work to this computer: {e}"))?;
        self.next_seq += entries.len() as u64;
        send(sink, &ClientMessage::Sync { entries }).await;
        self.emit_status();
        Ok(())
    }

    /// Record that the app restarted mid-exam (crash, reboot, force quit).
    pub fn note_restart(&mut self) {
        let first = self.next_seq;
        if let Ok(entries) =
            self.journal.append(first, now_ms(), vec![JournalBody::Integrity { event: IntegrityEvent::ClientRestarted }])
        {
            self.next_seq += entries.len() as u64;
        }
    }
}

async fn send(sink: &mut Sink, msg: &ClientMessage) {
    if let Some(s) = sink.as_mut() {
        // A failed send shows up as a closed stream on the next read.
        let _ = s.send(encode(msg)).await;
    }
}

/// A direct WebSocket to the host, as text in and out.
fn direct_link(ws: Ws) -> (TextSink, Incoming) {
    let (sink, stream) = ws.split();
    let sink = sink
        .sink_map_err(|e| LinkError::Connect(e.to_string()))
        .with(|text: String| ready(Ok::<_, LinkError>(Message::Text(text.into()))));
    let incoming = stream
        .take_while(|frame| ready(matches!(frame, Ok(m) if !m.is_close())))
        .filter_map(|frame| ready(if let Ok(Message::Text(text)) = frame { Some(text.as_str().to_owned()) } else { None }));
    (Box::pin(sink), Box::pin(incoming))
}

fn backoff(failures: u32) -> Duration {
    let ms = match failures {
        0 | 1 => 500,
        2 => 1_000,
        3 => 2_000,
        4 => 3_000,
        _ => 5_000,
    };
    Duration::from_millis(ms)
}
