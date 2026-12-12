//! The Deskcheck exam format.
//!
//! - [`parse_exam`] / [`to_toml`]: read and write `.deskcheck.toml` files.
//! - [`validate`]: the rules every exam must satisfy.
//! - [`student_view`]: the redacted exam that is sent to a student.
//! - [`pools`]: questions of which each student gets only some.
//! - [`auto_grade`]: grading for objective questions.

pub mod file;
pub mod grading;
pub mod languages;
pub mod model;
pub mod pools;
mod shuffle;
pub mod student;
pub mod validate;

pub use file::{EditableExam, ExamFileError, ParsedExam, parse_exam, parse_exam_for_editing, to_toml};
pub use grading::{GradeOutcome, GradingMethod, auto_grade, grading_method, outputs_match};
pub use languages::{Language, language, languages};
pub use model::*;
pub use shuffle::seed_from;
pub use student::{StudentExam, StudentQuestion, StudentQuestionKind, student_view};
pub use validate::{Diagnostic, Severity, validate};

/// A small sample exam covering every question type. Used by practice mode,
/// the instructor's "new exam" template, and tests.
pub const SAMPLE_EXAM: &str = include_str!("../samples/cs1-midterm.deskcheck.toml");
