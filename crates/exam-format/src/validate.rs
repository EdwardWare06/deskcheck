//! Validation of an exam model. Runs on exams loaded from files and on exams
//! built in the instructor's editor, so both paths enforce the same rules.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::languages;
use crate::model::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Severity {
    /// The exam cannot be used until this is fixed.
    Error,
    /// Probably a mistake, or worth knowing, but the exam is usable.
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Diagnostic {
    pub severity: Severity,
    /// Where the problem is, e.g. `questions[2] ("big-o").options`.
    pub path: String,
    pub message: String,
}

impl Diagnostic {
    pub fn error(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self { severity: Severity::Error, path: path.into(), message: message.into() }
    }
    pub fn warning(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self { severity: Severity::Warning, path: path.into(), message: message.into() }
    }
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let level = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(f, "{level}: {}: {}", self.path, self.message)
    }
}

const MAX_DURATION_MINUTES: u32 = 24 * 60;

pub fn validate(exam: &Exam) -> Vec<Diagnostic> {
    validate_with_declared(exam, exam.questions.len())
}

/// `declared_questions` is how many questions the source contained, which can
/// be more than `exam.questions` when some failed to parse; it keeps a broken
/// question from also producing a misleading "the exam has no questions".
pub(crate) fn validate_with_declared(exam: &Exam, declared_questions: usize) -> Vec<Diagnostic> {
    let mut out = Vec::new();

    if exam.title.trim().is_empty() {
        out.push(Diagnostic::error("title", "the exam needs a title"));
    }
    if exam.duration_minutes == 0 || exam.duration_minutes > MAX_DURATION_MINUTES {
        out.push(Diagnostic::error(
            "duration_minutes",
            format!("must be between 1 and {MAX_DURATION_MINUTES} minutes"),
        ));
    }
    if declared_questions == 0 {
        out.push(Diagnostic::error("questions", "the exam has no questions"));
    }

    let policy = &exam.settings.integrity;
    if policy.grace_ms > policy.flag_after_ms {
        out.push(Diagnostic::error(
            "settings.integrity",
            "grace_ms must not be longer than flag_after_ms",
        ));
    }

    let mut seen_ids = HashSet::new();
    for (i, q) in exam.questions.iter().enumerate() {
        let path = format!("questions[{i}] (\"{}\")", q.id);
        if !is_valid_id(&q.id) {
            out.push(Diagnostic::error(
                &path,
                "id may only contain letters, digits, `-` and `_`, and must not be empty",
            ));
        }
        if !seen_ids.insert(q.id.as_str()) {
            out.push(Diagnostic::error(&path, format!("another question already uses the id `{}`", q.id)));
        }
        if !q.points.is_finite() || q.points < 0.0 {
            out.push(Diagnostic::error(&path, "points must be zero or more"));
        }
        if q.prompt.trim().is_empty() {
            out.push(Diagnostic::error(&path, "the prompt is empty"));
        }
        match &q.kind {
            QuestionKind::MultipleChoice(mc) => validate_choice(mc, &path, &mut out),
            QuestionKind::TrueFalse(_) => {}
            QuestionKind::ShortAnswer(sa) => validate_short(sa, &path, &mut out),
            QuestionKind::LongAnswer(la) => {
                if let (Some(min), Some(max)) = (la.min_words, la.max_words)
                    && min > max {
                        out.push(Diagnostic::error(&path, "min_words is larger than max_words"));
                    }
            }
            QuestionKind::Code(c) => validate_code(c, &path, &mut out),
        }
        if let Some(pool) = &q.pool
            && exam.pool(pool).is_none()
        {
            out.push(Diagnostic::error(
                &path,
                format!("pool `{pool}` is not defined; add a `[pools.{pool}]` table with `pick = 1` (or more)"),
            ));
        }
    }

    validate_pools(exam, &mut out);
    out
}

fn validate_pools(exam: &Exam, out: &mut Vec<Diagnostic>) {
    let mut seen = HashSet::new();
    for pool in &exam.pools {
        let path = format!("pools.{}", pool.id);
        if !is_valid_id(&pool.id) {
            out.push(Diagnostic::error(
                &path,
                "a pool's name may only contain letters, digits, `-` and `_`, and must not be empty",
            ));
        }
        if !seen.insert(pool.id.as_str()) {
            out.push(Diagnostic::error(&path, format!("another pool is already named `{}`", pool.id)));
        }

        let members: Vec<&Question> = exam.pool_questions(&pool.id).collect();
        if members.is_empty() {
            out.push(Diagnostic::error(
                &path,
                format!("no question is in this pool; add `pool = \"{}\"` to its questions", pool.id),
            ));
        } else if pool.pick == 0 {
            out.push(Diagnostic::error(&path, "pick must be at least 1"));
        } else if pool.pick as usize > members.len() {
            out.push(Diagnostic::error(
                &path,
                format!("picks {}, but the pool has only {}", plural(pool.pick as usize, "question"), members.len()),
            ));
        }

        let mut points: Vec<f64> = members.iter().map(|q| q.points).collect();
        points.sort_by(f64::total_cmp);
        points.dedup();
        if points.len() > 1 {
            let list: Vec<String> = points.iter().map(|p| p.to_string()).collect();
            out.push(Diagnostic::warning(
                &path,
                format!(
                    "the questions in this pool are worth different points ({}), so students who get different \
                     questions can earn different totals; give them the same points",
                    list.join(", ")
                ),
            ));
        }
    }
}

fn plural(n: usize, noun: &str) -> String {
    if n == 1 { format!("1 {noun}") } else { format!("{n} {noun}s") }
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn validate_choice(mc: &MultipleChoice, path: &str, out: &mut Vec<Diagnostic>) {
    let path = format!("{path}.options");
    if mc.options.len() < 2 {
        out.push(Diagnostic::error(&path, "needs at least two options"));
    }
    let mut ids = HashSet::new();
    for o in &mc.options {
        if !ids.insert(o.id.as_str()) {
            out.push(Diagnostic::error(&path, format!("two options share the id `{}`", o.id)));
        }
        if o.text.trim().is_empty() {
            out.push(Diagnostic::error(&path, format!("option `{}` has no text", o.id)));
        }
    }
    let correct = mc.options.iter().filter(|o| o.correct).count();
    if correct == 0 {
        out.push(Diagnostic::error(&path, "no option is marked `correct = true`"));
    } else if !mc.multiple && correct > 1 {
        out.push(Diagnostic::error(
            &path,
            format!("{correct} options are correct but only one can be selected; set `multiple = true`"),
        ));
    }
    if !mc.multiple && mc.scoring == ChoiceScoring::Partial {
        out.push(Diagnostic::warning(&path, "partial scoring has no effect on a single-select question"));
    }
}

fn validate_short(sa: &ShortAnswer, path: &str, out: &mut Vec<Diagnostic>) {
    if sa.accept.is_empty() {
        out.push(Diagnostic::warning(path, "no accepted answers are listed, so this question is graded by hand"));
    }
    for m in &sa.accept {
        match m {
            Matcher::Regex { pattern } => {
                if let Err(e) = regex::Regex::new(pattern) {
                    out.push(Diagnostic::error(path, format!("accept_regex `{pattern}` is not a valid regex: {e}")));
                }
            }
            Matcher::Numeric { value, tolerance } => {
                if !value.is_finite() || !tolerance.is_finite() || *tolerance < 0.0 {
                    out.push(Diagnostic::error(path, "accept_number needs a finite value and a tolerance of zero or more"));
                }
            }
            Matcher::Exact { value } => {
                if value.trim().is_empty() {
                    out.push(Diagnostic::error(path, "an accepted answer is empty"));
                }
            }
        }
    }
}

fn validate_code(c: &CodeQuestion, path: &str, out: &mut Vec<Diagnostic>) {
    if languages::language(&c.language).is_none() {
        let known: Vec<_> = languages::languages().iter().map(|l| l.id.as_str()).collect();
        out.push(Diagnostic::error(
            path,
            format!("unknown language `{}`; known languages: {}", c.language, known.join(", ")),
        ));
    }
    if c.files.is_empty() {
        out.push(Diagnostic::error(path, "a code question needs at least one file"));
    }
    if !c.files.is_empty() && c.files.iter().all(|f| f.readonly) {
        out.push(Diagnostic::error(path, "every file is read-only, so the student cannot write anything"));
    }
    let mut names = HashSet::new();
    for f in &c.files {
        if !is_safe_file_name(&f.name) {
            out.push(Diagnostic::error(
                path,
                format!("file name `{}` must be a plain name like `main.cpp` (no folders)", f.name),
            ));
        }
        if !names.insert(f.name.as_str()) {
            out.push(Diagnostic::error(path, format!("two files are named `{}`", f.name)));
        }
    }
    if !(100..=30_000).contains(&c.time_limit_ms) {
        out.push(Diagnostic::error(path, "time_limit_ms must be between 100 and 30000"));
    }
    if !(16..=4_096).contains(&c.memory_limit_mb) {
        out.push(Diagnostic::error(path, "memory_limit_mb must be between 16 and 4096"));
    }
    if c.tests.is_empty() {
        out.push(Diagnostic::warning(path, "no tests are defined, so this question is graded by hand"));
    }
    for t in &c.tests {
        if !t.weight.is_finite() || t.weight <= 0.0 {
            out.push(Diagnostic::error(path, format!("test `{}` needs a weight above zero", t.name)));
        }
    }
    if !c.tests.is_empty() && c.tests.iter().all(|t| t.hidden) {
        out.push(Diagnostic::warning(
            path,
            "every test is hidden; consider showing one so students know the input format",
        ));
    }
}

fn is_safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name != "."
        && name != ".."
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}
