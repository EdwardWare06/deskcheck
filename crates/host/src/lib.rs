//! The exam host, embedded in the instructor app.
//!
//! [`start`] opens (or resumes) a session, starts the student server and LAN
//! advertisement, and returns a [`HostHandle`] for the instructor UI.

mod discovery;
mod relay;
mod replay;
mod run;
mod server;
mod session;
mod store;
pub mod types;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::thread;
use std::time::Duration;

use deskcheck_exam_format::Exam;
use deskcheck_protocol::{JOIN_CODE_ALPHABET, JOIN_CODE_LENGTH};
use tokio::sync::{broadcast, oneshot};

pub use relay::{RelayConfig, RelayStatus};
pub use run::CodeRunner;
pub use session::{Command, GRACE_MS};
pub use types::*;

use session::{Input, Session, SessionMeta};
use store::Store;

/// The port students connect to by default. Any free port is used if it is
/// taken.
pub use deskcheck_protocol::DEFAULT_PORT;

pub struct HostConfig {
    /// Folder holding this session's database.
    pub session_dir: PathBuf,
    /// `Some` to create a new session; `None` to resume the one in `session_dir`.
    pub exam: Option<Exam>,
    pub instructor: String,
    pub port: u16,
    /// Advertise on the LAN with mDNS.
    pub advertise: bool,
    /// Student IDs allowed to join; `None` admits anyone with the code.
    pub roster: Option<Vec<String>>,
    /// Extra minutes for particular student IDs (saved accommodations), given
    /// as each of them joins. Ignored when resuming: the session kept them.
    pub accommodations: Option<HashMap<String, u32>>,
    /// Runs students' code when they press Run; `None` turns Run off.
    pub runner: Option<Arc<dyn CodeRunner>>,
    /// Also accept students through this relay, for networks where they
    /// can't reach this computer directly.
    pub relay: Option<RelayConfig>,
}

#[derive(Debug, thiserror::Error)]
pub enum HostError {
    #[error("couldn't open the session data: {0}")]
    Store(#[from] store::StoreError),
    #[error("couldn't start the exam server: {0}")]
    Io(#[from] std::io::Error),
    #[error("the host has stopped")]
    Stopped,
    #[error("{0}")]
    Failed(String),
}

pub struct HostHandle {
    inbox: std::sync::mpsc::Sender<Input>,
    events: broadcast::Sender<HostEvent>,
    join_code: String,
    port: u16,
    server: tokio::task::JoinHandle<()>,
    relay: Option<tokio::task::JoinHandle<()>>,
    relay_status: relay::SharedStatus,
    actor: Option<thread::JoinHandle<()>>,
    _advertisement: Option<discovery::Advertisement>,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn new_join_code() -> String {
    let alphabet: Vec<char> = JOIN_CODE_ALPHABET.chars().collect();
    let mut bytes = [0u8; JOIN_CODE_LENGTH];
    getrandom::fill(&mut bytes).expect("OS random source");
    // 256 % 30 leaves a slight bias toward the first characters; irrelevant
    // for a code that only has to be hard to guess for the length of an exam.
    bytes.iter().map(|b| alphabet[*b as usize % alphabet.len()]).collect()
}

pub fn session_db_path(dir: &Path) -> PathBuf {
    dir.join("session.sqlite")
}

/// This computer's addresses on the local network, most likely first.
pub fn lan_addresses() -> Vec<String> {
    discovery::lan_addresses()
}

/// A session read back from disk after hosting has stopped, for its results.
/// Nothing listens for students; the only write is [`Archive::close`].
pub struct Archive {
    session: Session,
}

impl Archive {
    pub fn open(session_dir: &Path) -> Result<Self, HostError> {
        let path = session_db_path(session_dir);
        if !path.exists() {
            return Err(HostError::Io(std::io::Error::new(std::io::ErrorKind::NotFound, "the session has no data")));
        }
        let store = Store::open(&path)?;
        let (events, _) = broadcast::channel(1);
        let meta = SessionMeta { instructor: String::new(), join_code: String::new(), port: 0, lan_addresses: Vec::new() };
        Ok(Self { session: Session::restore(meta, store, events)? })
    }

    pub fn exam(&self) -> &Exam {
        self.session.exam()
    }

    pub fn snapshot(&self) -> SessionSnapshot {
        self.session.snapshot(now_ms())
    }

    pub fn detail(&self, key: &str) -> Option<StudentDetail> {
        self.session.detail(key, now_ms())
    }

    /// How a student wrote one answer: `file` names the code file, or is
    /// empty for a written answer.
    pub fn replay(&self, key: &str, question_id: &str, file: &str) -> Option<EditReplay> {
        self.session.replay(key, question_id, file)
    }

    /// Close a stopped session for good, submitting whatever students hadn't.
    pub fn close(&mut self) -> Result<(), HostError> {
        Ok(self.session.close(now_ms())?)
    }
}

/// Start hosting. Must be called within a Tokio runtime.
pub async fn start(config: HostConfig) -> Result<HostHandle, HostError> {
    std::fs::create_dir_all(&config.session_dir)?;
    let store = Store::open(&session_db_path(&config.session_dir))?;

    let listener = server::bind(config.port).await?;
    let port = listener.local_addr()?.port();
    let (events, _) = broadcast::channel(1024);

    let meta = SessionMeta {
        instructor: config.instructor,
        join_code: new_join_code(),
        port,
        lan_addresses: discovery::lan_addresses(),
    };
    let mut session = match config.exam {
        Some(exam) => Session::create(exam, meta, store, events.clone())?,
        None => Session::restore(meta, store, events.clone())?,
    };
    if config.roster.is_some() {
        session.set_roster(config.roster)?;
    }
    if let Some(extra) = config.accommodations.filter(|a| !a.is_empty()) {
        session.set_accommodations(extra)?;
    }
    if let Some(runner) = config.runner {
        session.set_runs(run::RunPool::start(Arc::clone(&runner)));
        let runnable: Vec<_> = session.runnable_questions();
        if !runnable.is_empty() {
            // Downloads compilers if needed, which can take minutes; don't hold up hosting.
            let _ = thread::Builder::new().name("deskcheck-run-prepare".into()).spawn(move || runner.prepare(&runnable));
        }
    }
    let join_code = session.join_code().to_owned();
    let exam_title = session.snapshot(now_ms()).exam_title;

    let (inbox, rx) = std::sync::mpsc::channel::<Input>();
    let actor = thread::Builder::new().name("deskcheck-session".into()).spawn(move || {
        loop {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(input) => {
                    if !session.handle(input, now_ms()) {
                        break;
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
            session.tick(now_ms());
        }
    })?;

    let state = server::ServerState {
        inbox: inbox.clone(),
        next_conn: Arc::new(AtomicU64::new(1)),
        info: Arc::new(server::ServerInfo {
            join_code: join_code.clone(),
            exam_title,
            protocol: deskcheck_protocol::PROTOCOL_VERSION,
        }),
    };
    let relay_status: relay::SharedStatus = Arc::new(std::sync::Mutex::new(RelayStatus::Off));
    let relay = config.relay.map(|r| relay::spawn(r, join_code.clone(), state.clone(), Arc::clone(&relay_status)));
    let app = server::router(state);
    let server = tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            tracing::error!(error = %e, "exam server stopped");
        }
    });

    let advertisement = if config.advertise {
        match discovery::Advertisement::start(&join_code, port) {
            Ok(a) => Some(a),
            Err(e) => {
                tracing::warn!(error = %e, "LAN advertisement unavailable");
                None
            }
        }
    } else {
        None
    };

    tracing::info!(%join_code, port, "hosting exam");
    Ok(HostHandle {
        inbox,
        events,
        join_code,
        port,
        server,
        relay,
        relay_status,
        actor: Some(actor),
        _advertisement: advertisement,
    })
}

impl HostHandle {
    pub fn join_code(&self) -> &str {
        &self.join_code
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn relay_status(&self) -> RelayStatus {
        self.relay_status.lock().expect("relay status").clone()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<HostEvent> {
        self.events.subscribe()
    }

    async fn ask<T>(&self, make: impl FnOnce(oneshot::Sender<T>) -> Input) -> Result<T, HostError> {
        let (tx, rx) = oneshot::channel();
        self.inbox.send(make(tx)).map_err(|_| HostError::Stopped)?;
        rx.await.map_err(|_| HostError::Stopped)
    }

    pub async fn command(&self, cmd: Command) -> Result<Result<(), String>, HostError> {
        self.ask(|reply| Input::Command { cmd, reply }).await
    }

    pub async fn snapshot(&self) -> Result<SessionSnapshot, HostError> {
        self.ask(|reply| Input::Snapshot { reply }).await
    }

    pub async fn detail(&self, key: String) -> Result<Option<StudentDetail>, HostError> {
        self.ask(|reply| Input::Detail { key, reply }).await
    }

    /// See [`Archive::replay`].
    pub async fn replay(&self, key: String, question_id: String, file: String) -> Result<Option<EditReplay>, HostError> {
        self.ask(|reply| Input::Replay { key, question_id, file, reply }).await
    }

    /// Close the session for good before stopping: ends the exam if it's
    /// still going and submits every student who hasn't submitted.
    pub async fn close(&self) -> Result<(), HostError> {
        self.ask(|reply| Input::Close { reply }).await?.map_err(HostError::Failed)
    }

    /// Stop serving. Everything is already on disk, so this loses nothing.
    pub fn shutdown(self) {
        drop(self);
    }
}

impl Drop for HostHandle {
    fn drop(&mut self) {
        let _ = self.inbox.send(Input::Shutdown);
        self.server.abort();
        if let Some(relay) = &self.relay {
            relay.abort();
        }
        if let Some(actor) = self.actor.take() {
            let _ = actor.join();
        }
    }
}

#[cfg(test)]
mod session_tests;
