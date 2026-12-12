//! Practice mode: the bundled sample exam (or, for an instructor's preview,
//! the exam being written), graded on this computer with the same rules the
//! host uses. Only an instructor's preview gets the activity log: students
//! never see what a proctor would see.

use std::collections::HashMap;
use std::sync::Mutex;

use deskcheck_exam_format::{Answer, Exam, GradeOutcome, SAMPLE_EXAM, StudentExam, auto_grade, parse_exam, student_view};
use deskcheck_integrity::{Level, assess};
use deskcheck_protocol::{IntegrityEvent, Receipt, answers_digest};
use serde::Serialize;
use tauri::State;
use ts_rs::TS;

use crate::integrity::now_ms;

#[derive(Default)]
pub struct PracticeState(Mutex<Option<Practice>>);

struct Practice {
    exam: Exam,
    view: StudentExam,
    /// An instructor previewing their own exam, who also gets the activity log.
    preview: bool,
    timeline: Vec<(u64, IntegrityEvent)>,
}

impl PracticeState {
    pub fn record(&self, at: u64, event: IntegrityEvent) {
        if let Some(p) = self.0.lock().expect("practice lock").as_mut() {
            p.timeline.push((at, event));
        }
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct PracticeResults {
    pub receipt: Receipt,
    /// Points earned on automatically graded questions.
    pub points: f64,
    /// Points available on automatically graded questions.
    pub auto_max: f64,
    pub total_max: f64,
    pub questions: Vec<QuestionResult>,
    /// What the proctor's timeline would show for this attempt. Empty unless
    /// this was an instructor's preview.
    pub timeline: Vec<TimelineItem>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct QuestionResult {
    pub id: String,
    pub number: u32,
    #[ts(optional)]
    pub title: Option<String>,
    pub max_points: f64,
    pub outcome: GradeOutcome,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct TimelineItem {
    #[ts(type = "number")]
    pub at: u64,
    pub level: Level,
    pub summary: String,
}

/// Start a practice run: the bundled sample, or (for an instructor's "preview
/// as student") the exam being written.
#[tauri::command]
pub fn practice_start(state: State<'_, PracticeState>, exam: Option<Exam>) -> Result<StudentExam, String> {
    let preview = exam.is_some();
    let exam = match exam {
        Some(exam) => {
            let errors: Vec<String> = deskcheck_exam_format::validate(&exam)
                .into_iter()
                .filter(|d| d.severity == deskcheck_exam_format::Severity::Error)
                .map(|d| d.to_string())
                .collect();
            if !errors.is_empty() {
                return Err(format!("Fix these problems before previewing:\n{}", errors.join("\n")));
            }
            exam
        }
        None => parse_exam(SAMPLE_EXAM).map_err(|e| e.to_string())?.exam,
    };
    let view = student_view(&exam, now_ms());
    *state.0.lock().expect("practice lock") = Some(Practice { exam, view: view.clone(), preview, timeline: Vec::new() });
    Ok(view)
}

#[tauri::command]
pub fn practice_submit(
    state: State<'_, PracticeState>,
    answers: HashMap<String, Answer>,
) -> Result<PracticeResults, String> {
    let practice = state.0.lock().expect("practice lock").take().ok_or("No practice exam is in progress")?;

    let mut points = 0.0;
    let mut auto_max = 0.0;
    let questions = practice
        .view
        .questions
        .iter()
        .enumerate()
        .filter_map(|(i, vq)| {
            let q = practice.exam.question(&vq.id)?;
            let outcome = auto_grade(q, answers.get(&q.id));
            if let GradeOutcome::Graded { points: p, max_points, .. } = &outcome {
                points += p;
                auto_max += max_points;
            }
            Some(QuestionResult {
                id: q.id.clone(),
                number: i as u32 + 1,
                title: q.title.clone(),
                max_points: q.points,
                outcome,
            })
        })
        .collect();

    let policy = &practice.exam.settings.integrity;
    let timeline = practice
        .timeline
        .iter()
        .filter(|_| practice.preview)
        .map(|(at, event)| {
            let a = assess(event, policy);
            TimelineItem { at: *at, level: a.level, summary: a.summary }
        })
        .collect();

    let answered = answers.values().count() as u32;
    let receipt = Receipt {
        submitted_at: now_ms(),
        answers_sha256: answers_digest(answers.iter().map(|(k, v)| (k.as_str(), v))),
        answered,
        total: practice.view.questions.len() as u32,
    };

    Ok(PracticeResults {
        receipt,
        points,
        auto_max,
        total_max: practice.exam.total_points(),
        questions,
        timeline,
    })
}
