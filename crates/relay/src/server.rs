//! The relay server: matches students to hosts by join code and pipes their
//! WebSockets together. It never sees plaintext (see [`crate::secure`]) and
//! keeps nothing on disk; everything here lives only as long as a connection.
//!
//! Serve it behind a TLS terminator (Caddy, nginx, a platform's HTTPS proxy):
//! students and hosts connect with `wss://`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use deskcheck_protocol::normalize_join_code;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;

use crate::{ACCEPT_PATH, CONTROL_TIMEOUT_SECS, Control, HOST_PATH, JOIN_PATH, MAX_FRAME, random_token};

#[derive(Debug, Clone)]
pub struct Config {
    /// When set, hosts must present this token to register a code. Students
    /// never need it. Use it to keep a department relay for its own courses.
    pub host_token: Option<String>,
    pub max_hosts: usize,
    pub max_students_per_host: usize,
    /// How long a code stays reserved for its host after the host's control
    /// connection drops, so a brief outage or restart keeps the same code.
    pub reservation: Duration,
    /// How long a student waits for the host to pick up.
    pub accept_timeout: Duration,
    /// A relayed connection with no traffic from the student for this long is
    /// closed. Students ping every few seconds, so this only catches the dead.
    pub idle_timeout: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            host_token: None,
            max_hosts: 2_000,
            max_students_per_host: 600,
            reservation: Duration::from_secs(15 * 60),
            accept_timeout: Duration::from_secs(10),
            idle_timeout: Duration::from_secs(120),
        }
    }
}

struct Relay {
    config: Config,
    hosts: Mutex<HashMap<String, Host>>,
    /// Students waiting for their host to accept, by ticket.
    pending: Mutex<HashMap<String, oneshot::Sender<WebSocket>>>,
}

struct Host {
    key: String,
    /// The live control channel, tagged so a replaced one can't unregister
    /// its successor when it finally closes.
    control: Option<(u64, mpsc::UnboundedSender<Control>)>,
    generation: u64,
    released_at: Option<Instant>,
    students: Arc<AtomicUsize>,
}

impl Relay {
    fn hosts(&self) -> std::sync::MutexGuard<'_, HashMap<String, Host>> {
        self.hosts.lock().expect("relay hosts")
    }

    fn pending(&self) -> std::sync::MutexGuard<'_, HashMap<String, oneshot::Sender<WebSocket>>> {
        self.pending.lock().expect("relay pending")
    }

    /// Forgets codes whose host has been gone longer than the reservation.
    fn expire(&self, hosts: &mut HashMap<String, Host>) {
        let reservation = self.config.reservation;
        hosts.retain(|_, h| h.control.is_some() || h.released_at.is_none_or(|t| t.elapsed() < reservation));
    }
}

pub fn router(config: Config) -> Router {
    let relay = Arc::new(Relay { config, hosts: Mutex::default(), pending: Mutex::default() });
    Router::new()
        .route("/", get(|| async { "Deskcheck relay\n" }))
        .route("/healthz", get(|| async { "ok\n" }))
        .route(HOST_PATH, get(host))
        .route(JOIN_PATH, get(join))
        .route(ACCEPT_PATH, get(accept))
        .with_state(relay)
}

fn refuse(status: StatusCode, message: &'static str) -> Response {
    (status, message).into_response()
}

// ---------------------------------------------------------------------------
// Hosts
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct HostQuery {
    code: String,
    key: String,
    token: Option<String>,
}

async fn host(ws: WebSocketUpgrade, Query(q): Query<HostQuery>, State(relay): State<Arc<Relay>>) -> Response {
    let Some(code) = normalize_join_code(&q.code) else {
        return refuse(StatusCode::BAD_REQUEST, "invalid join code");
    };
    if !(16..=128).contains(&q.key.len()) {
        return refuse(StatusCode::BAD_REQUEST, "invalid key");
    }
    if let Some(expected) = &relay.config.host_token
        && !q.token.as_deref().is_some_and(|t| same(t.as_bytes(), expected.as_bytes()))
    {
        return refuse(StatusCode::UNAUTHORIZED, "this relay needs a host token");
    }
    {
        let mut hosts = relay.hosts();
        relay.expire(&mut hosts);
        match hosts.get(&code) {
            Some(h) if !same(h.key.as_bytes(), q.key.as_bytes()) => {
                return refuse(StatusCode::CONFLICT, "this code is in use by another host");
            }
            None if hosts.len() >= relay.config.max_hosts => {
                return refuse(StatusCode::SERVICE_UNAVAILABLE, "the relay is full");
            }
            _ => {}
        }
    }
    ws.max_message_size(4 * 1024).on_upgrade(move |socket| host_control(socket, relay, code, q.key))
}

async fn host_control(mut socket: WebSocket, relay: Arc<Relay>, code: String, key: String) {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let generation = {
        let mut hosts = relay.hosts();
        // Checked again: another host may have registered during the upgrade.
        let host = hosts.entry(code.clone()).or_insert_with(|| Host {
            key: key.clone(),
            control: None,
            generation: 0,
            released_at: None,
            students: Arc::default(),
        });
        same(host.key.as_bytes(), key.as_bytes()).then(|| {
            host.generation += 1;
            host.control = Some((host.generation, tx));
            host.released_at = None;
            host.generation
        })
    };
    let Some(generation) = generation else {
        let _ = socket.send(Message::Close(None)).await;
        return;
    };
    tracing::info!(%code, "host registered");

    let silence = Duration::from_secs(CONTROL_TIMEOUT_SECS);
    let mut ok = send_control(&mut socket, &Control::Ready).await;
    while ok {
        tokio::select! {
            out = rx.recv() => match out {
                Some(control) => ok = send_control(&mut socket, &control).await,
                // Replaced by a newer connection from the same host.
                None => break,
            },
            frame = timeout(silence, socket.recv()) => match frame {
                Ok(Some(Ok(Message::Text(text)))) => {
                    if serde_json::from_str::<Control>(text.as_str()).is_ok_and(|c| c == Control::Ping) {
                        ok = send_control(&mut socket, &Control::Pong).await;
                    }
                }
                Ok(Some(Ok(Message::Close(_)) | Err(_)) | None) | Err(_) => break,
                Ok(Some(Ok(_))) => {}
            },
        }
    }

    let mut hosts = relay.hosts();
    if let Some(host) = hosts.get_mut(&code)
        && host.control.as_ref().is_some_and(|(g, _)| *g == generation)
    {
        host.control = None;
        host.released_at = Some(Instant::now());
        tracing::info!(%code, "host disconnected; code reserved");
    }
}

async fn send_control(socket: &mut WebSocket, control: &Control) -> bool {
    let text = serde_json::to_string(control).expect("control serializes");
    socket.send(Message::Text(text.into())).await.is_ok()
}

// ---------------------------------------------------------------------------
// Students
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct JoinQuery {
    code: String,
}

async fn join(ws: WebSocketUpgrade, Query(q): Query<JoinQuery>, State(relay): State<Arc<Relay>>) -> Response {
    let Some(code) = normalize_join_code(&q.code) else {
        return refuse(StatusCode::BAD_REQUEST, "invalid join code");
    };
    {
        let hosts = relay.hosts();
        match hosts.get(&code) {
            Some(h) if h.control.is_some() => {
                if h.students.load(Ordering::Relaxed) >= relay.config.max_students_per_host {
                    return refuse(StatusCode::SERVICE_UNAVAILABLE, "too many students for this exam");
                }
            }
            _ => return refuse(StatusCode::NOT_FOUND, "no exam with this code is using the relay"),
        }
    }
    ws.max_message_size(MAX_FRAME).max_frame_size(MAX_FRAME).on_upgrade(move |socket| student(socket, relay, code))
}

async fn student(socket: WebSocket, relay: Arc<Relay>, code: String) {
    let ticket = random_token(16);
    let (tx, rx) = oneshot::channel();
    relay.pending().insert(ticket.clone(), tx);

    let announced = {
        let hosts = relay.hosts();
        hosts.get(&code).and_then(|h| {
            let (_, control) = h.control.as_ref()?;
            control.send(Control::Incoming { ticket: ticket.clone() }).ok()?;
            Some(Arc::clone(&h.students))
        })
    };
    let host_socket = match announced {
        Some(_) => timeout(relay.config.accept_timeout, rx).await.ok().and_then(Result::ok),
        None => None,
    };
    relay.pending().remove(&ticket);
    let (Some(host_socket), Some(students)) = (host_socket, announced) else {
        let mut socket = socket;
        let _ = socket.send(Message::Close(None)).await;
        return;
    };

    students.fetch_add(1, Ordering::Relaxed);
    pipe(socket, host_socket, relay.config.idle_timeout).await;
    students.fetch_sub(1, Ordering::Relaxed);
}

#[derive(Deserialize)]
struct AcceptQuery {
    ticket: String,
}

async fn accept(ws: WebSocketUpgrade, Query(q): Query<AcceptQuery>, State(relay): State<Arc<Relay>>) -> Response {
    let Some(waiting) = relay.pending().remove(&q.ticket) else {
        return refuse(StatusCode::NOT_FOUND, "no student is waiting with this ticket");
    };
    ws.max_message_size(MAX_FRAME).max_frame_size(MAX_FRAME).on_upgrade(move |socket| async move {
        // If the student gave up meanwhile, this socket just closes.
        let _ = waiting.send(socket);
    })
}

/// Forwards binary frames both ways until either side closes or the student
/// goes quiet. Pings are answered per hop, not forwarded.
async fn pipe(student: WebSocket, host: WebSocket, idle: Duration) {
    let (mut student_tx, mut student_rx) = student.split();
    let (mut host_tx, mut host_rx) = host.split();
    let up = async {
        while let Ok(Some(Ok(frame))) = timeout(idle, student_rx.next()).await {
            match frame {
                Message::Binary(bytes) => {
                    if host_tx.send(Message::Binary(bytes)).await.is_err() {
                        break;
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
    };
    let down = async {
        while let Some(Ok(frame)) = host_rx.next().await {
            match frame {
                Message::Binary(bytes) => {
                    if student_tx.send(Message::Binary(bytes)).await.is_err() {
                        break;
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
    };
    tokio::select! {
        () = up => {}
        () = down => {}
    }
    let _ = student_tx.send(Message::Close(None)).await;
    let _ = host_tx.send(Message::Close(None)).await;
}

/// Compares secrets without leaking how much of them matched.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
