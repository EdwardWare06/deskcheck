//! Reading and writing `.deskcheck.toml` exam files.
//!
//! Files are written by hand, so parsing is deliberately strict: unknown keys
//! are errors (a misspelled `optoins` must not silently drop the options), and
//! every problem in the file is reported at once with a path that names the
//! question, rather than stopping at the first.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::languages;
use crate::model::*;
use crate::validate::{Diagnostic, Severity, validate_with_declared};

/// An exam file that parsed and validated. `warnings` are worth showing the
/// author but do not stop the exam from being used.
#[derive(Debug, Clone)]
pub struct ParsedExam {
    pub exam: Exam,
    pub warnings: Vec<Diagnostic>,
}

#[derive(Debug, thiserror::Error)]
pub enum ExamFileError {
    #[error("the file is not valid TOML: {0}")]
    Syntax(String),
    #[error("the exam has {} problem(s)", .0.len())]
    Invalid(Vec<Diagnostic>),
    #[error("this file uses exam format version {found}; this version of Deskcheck reads up to {supported}")]
    UnsupportedVersion { found: u32, supported: u32 },
}

pub fn parse_exam(src: &str) -> Result<ParsedExam, ExamFileError> {
    let read = read_exam(src)?;
    let (errors, warnings): (Vec<_>, Vec<_>) =
        read.diagnostics.into_iter().partition(|d| d.severity == Severity::Error);
    if errors.is_empty() { Ok(ParsedExam { exam: read.exam, warnings }) } else { Err(ExamFileError::Invalid(errors)) }
}

/// An exam opened for editing: everything that could be read, with every
/// problem, so a half-written exam still opens.
#[derive(Debug, Clone)]
pub struct EditableExam {
    pub exam: Exam,
    pub diagnostics: Vec<Diagnostic>,
    /// Questions whose structure couldn't be read at all (an unknown type, a
    /// misspelled key) are missing from `exam`. Saving `exam` would delete
    /// them, so editors must only offer the file's source until they're fixed.
    pub complete: bool,
}

pub fn parse_exam_for_editing(src: &str) -> Result<EditableExam, ExamFileError> {
    read_exam(src)
}

fn read_exam(src: &str) -> Result<EditableExam, ExamFileError> {
    let raw: RawExam = toml::from_str(src).map_err(|e| ExamFileError::Syntax(e.to_string()))?;

    if let Some(found) = raw.format_version
        && found > FORMAT_VERSION
    {
        return Err(ExamFileError::UnsupportedVersion { found, supported: FORMAT_VERSION });
    }

    let mut diagnostics = Vec::new();
    let exam_editor = raw.settings.editor.apply(EditorFeatures::default());

    let declared_questions = raw.questions.len();
    let mut questions = Vec::with_capacity(declared_questions);
    for (index, rq) in raw.questions.into_iter().enumerate() {
        match rq.into_model(index, exam_editor) {
            Ok(q) => questions.push(q),
            Err(d) => diagnostics.push(d),
        }
    }
    let complete = diagnostics.is_empty();

    let defaults = IntegrityPolicy::default();
    let integrity = raw.settings.integrity;
    let exam = Exam {
        title: raw.title,
        course: raw.course,
        instructions: raw.instructions,
        duration_minutes: raw.duration_minutes,
        settings: ExamSettings {
            shuffle_questions: raw.settings.shuffle_questions,
            editor: exam_editor,
            integrity: IntegrityPolicy {
                grace_ms: integrity.grace_ms.unwrap_or(defaults.grace_ms),
                flag_after_ms: integrity.flag_after_ms.unwrap_or(defaults.flag_after_ms),
                hold_on_flag: integrity.hold_on_flag.unwrap_or(defaults.hold_on_flag),
                blocked_apps: integrity.blocked_apps,
            },
        },
        pools: raw.pools.into_iter().map(|(id, p)| QuestionPool { id, pick: p.pick }).collect(),
        questions,
    };

    diagnostics.extend(validate_with_declared(&exam, declared_questions));
    Ok(EditableExam { exam, diagnostics, complete })
}

/// Write an exam in the same shape a person would write it by hand.
pub fn to_toml(exam: &Exam) -> String {
    let out = OutExam::from(exam);
    toml::to_string_pretty(&out).expect("exam model always serializes to TOML")
}

// ---------------------------------------------------------------------------
// Raw (file) shapes
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawExam {
    format_version: Option<u32>,
    title: String,
    course: Option<String>,
    instructions: Option<String>,
    duration_minutes: u32,
    #[serde(default)]
    settings: RawSettings,
    /// `[pools.<id>]` tables. A map, so a pool can't be declared twice.
    #[serde(default)]
    pools: BTreeMap<String, RawPool>,
    #[serde(default)]
    questions: Vec<RawQuestion>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RawPool {
    pick: u32,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct RawSettings {
    shuffle_questions: bool,
    editor: RawEditor,
    integrity: RawIntegrity,
}

/// Editor features where every key is optional, so a question can override
/// just the keys it cares about.
#[derive(Deserialize, Serialize, Default, Clone, Copy)]
#[serde(deny_unknown_fields, default)]
struct RawEditor {
    #[serde(skip_serializing_if = "Option::is_none")]
    auto_close_brackets: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    auto_indent: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bracket_matching: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    word_suggestions: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    snippets: Option<bool>,
}

impl RawEditor {
    fn apply(self, base: EditorFeatures) -> EditorFeatures {
        EditorFeatures {
            auto_close_brackets: self.auto_close_brackets.unwrap_or(base.auto_close_brackets),
            auto_indent: self.auto_indent.unwrap_or(base.auto_indent),
            bracket_matching: self.bracket_matching.unwrap_or(base.bracket_matching),
            word_suggestions: self.word_suggestions.unwrap_or(base.word_suggestions),
            snippets: self.snippets.unwrap_or(base.snippets),
        }
    }

    /// The keys of `features` that differ from `base`.
    fn diff(features: EditorFeatures, base: EditorFeatures) -> Self {
        let pick = |a: bool, b: bool| (a != b).then_some(a);
        Self {
            auto_close_brackets: pick(features.auto_close_brackets, base.auto_close_brackets),
            auto_indent: pick(features.auto_indent, base.auto_indent),
            bracket_matching: pick(features.bracket_matching, base.bracket_matching),
            word_suggestions: pick(features.word_suggestions, base.word_suggestions),
            snippets: pick(features.snippets, base.snippets),
        }
    }

    fn is_empty(&self) -> bool {
        self.auto_close_brackets.is_none()
            && self.auto_indent.is_none()
            && self.bracket_matching.is_none()
            && self.word_suggestions.is_none()
            && self.snippets.is_none()
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct RawIntegrity {
    grace_ms: Option<u32>,
    flag_after_ms: Option<u32>,
    hold_on_flag: Option<bool>,
    blocked_apps: Vec<String>,
}

#[derive(Deserialize)]
struct RawQuestion {
    id: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    title: Option<String>,
    prompt: String,
    points: Option<f64>,
    pool: Option<String>,
    /// Everything else; interpreted according to `kind`.
    #[serde(flatten)]
    rest: toml::Table,
}

impl RawQuestion {
    fn into_model(self, index: usize, exam_editor: EditorFeatures) -> Result<Question, Diagnostic> {
        let id = self.id.unwrap_or_else(|| format!("q{}", index + 1));
        let path = format!("questions[{index}] (\"{id}\")");
        let err = |message: String| Diagnostic::error(&path, message);
        let rest = toml::Value::Table(self.rest);

        let kind = match self.kind.as_str() {
            "multiple_choice" => {
                let raw: RawMultipleChoice = rest.try_into().map_err(|e| err(clean(e)))?;
                QuestionKind::MultipleChoice(raw.into_model())
            }
            "true_false" => {
                let raw: RawTrueFalse = rest.try_into().map_err(|e| err(clean(e)))?;
                QuestionKind::TrueFalse(TrueFalse { answer: raw.answer })
            }
            "short_answer" => {
                let raw: RawShortAnswer = rest.try_into().map_err(|e| err(clean(e)))?;
                QuestionKind::ShortAnswer(raw.into_model())
            }
            "long_answer" => {
                let raw: RawLongAnswer = rest.try_into().map_err(|e| err(clean(e)))?;
                QuestionKind::LongAnswer(LongAnswer { min_words: raw.min_words, max_words: raw.max_words })
            }
            "code" => {
                let raw: RawCode = rest.try_into().map_err(|e| err(clean(e)))?;
                QuestionKind::Code(raw.into_model(exam_editor))
            }
            other => {
                return Err(err(format!(
                    "unknown question type `{other}`; expected one of `multiple_choice`, \
                     `true_false`, `short_answer`, `long_answer`, `code`"
                )));
            }
        };

        Ok(Question {
            id,
            title: self.title,
            prompt: self.prompt,
            points: self.points.unwrap_or(1.0),
            pool: self.pool,
            kind,
        })
    }
}

/// toml's errors for an in-memory value carry no useful position; keep just
/// the message.
fn clean(e: toml::de::Error) -> String {
    e.message().trim().to_owned()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMultipleChoice {
    options: Vec<RawOption>,
    #[serde(default)]
    multiple: bool,
    #[serde(default)]
    shuffle: bool,
    #[serde(default)]
    scoring: ChoiceScoring,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOption {
    id: Option<String>,
    text: String,
    #[serde(default)]
    correct: bool,
}

impl RawMultipleChoice {
    fn into_model(self) -> MultipleChoice {
        let options = self
            .options
            .into_iter()
            .enumerate()
            .map(|(i, o)| ChoiceOption { id: o.id.unwrap_or_else(|| option_letter(i)), text: o.text, correct: o.correct })
            .collect();
        MultipleChoice { options, multiple: self.multiple, shuffle: self.shuffle, scoring: self.scoring }
    }
}

/// `a`, `b`, ..., `z`, `aa`, `ab`, ...
fn option_letter(mut i: usize) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b'a' + (i % 26) as u8);
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).expect("ascii")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTrueFalse {
    answer: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawShortAnswer {
    #[serde(default)]
    accept: Vec<String>,
    #[serde(default)]
    accept_regex: Vec<String>,
    accept_number: Option<RawNumeric>,
    #[serde(default)]
    case_sensitive: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RawNumeric {
    value: f64,
    #[serde(default)]
    tolerance: f64,
}

impl RawShortAnswer {
    fn into_model(self) -> ShortAnswer {
        let mut accept: Vec<Matcher> = self.accept.into_iter().map(|value| Matcher::Exact { value }).collect();
        accept.extend(self.accept_regex.into_iter().map(|pattern| Matcher::Regex { pattern }));
        if let Some(n) = self.accept_number {
            accept.push(Matcher::Numeric { value: n.value, tolerance: n.tolerance });
        }
        ShortAnswer { accept, case_sensitive: self.case_sensitive }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLongAnswer {
    min_words: Option<u32>,
    max_words: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCode {
    language: String,
    #[serde(default)]
    files: Vec<RawFile>,
    allow_run: Option<bool>,
    stdin: Option<String>,
    #[serde(default)]
    tests: Vec<RawTest>,
    time_limit_ms: Option<u32>,
    memory_limit_mb: Option<u32>,
    editor: Option<RawEditor>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    name: String,
    #[serde(default)]
    content: String,
    #[serde(default, skip_serializing_if = "is_false")]
    readonly: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTest {
    name: Option<String>,
    #[serde(default)]
    stdin: String,
    expected: String,
    #[serde(default)]
    hidden: bool,
    weight: Option<f64>,
    #[serde(default)]
    compare: OutputCompare,
}

impl RawCode {
    fn into_model(self, exam_editor: EditorFeatures) -> CodeQuestion {
        let mut files: Vec<SourceFile> = self
            .files
            .into_iter()
            .map(|f| SourceFile { name: f.name, content: f.content, readonly: f.readonly })
            .collect();
        // No starter files: give the student an empty main file for the language.
        // An unknown language is reported by validation, so skip it here.
        if files.is_empty()
            && let Some(lang) = languages::language(&self.language) {
                files.push(SourceFile { name: lang.main_file.clone(), content: String::new(), readonly: false });
            }
        let tests = self
            .tests
            .into_iter()
            .enumerate()
            .map(|(i, t)| TestCase {
                name: t.name.unwrap_or_else(|| format!("Test {}", i + 1)),
                stdin: t.stdin,
                expected: t.expected,
                hidden: t.hidden,
                weight: t.weight.unwrap_or(1.0),
                compare: t.compare,
            })
            .collect();
        let editor = self.editor.filter(|e| !e.is_empty()).map(|e| e.apply(exam_editor));
        let defaults = code_question_defaults();
        CodeQuestion {
            language: self.language,
            files,
            allow_run: self.allow_run.unwrap_or(defaults.allow_run),
            stdin: self.stdin,
            tests,
            time_limit_ms: self.time_limit_ms.unwrap_or(defaults.time_limit_ms),
            memory_limit_mb: self.memory_limit_mb.unwrap_or(defaults.memory_limit_mb),
            editor,
        }
    }
}

/// Defaults for optional code-question settings, taken from the model's serde
/// defaults so the file format and the model can never disagree.
fn code_question_defaults() -> CodeQuestion {
    toml::from_str("language = \"\"\nfiles = []").expect("minimal code question deserializes")
}

fn is_false(b: &bool) -> bool {
    !*b
}

// ---------------------------------------------------------------------------
// Output shapes (mirror the raw shapes)
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct OutExam<'a> {
    format_version: u32,
    title: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    course: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    instructions: Option<&'a str>,
    duration_minutes: u32,
    settings: OutSettings<'a>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pools: BTreeMap<&'a str, RawPool>,
    questions: Vec<OutQuestion<'a>>,
}

#[derive(Serialize)]
struct OutSettings<'a> {
    shuffle_questions: bool,
    editor: &'a EditorFeatures,
    integrity: &'a IntegrityPolicy,
}

#[derive(Serialize)]
struct OutQuestion<'a> {
    id: &'a str,
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<&'a str>,
    points: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pool: Option<&'a str>,
    prompt: &'a str,
    #[serde(flatten)]
    body: OutBody<'a>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum OutBody<'a> {
    MultipleChoice {
        #[serde(skip_serializing_if = "is_false")]
        multiple: bool,
        #[serde(skip_serializing_if = "is_false")]
        shuffle: bool,
        scoring: ChoiceScoring,
        options: &'a [ChoiceOption],
    },
    TrueFalse {
        answer: bool,
    },
    ShortAnswer {
        #[serde(skip_serializing_if = "is_false")]
        case_sensitive: bool,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        accept: Vec<&'a str>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        accept_regex: Vec<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        accept_number: Option<RawNumeric>,
    },
    LongAnswer(&'a LongAnswer),
    Code {
        language: &'a str,
        allow_run: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        stdin: Option<&'a str>,
        time_limit_ms: u32,
        memory_limit_mb: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        editor: Option<RawEditor>,
        files: &'a [SourceFile],
        tests: &'a [TestCase],
    },
}

impl<'a> From<&'a Exam> for OutExam<'a> {
    fn from(exam: &'a Exam) -> Self {
        let exam_editor = exam.settings.editor;
        OutExam {
            format_version: FORMAT_VERSION,
            title: &exam.title,
            course: exam.course.as_deref(),
            instructions: exam.instructions.as_deref(),
            duration_minutes: exam.duration_minutes,
            settings: OutSettings {
                shuffle_questions: exam.settings.shuffle_questions,
                editor: &exam.settings.editor,
                integrity: &exam.settings.integrity,
            },
            pools: exam.pools.iter().map(|p| (p.id.as_str(), RawPool { pick: p.pick })).collect(),
            questions: exam
                .questions
                .iter()
                .map(|q| OutQuestion {
                    id: &q.id,
                    kind: q.kind.type_name(),
                    title: q.title.as_deref(),
                    points: q.points,
                    pool: q.pool.as_deref(),
                    prompt: &q.prompt,
                    body: OutBody::from_kind(&q.kind, exam_editor),
                })
                .collect(),
        }
    }
}

impl<'a> OutBody<'a> {
    fn from_kind(kind: &'a QuestionKind, exam_editor: EditorFeatures) -> Self {
        match kind {
            QuestionKind::MultipleChoice(mc) => OutBody::MultipleChoice {
                multiple: mc.multiple,
                shuffle: mc.shuffle,
                scoring: mc.scoring,
                options: &mc.options,
            },
            QuestionKind::TrueFalse(tf) => OutBody::TrueFalse { answer: tf.answer },
            QuestionKind::ShortAnswer(sa) => {
                let mut accept = Vec::new();
                let mut accept_regex = Vec::new();
                let mut accept_number = None;
                for m in &sa.accept {
                    match m {
                        Matcher::Exact { value } => accept.push(value.as_str()),
                        Matcher::Regex { pattern } => accept_regex.push(pattern.as_str()),
                        Matcher::Numeric { value, tolerance } => {
                            accept_number = Some(RawNumeric { value: *value, tolerance: *tolerance })
                        }
                    }
                }
                OutBody::ShortAnswer { case_sensitive: sa.case_sensitive, accept, accept_regex, accept_number }
            }
            QuestionKind::LongAnswer(la) => OutBody::LongAnswer(la),
            QuestionKind::Code(c) => OutBody::Code {
                language: &c.language,
                allow_run: c.allow_run,
                stdin: c.stdin.as_deref(),
                time_limit_ms: c.time_limit_ms,
                memory_limit_mb: c.memory_limit_mb,
                editor: c.editor.map(|e| RawEditor::diff(e, exam_editor)).filter(|e| !e.is_empty()),
                files: &c.files,
                tests: &c.tests,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn option_letters() {
        assert_eq!(option_letter(0), "a");
        assert_eq!(option_letter(25), "z");
        assert_eq!(option_letter(26), "aa");
        assert_eq!(option_letter(27), "ab");
        assert_eq!(option_letter(52), "ba");
    }

    #[test]
    fn code_question_defaults_match_model() {
        let d = code_question_defaults();
        assert!(d.allow_run);
        assert_eq!(d.time_limit_ms, 2_000);
        assert_eq!(d.memory_limit_mb, 256);
    }
}
