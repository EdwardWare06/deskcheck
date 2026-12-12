//! The student's view of an exam: what is actually sent over the network.
//!
//! Built by explicit construction rather than by skipping fields on the full
//! model, so a field added to the model later is not leaked to students by
//! accident: it has to be deliberately copied here.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::languages;
use crate::model::*;
use crate::shuffle::shuffle;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StudentExam {
    pub title: String,
    #[ts(optional)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub course: Option<String>,
    #[ts(optional)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    pub duration_minutes: u32,
    pub total_points: f64,
    pub questions: Vec<StudentQuestion>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StudentQuestion {
    pub id: String,
    #[ts(optional)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub prompt: String,
    pub points: f64,
    #[serde(flatten)]
    pub kind: StudentQuestionKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum StudentQuestionKind {
    MultipleChoice {
        options: Vec<StudentOption>,
        multiple: bool,
    },
    TrueFalse,
    ShortAnswer,
    LongAnswer {
        #[ts(optional)]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_words: Option<u32>,
        #[ts(optional)]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_words: Option<u32>,
    },
    Code {
        language: String,
        /// Display name from the language registry, e.g. "C++".
        language_name: String,
        /// Monaco editor language id for syntax highlighting.
        monaco_language: String,
        files: Vec<SourceFile>,
        allow_run: bool,
        #[ts(optional)]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stdin: Option<String>,
        /// The non-hidden tests, shown as examples.
        examples: Vec<ExampleTest>,
        editor: EditorFeatures,
        time_limit_ms: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StudentOption {
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ExampleTest {
    pub name: String,
    pub stdin: String,
    pub expected: String,
}

/// Build the view for one student. `seed` fixes the per-student shuffle and
/// the questions drawn from pools, so a student who reconnects sees the same
/// exam. Questions the student wasn't given are not included at all.
pub fn student_view(exam: &Exam, seed: u64) -> StudentExam {
    let given: HashSet<&str> = exam.questions_for(seed).into_iter().map(|q| q.id.as_str()).collect();
    let mut questions: Vec<StudentQuestion> = exam
        .questions
        .iter()
        .enumerate()
        .filter(|(_, q)| given.contains(q.id.as_str()))
        // Seeded by position in the whole exam, so a question's option order
        // doesn't depend on which other questions were picked.
        .map(|(i, q)| redact(q, &exam.settings.editor, seed.wrapping_add(i as u64 + 1)))
        .collect();
    let total_points = questions.iter().map(|q| q.points).sum();

    if exam.settings.shuffle_questions {
        shuffle(&mut questions, seed);
    }

    StudentExam {
        title: exam.title.clone(),
        course: exam.course.clone(),
        instructions: exam.instructions.clone(),
        duration_minutes: exam.duration_minutes,
        total_points,
        questions,
    }
}

fn redact(q: &Question, exam_editor: &EditorFeatures, seed: u64) -> StudentQuestion {
    let kind = match &q.kind {
        QuestionKind::MultipleChoice(mc) => {
            let mut options: Vec<StudentOption> =
                mc.options.iter().map(|o| StudentOption { id: o.id.clone(), text: o.text.clone() }).collect();
            if mc.shuffle {
                shuffle(&mut options, seed);
            }
            StudentQuestionKind::MultipleChoice { options, multiple: mc.multiple }
        }
        QuestionKind::TrueFalse(_) => StudentQuestionKind::TrueFalse,
        QuestionKind::ShortAnswer(_) => StudentQuestionKind::ShortAnswer,
        QuestionKind::LongAnswer(la) => {
            StudentQuestionKind::LongAnswer { min_words: la.min_words, max_words: la.max_words }
        }
        QuestionKind::Code(c) => StudentQuestionKind::Code {
            language: c.language.clone(),
            language_name: languages::language(&c.language).map_or_else(|| c.language.clone(), |l| l.name.clone()),
            monaco_language: languages::language(&c.language)
                .map_or_else(|| "plaintext".to_owned(), |l| l.monaco.clone()),
            files: c.files.clone(),
            allow_run: c.allow_run,
            stdin: c.stdin.clone(),
            examples: c
                .tests
                .iter()
                .filter(|t| !t.hidden)
                .map(|t| ExampleTest { name: t.name.clone(), stdin: t.stdin.clone(), expected: t.expected.clone() })
                .collect(),
            editor: c.editor.unwrap_or(*exam_editor),
            time_limit_ms: c.time_limit_ms,
        },
    };
    StudentQuestion { id: q.id.clone(), title: q.title.clone(), prompt: q.prompt.clone(), points: q.points, kind }
}
