//! Grading by hand: written answers, code until the runner exists, and
//! overrides of automatic grades.
//!
//! Grades live next to the session as `grades.json`, not in the host's
//! database: they are the instructor's, made after the fact, and the host never
//! needs them. Writes replace the file atomically, so a crash mid-save leaves
//! the previous grades intact.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use deskcheck_exam_format::{Answer, GradeOutcome, GradingMethod, Question, QuestionKind, auto_grade, grading_method};
use deskcheck_runner::{Docker, Sandbox, TestReport};
use deskcheck_host::StudentStatus;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, State};
use ts_rs::TS;

use super::hosting::{Hosting, load_session};
use crate::integrity::now_ms;

const FILE: &str = "grades.json";

/// Points the instructor gave one answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HandGrade {
    pub points: f64,
    /// Feedback for the student, included in exports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub comment: Option<String>,
    #[ts(type = "number")]
    pub at: u64,
}

/// Every hand grade in a session: student key → question id → grade.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GradeBook {
    #[serde(default)]
    pub grades: BTreeMap<String, BTreeMap<String, HandGrade>>,
}

impl GradeBook {
    pub fn load(session_dir: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(session_dir.join(FILE)) {
            Ok(json) => serde_json::from_str(&json).map_err(|e| format!("The saved grades can't be read: {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }

    fn save(&self, session_dir: &Path) -> Result<(), String> {
        let tmp = session_dir.join(format!("{FILE}.tmp"));
        let json = serde_json::to_string_pretty(self).expect("grades serialize");
        std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, session_dir.join(FILE)).map_err(|e| e.to_string())
    }

    pub fn get(&self, student: &str, question: &str) -> Option<&HandGrade> {
        self.grades.get(student)?.get(question)
    }

    fn set(&mut self, student: &str, question: &str, grade: Option<HandGrade>) {
        match grade {
            Some(g) => {
                self.grades.entry(student.to_owned()).or_default().insert(question.to_owned(), g);
            }
            None => {
                if let Some(per) = self.grades.get_mut(student) {
                    per.remove(question);
                    if per.is_empty() {
                        self.grades.remove(student);
                    }
                }
            }
        }
    }
}

/// The points that count for one answer: the instructor's grade if there is
/// one, else the automatic grade, else none yet.
pub fn effective_points(outcome: &GradeOutcome, hand: Option<&HandGrade>) -> Option<f64> {
    match (hand, outcome) {
        (Some(h), _) => Some(h.points),
        (None, GradeOutcome::Graded { points, .. }) => Some(*points),
        (None, _) => None,
    }
}

/// Serializes writes to grade files (reads don't need it), and code runs, so
/// grading never starts more containers than the computer can take.
#[derive(Default)]
pub struct Grading {
    write: Mutex<()>,
    run: tokio::sync::Mutex<()>,
}

/// One student's answer to the question being graded.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct GradingEntry {
    pub key: String,
    pub name: String,
    pub student_id: String,
    pub status: StudentStatus,
    #[ts(optional)]
    pub answer: Option<Answer>,
    /// The automatic grade, for comparison or as the default.
    pub auto: GradeOutcome,
    #[ts(optional)]
    pub grade: Option<HandGrade>,
}

/// Everything needed to grade one question across the class.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct GradingSheet {
    pub question: Question,
    pub number: u32,
    pub entries: Vec<GradingEntry>,
}

/// How far grading has got, per question.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct GradingProgress {
    pub question_id: String,
    #[ts(optional)]
    pub title: Option<String>,
    /// Students whose answer to this question has points (by hand or automatically).
    pub graded: u32,
    /// Students who count: everyone except removed students.
    pub students: u32,
    /// Graded by the instructor rather than from an answer key.
    pub needs_hand: bool,
}

#[tauri::command]
pub async fn grading_sheet<R: Runtime>(
    app: AppHandle<R>,
    hosting: State<'_, Hosting>,
    session_id: String,
    question_id: String,
) -> Result<GradingSheet, String> {
    let data = load_session(&app, &hosting, &session_id).await?;
    let book = GradeBook::load(&data.dir)?;
    let (index, question) = data
        .exam
        .questions
        .iter()
        .enumerate()
        .find(|(_, q)| q.id == question_id)
        .ok_or("That question isn't in this exam.")?;
    let mut details = data.details;
    let entries = data
        .snapshot
        .students
        .into_iter()
        .filter(|s| s.status != StudentStatus::Removed)
        .map(|s| {
            let answer = details
                .remove(&s.key)
                .and_then(|d| d.answers.into_iter().find(|a| a.question_id == question.id))
                .map(|a| a.answer);
            GradingEntry {
                auto: auto_grade(question, answer.as_ref()),
                grade: book.get(&s.key, &question.id).cloned(),
                key: s.key,
                name: s.name,
                student_id: s.student_id,
                status: s.status,
                answer,
            }
        })
        .collect();
    Ok(GradingSheet { question: question.clone(), number: index as u32 + 1, entries })
}

#[tauri::command]
pub async fn grading_progress<R: Runtime>(
    app: AppHandle<R>,
    hosting: State<'_, Hosting>,
    session_id: String,
) -> Result<Vec<GradingProgress>, String> {
    let data = load_session(&app, &hosting, &session_id).await?;
    let book = GradeBook::load(&data.dir)?;
    let students: Vec<_> = data.snapshot.students.iter().filter(|s| s.status != StudentStatus::Removed).collect();
    Ok(data
        .exam
        .questions
        .iter()
        .map(|q| {
            let graded = students
                .iter()
                .filter(|s| {
                    let answer = data
                        .details
                        .get(&s.key)
                        .and_then(|d| d.answers.iter().find(|a| a.question_id == q.id))
                        .map(|a| &a.answer);
                    effective_points(&auto_grade(q, answer), book.get(&s.key, &q.id)).is_some()
                })
                .count() as u32;
            GradingProgress {
                question_id: q.id.clone(),
                title: q.title.clone(),
                graded,
                students: students.len() as u32,
                needs_hand: grading_method(q) != GradingMethod::Automatic,
            }
        })
        .collect())
}

/// One grade to give, or to clear with `points: null`.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
pub struct GradeInput {
    pub session_id: String,
    pub student_key: String,
    pub question_id: String,
    #[ts(type = "number | null")]
    pub points: Option<f64>,
    #[ts(type = "string | null")]
    pub comment: Option<String>,
}

#[tauri::command]
pub async fn grade_set<R: Runtime>(
    app: AppHandle<R>,
    hosting: State<'_, Hosting>,
    grading: State<'_, Grading>,
    input: GradeInput,
) -> Result<(), String> {
    let data = load_session(&app, &hosting, &input.session_id).await?;
    let question = data
        .exam
        .questions
        .iter()
        .find(|q| q.id == input.question_id)
        .ok_or("That question isn't in this exam.")?;
    if !data.snapshot.students.iter().any(|s| s.key == input.student_key) {
        return Err("That student isn't in this session.".into());
    }
    let grade = match input.points {
        None => None,
        Some(p) if !p.is_finite() || p < 0.0 || p > question.points => {
            return Err(format!("Points must be between 0 and {}.", question.points));
        }
        Some(p) => Some(HandGrade {
            points: p,
            comment: input.comment.map(|c| c.trim().to_owned()).filter(|c| !c.is_empty()),
            at: now_ms(),
        }),
    };

    let _guard = grading.write.lock().map_err(|_| "Grading is unavailable; restart Deskcheck.")?;
    let mut book = GradeBook::load(&data.dir)?;
    book.set(&input.student_key, &input.question_id, grade);
    book.save(&data.dir)
}

/// The sandbox to run code in: Docker, or in a debug build with
/// `DESKCHECK_DEV_LOCAL_RUNNER=1`, this computer directly (for developing
/// without Docker).
fn sandbox() -> Result<Box<dyn Sandbox>, String> {
    #[cfg(debug_assertions)]
    if std::env::var_os("DESKCHECK_DEV_LOCAL_RUNNER").is_some() {
        return Ok(Box::new(deskcheck_runner::Local));
    }
    Docker::detect().map(|(d, _)| Box::new(d) as Box<dyn Sandbox>).map_err(|e| e.to_string())
}

/// Compile one student's answer to a code question and run the question's
/// tests. The result suggests points; it isn't saved as a grade.
#[tauri::command]
pub async fn grading_run_tests<R: Runtime>(
    app: AppHandle<R>,
    hosting: State<'_, Hosting>,
    grading: State<'_, Grading>,
    session_id: String,
    student_key: String,
    question_id: String,
) -> Result<TestReport, String> {
    let data = load_session(&app, &hosting, &session_id).await?;
    let question =
        data.exam.questions.iter().find(|q| q.id == question_id).ok_or("That question isn't in this exam.")?;
    let QuestionKind::Code(code) = &question.kind else {
        return Err("Only code questions have tests to run.".into());
    };
    let files = data
        .details
        .get(&student_key)
        .and_then(|d| d.answers.iter().find(|a| a.question_id == question_id))
        .and_then(|a| match &a.answer {
            Answer::Code { files } => Some(files.clone()),
            _ => None,
        })
        .unwrap_or_default();

    let runs = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("runs");
    std::fs::create_dir_all(&runs).map_err(|e| e.to_string())?;
    let (code, points) = (code.clone(), question.points);

    let _one_at_a_time = grading.run.lock().await;
    tokio::task::spawn_blocking(move || {
        let sandbox = sandbox()?;
        let work = tempfile_in(&runs)?;
        let report = deskcheck_runner::run_tests(sandbox.as_ref(), &work, &code, points, &files);
        let _ = std::fs::remove_dir_all(&work);
        report.map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Whether code can be run here, and if not, why (for the grading screen).
#[tauri::command]
pub async fn runner_status() -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(|| sandbox().err()).await.map_err(|e| e.to_string())
}

fn tempfile_in(dir: &Path) -> Result<std::path::PathBuf, String> {
    let mut bytes = [0u8; 6];
    let _ = getrandom::fill(&mut bytes);
    let name: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let path = dir.join(name);
    std::fs::create_dir(&path).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grade(points: f64) -> HandGrade {
        HandGrade { points, comment: None, at: 1 }
    }

    #[test]
    fn hand_grades_win_over_automatic_ones() {
        let auto = GradeOutcome::Graded { points: 2.0, max_points: 2.0, detail: String::new() };
        assert_eq!(effective_points(&auto, None), Some(2.0));
        assert_eq!(effective_points(&auto, Some(&grade(0.5))), Some(0.5));
        assert_eq!(effective_points(&GradeOutcome::Manual, None), None);
        assert_eq!(effective_points(&GradeOutcome::NeedsRunner, Some(&grade(3.0))), Some(3.0));
    }

    #[test]
    fn grade_book_round_trips_and_clears() {
        let dir = tempfile::tempdir().unwrap();
        assert!(GradeBook::load(dir.path()).unwrap().grades.is_empty());

        let mut book = GradeBook::default();
        book.set("s1", "q1", Some(grade(1.5)));
        book.set("s1", "q2", Some(grade(2.0)));
        book.save(dir.path()).unwrap();

        let mut back = GradeBook::load(dir.path()).unwrap();
        assert_eq!(back.get("s1", "q1"), Some(&grade(1.5)));
        back.set("s1", "q1", None);
        back.set("s1", "q2", None);
        assert!(back.grades.is_empty(), "a student with no grades left is dropped");
        assert!(!dir.path().join("grades.json.tmp").exists());
    }
}
