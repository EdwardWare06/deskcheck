//! Hosting an exam from the instructor's computer.
//!
//! Each session gets a folder under `sessions/` holding the host's database, a
//! copy of the exam as it was when hosting started, and a small record for the
//! session list. Quitting the app never loses a session: on the next launch it
//! can be resumed with the same join code, and students reconnect by themselves.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use deskcheck_exam_format::{Exam, GradeOutcome, GradingMethod, auto_grade, grading_method, parse_exam, to_toml};
use deskcheck_host::{
    Archive, Command, HostConfig, HostHandle, HostPhase, QuestionSummary, RelayStatus, SessionSnapshot, StudentDetail, StudentStatus,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use ts_rs::TS;

use super::coderun::ExamRunner;
use super::grading::{GradeBook, effective_points, was_given};
use super::library::{exam_path, exams_dir};
use crate::integrity::now_ms;

#[derive(Default)]
pub struct Hosting {
    active: tokio::sync::Mutex<Option<Active>>,
}

struct Active {
    handle: HostHandle,
    record: SessionRecord,
    exam: Exam,
    dir: PathBuf,
    forward: tauri::async_runtime::JoinHandle<()>,
}

/// A hosted session, for the list of sessions that can be resumed.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionRecord {
    pub id: String,
    pub exam_id: String,
    pub exam_title: String,
    pub course: Option<String>,
    pub instructor: String,
    #[ts(type = "number")]
    pub created_at: u64,
    /// Closed by the instructor; no longer offered for resuming.
    pub closed: bool,
    /// Counts as of the last time hosting stopped. Missing for a session that
    /// has never been stopped cleanly; filled in when the list is read.
    #[serde(default)]
    #[ts(optional)]
    pub stats: Option<SessionStats>,
    /// The session this one is a makeup exam for: the same exam, for students
    /// who missed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub makeup_of: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionStats {
    pub phase: HostPhase,
    pub students: u32,
    pub submitted: u32,
    /// Students with at least one flagged event.
    pub flagged: u32,
    #[ts(type = "number | null")]
    pub started_at: Option<u64>,
}

impl SessionStats {
    fn of(snapshot: &SessionSnapshot) -> Self {
        let present = snapshot.students.iter().filter(|s| s.status != StudentStatus::Removed);
        Self {
            phase: snapshot.phase,
            students: present.clone().count() as u32,
            submitted: present.clone().filter(|s| s.status == StudentStatus::Submitted).count() as u32,
            flagged: present.filter(|s| s.flags > 0).count() as u32,
            started_at: snapshot.started_at,
        }
    }
}

/// What this computer looks like to students, for the instructor's home page.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct HostEnvironment {
    /// Addresses on the local network, most likely first.
    pub lan_addresses: Vec<String>,
    pub port: u16,
    /// Whether the usual port is free (or already used by this app's session).
    pub port_available: bool,
    /// The relay students off this network can join through, if this build
    /// has one.
    pub relay: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct StudentResult {
    pub key: String,
    pub name: String,
    pub student_id: String,
    pub status: StudentStatus,
    #[ts(type = "number | null")]
    pub submitted_at: Option<u64>,
    /// Points so far: automatic grades, with the instructor's grades taking precedence.
    pub points: f64,
    /// What this student's questions are worth. The same for everyone unless
    /// the exam has pools whose questions are worth different points.
    pub total_points: f64,
    /// Questions with no points yet (waiting for the instructor).
    pub ungraded: u32,
    pub flags: u32,
    pub notices: u32,
    /// One per question, in exam order: the automatic grade, or `None` for a
    /// question this student wasn't given (from a question pool).
    pub outcomes: Vec<Option<GradeOutcome>>,
    /// One per question, in exam order: the points that count, if graded yet.
    #[ts(type = "Array<number | null>")]
    pub scores: Vec<Option<f64>>,
    /// One per question: whether the instructor graded it by hand.
    pub by_hand: Vec<bool>,
    /// One per question: the instructor's comment, if any.
    #[ts(type = "Array<string | null>")]
    pub comments: Vec<Option<String>>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ResultsTable {
    pub exam_title: String,
    pub questions: Vec<QuestionSummary>,
    /// What a student's exam is worth; see [`Exam::total_points`].
    pub total_points: f64,
    /// The most a student can earn from automatically graded questions.
    pub auto_points: f64,
    pub students: Vec<StudentResult>,
}

fn sessions_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("sessions");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Scratch space for compiling and running code.
pub(crate) fn runs_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("runs");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

pub(super) fn session_dir<R: Runtime>(app: &AppHandle<R>, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("That isn't a valid session id.".into());
    }
    Ok(sessions_dir(app)?.join(id))
}

fn save_record(dir: &Path, record: &SessionRecord) -> Result<(), String> {
    let json = serde_json::to_string_pretty(record).expect("record serializes");
    std::fs::write(dir.join("session.json"), json).map_err(|e| e.to_string())
}

fn load_record(dir: &Path) -> Result<SessionRecord, String> {
    let json = std::fs::read_to_string(dir.join("session.json")).map_err(|_| "That session no longer exists.".to_owned())?;
    serde_json::from_str(&json).map_err(|e| e.to_string())
}

/// Every session in `sessions/`, newest first. Records without counts get
/// them from the session's data, and keep them.
fn all_records(root: &Path) -> Vec<(PathBuf, SessionRecord)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else { return out };
    for entry in entries.flatten() {
        let dir = entry.path();
        let Ok(mut record) = load_record(&dir) else { continue };
        if record.stats.is_none()
            && let Ok(archive) = Archive::open(&dir)
        {
            record.stats = Some(SessionStats::of(&archive.snapshot()));
            let _ = save_record(&dir, &record);
        }
        out.push((dir, record));
    }
    out.sort_by_key(|(_, r)| std::cmp::Reverse(r.created_at));
    out
}

/// Grade every student's answers. `details` holds each student's detail by key.
pub(super) fn results_table(
    exam: &Exam,
    snapshot: SessionSnapshot,
    mut details: HashMap<String, StudentDetail>,
    book: &GradeBook,
) -> ResultsTable {
    let automatic = Exam {
        questions: exam.questions.iter().filter(|q| grading_method(q) == GradingMethod::Automatic).cloned().collect(),
        ..exam.clone()
    };

    let students = snapshot
        .students
        .into_iter()
        .map(|s| {
            let detail = details.remove(&s.key);
            let n = exam.questions.len();
            let (mut outcomes, mut scores, mut by_hand, mut comments) =
                (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
            let mut total_points = 0.0;
            for q in &exam.questions {
                if !was_given(detail.as_ref(), &q.id) {
                    outcomes.push(None);
                    scores.push(None);
                    by_hand.push(false);
                    comments.push(None);
                    continue;
                }
                total_points += q.points;
                let answer = detail
                    .as_ref()
                    .and_then(|d| d.answers.iter().find(|a| a.question_id == q.id))
                    .map(|a| &a.answer);
                let outcome = auto_grade(q, answer);
                let hand = book.get(&s.key, &q.id);
                scores.push(effective_points(&outcome, hand));
                by_hand.push(hand.is_some());
                comments.push(hand.and_then(|h| h.comment.clone()));
                outcomes.push(Some(outcome));
            }
            let ungraded = outcomes.iter().zip(&scores).filter(|(o, p)| o.is_some() && p.is_none()).count() as u32;
            StudentResult {
                key: s.key,
                name: s.name,
                student_id: s.student_id,
                status: s.status,
                submitted_at: s.submitted_at,
                points: scores.iter().flatten().sum(),
                total_points,
                ungraded,
                flags: s.flags,
                notices: s.notices,
                outcomes,
                scores,
                by_hand,
                comments,
            }
        })
        .collect();

    ResultsTable {
        exam_title: exam.title.clone(),
        questions: snapshot.questions,
        total_points: exam.total_points(),
        auto_points: automatic.total_points(),
        students,
    }
}

/// A session's exam, students and answers, from the running host or from disk.
pub(super) struct SessionData {
    pub exam: Exam,
    pub snapshot: SessionSnapshot,
    pub details: HashMap<String, StudentDetail>,
    pub dir: PathBuf,
}

async fn live_data(active: &Active) -> Result<SessionData, String> {
    let snapshot = active.handle.snapshot().await.map_err(|e| e.to_string())?;
    let mut details = HashMap::new();
    for s in &snapshot.students {
        if let Some(d) = active.handle.detail(s.key.clone()).await.map_err(|e| e.to_string())? {
            details.insert(s.key.clone(), d);
        }
    }
    Ok(SessionData { exam: active.exam.clone(), snapshot, details, dir: active.dir.clone() })
}

pub(super) async fn load_session<R: Runtime>(
    app: &AppHandle<R>,
    hosting: &Hosting,
    session_id: &str,
) -> Result<SessionData, String> {
    {
        let slot = hosting.active.lock().await;
        if let Some(active) = slot.as_ref().filter(|a| a.record.id == session_id) {
            return live_data(active).await;
        }
    }
    let dir = session_dir(app, session_id)?;
    let archive = Archive::open(&dir).map_err(|e| e.to_string())?;
    let snapshot = archive.snapshot();
    let details = snapshot.students.iter().filter_map(|s| Some((s.key.clone(), archive.detail(&s.key)?))).collect();
    Ok(SessionData { exam: archive.exam().clone(), snapshot, details, dir })
}

fn results_of(data: SessionData) -> Result<ResultsTable, String> {
    let book = GradeBook::load(&data.dir)?;
    Ok(results_table(&data.exam, data.snapshot, data.details, &book))
}

fn new_session_id() -> String {
    let mut bytes = [0u8; 3];
    let _ = getrandom::fill(&mut bytes);
    format!("{}-{:02x}{:02x}{:02x}", now_ms(), bytes[0], bytes[1], bytes[2])
}

/// Who may join a new session, and the extra time some of them get.
#[derive(Default)]
struct Admission {
    roster: Option<Vec<String>>,
    accommodations: Option<HashMap<String, u32>>,
}

async fn begin<R: Runtime>(
    app: &AppHandle<R>,
    slot: &mut Option<Active>,
    record: SessionRecord,
    exam: Exam,
    dir: PathBuf,
    new: bool,
    admission: Admission,
) -> Result<SessionSnapshot, String> {
    let handle = deskcheck_host::start(HostConfig {
        session_dir: dir.clone(),
        exam: new.then(|| exam.clone()),
        instructor: record.instructor.clone(),
        port: deskcheck_host::DEFAULT_PORT,
        advertise: true,
        roster: admission.roster,
        accommodations: admission.accommodations,
        runner: Some(Arc::new(ExamRunner::new(runs_dir(app)?))),
        relay: crate::relay::host_config(&app.path().app_data_dir().map_err(|e| e.to_string())?),
    })
    .await
    .map_err(|e| e.to_string())?;

    // Everything the host reports goes to the window as it happens.
    let mut events = handle.subscribe();
    let emitter = app.clone();
    let forward = tauri::async_runtime::spawn(async move {
        loop {
            match events.recv().await {
                Ok(event) => {
                    let _ = emitter.emit("host-event", event);
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    let snapshot = handle.snapshot().await.map_err(|e| e.to_string())?;
    *slot = Some(Active { handle, record, exam, dir, forward });
    Ok(snapshot)
}

#[tauri::command]
pub async fn host_start<R: Runtime>(
    app: AppHandle<R>,
    hosting: State<'_, Hosting>,
    exam_id: String,
    instructor: String,
    roster: Option<Vec<String>>,
    makeup_of: Option<String>,
) -> Result<SessionSnapshot, String> {
    let mut slot = hosting.active.lock().await;
    if slot.is_some() {
        return Err("A session is already running. Close it before hosting another exam.".into());
    }
    // A makeup uses the exam exactly as the original session had it, even if
    // the library copy has been edited since.
    let (exam_id, source) = match &makeup_of {
        Some(original) => {
            let dir = session_dir(&app, original)?;
            let record = load_record(&dir)?;
            let source = std::fs::read_to_string(dir.join("exam.deskcheck.toml"))
                .map_err(|_| "The original session's exam is missing.".to_owned())?;
            (record.exam_id, source)
        }
        None => {
            (exam_id.clone(), std::fs::read_to_string(exam_path(&exams_dir(&app)?, &exam_id)?).map_err(|e| e.to_string())?)
        }
    };
    let exam = match parse_exam(&source) {
        Ok(parsed) => parsed.exam,
        Err(e) => return Err(format!("This exam can't be hosted yet: {e}. Open it to see what to fix.")),
    };
    let instructor = instructor.trim().to_owned();
    if instructor.is_empty() {
        return Err("Enter the name students should see.".into());
    }

    let id = new_session_id();
    let dir = session_dir(&app, &id)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // The exam as hosted: later edits to the library copy don't change a
    // session in progress.
    std::fs::write(dir.join("exam.deskcheck.toml"), to_toml(&exam)).map_err(|e| e.to_string())?;
    let record = SessionRecord {
        id,
        exam_id,
        exam_title: exam.title.clone(),
        course: exam.course.clone(),
        instructor,
        created_at: now_ms(),
        closed: false,
        stats: None,
        makeup_of,
    };
    save_record(&dir, &record)?;
    let roster = roster.filter(|r| !r.is_empty());
    let extra = super::accommodations::minutes_by_id(&super::accommodations::load(&app)?, exam.duration_minutes);
    begin(&app, &mut slot, record, exam, dir, true, Admission { roster, accommodations: Some(extra) }).await
}

/// Sessions that were never closed, newest first.
#[tauri::command]
pub fn host_sessions<R: Runtime>(app: AppHandle<R>) -> Result<Vec<SessionRecord>, String> {
    Ok(all_records(&sessions_dir(&app)?).into_iter().map(|(_, r)| r).filter(|r| !r.closed).collect())
}

/// Every session ever hosted on this computer, newest first.
#[tauri::command]
pub fn session_list<R: Runtime>(app: AppHandle<R>) -> Result<Vec<SessionRecord>, String> {
    Ok(all_records(&sessions_dir(&app)?).into_iter().map(|(_, r)| r).collect())
}

/// Results for any session: the running one, or one read back from disk.
#[tauri::command]
pub async fn session_results<R: Runtime>(
    app: AppHandle<R>,
    hosting: State<'_, Hosting>,
    session_id: String,
) -> Result<ResultsTable, String> {
    results_of(load_session(&app, &hosting, &session_id).await?)
}

/// The students of any session, as the dashboard lists them.
#[tauri::command]
pub async fn session_snapshot<R: Runtime>(
    app: AppHandle<R>,
    hosting: State<'_, Hosting>,
    session_id: String,
) -> Result<SessionSnapshot, String> {
    {
        let slot = hosting.active.lock().await;
        if let Some(active) = slot.as_ref().filter(|a| a.record.id == session_id) {
            return active.handle.snapshot().await.map_err(|e| e.to_string());
        }
    }
    Ok(Archive::open(&session_dir(&app, &session_id)?).map_err(|e| e.to_string())?.snapshot())
}

#[tauri::command]
pub async fn session_detail<R: Runtime>(
    app: AppHandle<R>,
    hosting: State<'_, Hosting>,
    session_id: String,
    key: String,
) -> Result<Option<StudentDetail>, String> {
    {
        let slot = hosting.active.lock().await;
        if let Some(active) = slot.as_ref().filter(|a| a.record.id == session_id) {
            return active.handle.detail(key).await.map_err(|e| e.to_string());
        }
    }
    Ok(Archive::open(&session_dir(&app, &session_id)?).map_err(|e| e.to_string())?.detail(&key))
}

/// How a student wrote one answer, for the replay in their details. `file` is
/// the code file, or empty for a written answer. Instructor-only, like the
/// rest of a student's record: nothing here is ever sent to students.
#[tauri::command]
pub async fn session_replay<R: Runtime>(
    app: AppHandle<R>,
    hosting: State<'_, Hosting>,
    session_id: String,
    key: String,
    question_id: String,
    file: String,
) -> Result<Option<deskcheck_host::EditReplay>, String> {
    {
        let slot = hosting.active.lock().await;
        if let Some(active) = slot.as_ref().filter(|a| a.record.id == session_id) {
            return active.handle.replay(key, question_id, file).await.map_err(|e| e.to_string());
        }
    }
    let archive = Archive::open(&session_dir(&app, &session_id)?).map_err(|e| e.to_string())?;
    Ok(archive.replay(&key, &question_id, &file))
}

/// Remove a session from the list. Its folder moves to `sessions/.trash`.
#[tauri::command]
pub async fn session_delete<R: Runtime>(
    app: AppHandle<R>,
    hosting: State<'_, Hosting>,
    session_id: String,
) -> Result<(), String> {
    if hosting.active.lock().await.as_ref().is_some_and(|a| a.record.id == session_id) {
        return Err("This session is being hosted. Stop hosting it first.".into());
    }
    let dir = session_dir(&app, &session_id)?;
    let trash = sessions_dir(&app)?.join(".trash");
    std::fs::create_dir_all(&trash).map_err(|e| e.to_string())?;
    std::fs::rename(&dir, trash.join(&session_id)).map_err(|e| format!("Couldn't remove the session: {e}"))
}

/// Whether students off this network can reach the running session.
#[tauri::command]
pub async fn host_relay_status(hosting: State<'_, Hosting>) -> Result<RelayStatus, String> {
    let slot = hosting.active.lock().await;
    Ok(slot.as_ref().map_or(RelayStatus::Off, |a| a.handle.relay_status()))
}

#[tauri::command]
pub async fn host_environment(hosting: State<'_, Hosting>) -> Result<HostEnvironment, String> {
    let hosting_now = hosting.active.lock().await.is_some();
    let port = deskcheck_host::DEFAULT_PORT;
    let port_available = hosting_now || std::net::TcpListener::bind(("0.0.0.0", port)).is_ok();
    Ok(HostEnvironment {
        lan_addresses: deskcheck_host::lan_addresses(),
        port,
        port_available,
        relay: crate::relay::address(),
    })
}

#[tauri::command]
pub async fn host_resume<R: Runtime>(
    app: AppHandle<R>,
    hosting: State<'_, Hosting>,
    session_id: String,
) -> Result<SessionSnapshot, String> {
    let mut slot = hosting.active.lock().await;
    if let Some(active) = slot.as_ref() {
        if active.record.id == session_id {
            return active.handle.snapshot().await.map_err(|e| e.to_string());
        }
        return Err("Another session is running. Close it first.".into());
    }
    let dir = session_dir(&app, &session_id)?;
    let record = load_record(&dir)?;
    let exam = parse_exam(&std::fs::read_to_string(dir.join("exam.deskcheck.toml")).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?
        .exam;
    begin(&app, &mut slot, record, exam, dir, false, Admission::default()).await
}

/// The running session, if any (e.g. after the window reloads).
#[tauri::command]
pub async fn host_current(hosting: State<'_, Hosting>) -> Result<Option<(SessionRecord, SessionSnapshot)>, String> {
    let slot = hosting.active.lock().await;
    match slot.as_ref() {
        Some(a) => Ok(Some((a.record.clone(), a.handle.snapshot().await.map_err(|e| e.to_string())?))),
        None => Ok(None),
    }
}

#[tauri::command]
pub async fn host_snapshot(hosting: State<'_, Hosting>) -> Result<SessionSnapshot, String> {
    let slot = hosting.active.lock().await;
    let active = slot.as_ref().ok_or("No session is running.")?;
    active.handle.snapshot().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn host_command(hosting: State<'_, Hosting>, command: Command) -> Result<(), String> {
    let slot = hosting.active.lock().await;
    let active = slot.as_ref().ok_or("No session is running.")?;
    active.handle.command(command).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn host_detail(hosting: State<'_, Hosting>, key: String) -> Result<Option<StudentDetail>, String> {
    let slot = hosting.active.lock().await;
    let active = slot.as_ref().ok_or("No session is running.")?;
    active.handle.detail(key).await.map_err(|e| e.to_string())
}

/// Stop hosting. With `close`, the session is also taken off the resume list
/// (after the exam is over); without it, it can be resumed later.
#[tauri::command]
pub async fn host_stop(hosting: State<'_, Hosting>, close: bool) -> Result<(), String> {
    let mut slot = hosting.active.lock().await;
    if let Some(mut active) = slot.take() {
        if close {
            // Submits every student who hadn't, so the results are final.
            active.handle.close().await.map_err(|e| format!("Couldn't close the session: {e}"))?;
        }
        if let Ok(snapshot) = active.handle.snapshot().await {
            active.record.stats = Some(SessionStats::of(&snapshot));
        }
        active.record.closed |= close;
        save_record(&active.dir, &active.record)?;
        active.forward.abort();
        active.handle.shutdown();
    }
    Ok(())
}

/// Close a session from the resume list without opening it.
#[tauri::command]
pub fn host_discard<R: Runtime>(app: AppHandle<R>, session_id: String) -> Result<(), String> {
    let dir = session_dir(&app, &session_id)?;
    let mut record = load_record(&dir)?;
    if let Ok(mut archive) = Archive::open(&dir) {
        archive.close().map_err(|e| format!("Couldn't close the session: {e}"))?;
        record.stats = Some(SessionStats::of(&archive.snapshot()));
    }
    record.closed = true;
    save_record(&dir, &record)
}

#[tauri::command]
pub async fn host_results(hosting: State<'_, Hosting>) -> Result<ResultsTable, String> {
    let slot = hosting.active.lock().await;
    results_of(live_data(slot.as_ref().ok_or("No session is running.")?).await?)
}

/// Write a results CSV the window prepared to a path the instructor picked in
/// a save dialog. Only `.csv` files are written.
#[tauri::command]
pub fn save_csv(path: String, contents: String) -> Result<(), String> {
    if !path.to_lowercase().ends_with(".csv") {
        return Err("Results are saved as .csv files.".into());
    }
    // A byte-order mark makes Excel read the file as UTF-8 (names with accents).
    std::fs::write(&path, format!("\u{feff}{contents}")).map_err(|e| format!("Couldn't save the file: {e}"))
}
