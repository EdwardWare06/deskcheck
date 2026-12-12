//! Live exams: joining a session hosted on the instructor's computer.

mod client;
mod discover;
mod journal;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use deskcheck_exam_format::FileContent;
use deskcheck_protocol::{IntegrityEvent, JournalBody, RunResult, normalize_join_code};
use serde::Serialize;
use tauri::{AppHandle, Emitter as _, Manager, Runtime};
use tokio::sync::{mpsc, oneshot};
use ts_rs::TS;

pub use client::LiveEvent;
use client::{Client, Cmd};
use journal::{LocalJournal, SavedSession};

#[derive(Default)]
pub struct LiveState {
    running: Mutex<Option<Running>>,
}

struct Running {
    code: String,
    cmds: mpsc::UnboundedSender<Cmd>,
}

impl LiveState {
    fn sender(&self) -> Result<mpsc::UnboundedSender<Cmd>, String> {
        self.running
            .lock()
            .expect("live state")
            .as_ref()
            .filter(|r| !r.cmds.is_closed())
            .map(|r| r.cmds.clone())
            .ok_or_else(|| "You're not in an exam.".to_owned())
    }

    /// Integrity events go into the journal like everything else, so they
    /// survive disconnections and reach the host in order.
    pub fn record_integrity(&self, event: IntegrityEvent) {
        if let Ok(tx) = self.sender() {
            let _ = tx.send(Cmd::Journal { bodies: vec![JournalBody::Integrity { event }], reply: None });
        }
    }
}

/// A session this computer was in when the app last closed.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ResumeInfo {
    pub code: String,
    pub name: String,
    pub student_id: String,
    pub exam_title: Option<String>,
    pub address: Option<String>,
}

fn journal_path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create the app's data folder: {e}"))?;
    Ok(dir.join("live.sqlite"))
}

fn same_student(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Join (or rejoin) the exam with this code. Progress arrives as
/// `live-event` events; listen before calling.
#[tauri::command]
pub fn live_join<R: Runtime>(
    app: AppHandle<R>,
    code: String,
    name: String,
    student_id: String,
    address: Option<String>,
) -> Result<(), String> {
    let code = normalize_join_code(&code).ok_or_else(|| "That isn't a valid exam code. Codes are six letters and numbers, like K7M-4QX.".to_owned())?;
    let state = app.state::<LiveState>();
    // Held until the client is registered, so two overlapping joins (React
    // mounts effects twice in development) can't start two clients.
    let mut running = state.running.lock().expect("live state");
    if let Some(r) = running.as_ref().filter(|r| !r.cmds.is_closed()) {
        if r.code == code {
            // Already connected (the window reloaded): send the state again.
            let _ = r.cmds.send(Cmd::Replay);
            return Ok(());
        }
        let (tx, _) = oneshot::channel();
        let _ = r.cmds.send(Cmd::Leave { reply: tx });
    }
    *running = None;

    let journal = LocalJournal::open(&journal_path(&app)?).map_err(|e| format!("Couldn't open local storage: {e}"))?;
    let saved = journal.session().map_err(|e| e.to_string())?;
    let typed = address.map(|a| a.trim().to_owned()).filter(|a| !a.is_empty());
    // A typed relay is used instead of this build's relay; anything else is
    // the instructor's computer on the local network.
    let (manual_address, typed_relay) = match typed {
        Some(a) if crate::relay::is_relay_address(&a) => {
            if deskcheck_relay::ws_base(&a).is_none() {
                return Err("That relay address isn't valid. It looks like https://relay.example.edu.".into());
            }
            (None, Some(a))
        }
        other => (other, None),
    };
    let (session, resumed) = match saved {
        Some(s) if s.code == code && same_student(&s.student_id, &student_id) => (s, true),
        _ => {
            journal.clear().map_err(|e| e.to_string())?;
            let session = SavedSession {
                code: code.clone(),
                name: name.trim().to_owned(),
                student_id: student_id.trim().to_owned(),
                address: manual_address.clone(),
                relay: typed_relay.clone(),
                token: None,
                exam_title: None,
                started: false,
                acked: 0,
            };
            journal.save_session(&session).map_err(|e| e.to_string())?;
            (session, false)
        }
    };
    let restarted_mid_exam = resumed && session.started && session.token.is_some();

    let handle = app.clone();
    let emit: client::Emitter = Arc::new(move |event: LiveEvent| {
        let _ = handle.emit("live-event", event);
    });
    let relay = typed_relay.or_else(|| session.relay.clone()).or_else(crate::relay::address);
    let mut client = Client::new(emit, journal, session, manual_address, relay);
    if restarted_mid_exam {
        client.note_restart();
    }
    let (tx, rx) = mpsc::unbounded_channel();
    *running = Some(Running { code, cmds: tx });
    drop(running);
    tauri::async_runtime::spawn(client.run(rx));
    Ok(())
}

#[tauri::command]
pub async fn live_journal<R: Runtime>(app: AppHandle<R>, bodies: Vec<JournalBody>) -> Result<(), String> {
    let tx = app.state::<LiveState>().sender()?;
    let (reply, rx) = oneshot::channel();
    tx.send(Cmd::Journal { bodies, reply: Some(reply) }).map_err(|_| "The exam connection stopped.".to_owned())?;
    rx.await.map_err(|_| "The exam connection stopped.".to_owned())?
}

#[tauri::command]
pub async fn live_run<R: Runtime>(
    app: AppHandle<R>,
    question_id: String,
    files: Vec<FileContent>,
    stdin: String,
) -> Result<RunResult, String> {
    let tx = app.state::<LiveState>().sender()?;
    let (reply, rx) = oneshot::channel();
    tx.send(Cmd::Run { question_id, files, stdin, reply }).map_err(|_| "The exam connection stopped.".to_owned())?;
    rx.await.map_err(|_| "The exam connection stopped.".to_owned())
}

/// Ask to submit. The receipt arrives as a `submitted` host message, which
/// may take until the connection is back if the student is offline.
#[tauri::command]
pub fn live_submit<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    let tx = app.state::<LiveState>().sender()?;
    tx.send(Cmd::Submit).map_err(|_| "The exam connection stopped.".to_owned())
}

/// Returns false when offline (the message was not sent).
#[tauri::command]
pub async fn live_ask<R: Runtime>(app: AppHandle<R>, text: String) -> Result<bool, String> {
    let tx = app.state::<LiveState>().sender()?;
    let (reply, rx) = oneshot::channel();
    tx.send(Cmd::Ask { text, reply }).map_err(|_| "The exam connection stopped.".to_owned())?;
    rx.await.map_err(|_| "The exam connection stopped.".to_owned())
}

/// Leave the session and forget it on this computer.
#[tauri::command]
pub async fn live_leave<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    let state = app.state::<LiveState>();
    let running = state.running.lock().expect("live state").take();
    if let Some(r) = running {
        let (reply, rx) = oneshot::channel();
        if r.cmds.send(Cmd::Leave { reply }).is_ok() {
            let _ = rx.await;
            return Ok(());
        }
    }
    // No client running: clear whatever a previous run left behind.
    let journal = LocalJournal::open(&journal_path(&app)?).map_err(|e| e.to_string())?;
    journal.clear().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn live_resume_info<R: Runtime>(app: AppHandle<R>) -> Result<Option<ResumeInfo>, String> {
    let journal = LocalJournal::open(&journal_path(&app)?).map_err(|e| e.to_string())?;
    Ok(journal.session().map_err(|e| e.to_string())?.map(|s| ResumeInfo {
        code: s.code,
        name: s.name,
        student_id: s.student_id,
        exam_title: s.exam_title,
        address: s.address,
    }))
}
