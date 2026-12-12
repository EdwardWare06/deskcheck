//! The in-memory exam model.
//!
//! This is the instructor's complete view of an exam, answers included. It is
//! never sent to students as-is: see [`crate::student`] for the redacted view.
//!
//! The model round-trips through JSON (between the instructor UI and the Rust
//! core) using the derived serde impls. Exam *files* are TOML and are parsed by
//! [`crate::parse_exam`], which is stricter than these derives so that typos in
//! hand-written files are reported instead of silently ignored.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Version of the exam file format. Bumped on incompatible changes.
pub const FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Exam {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub course: Option<String>,
    /// Markdown shown on the waiting screen and at the top of the exam.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub instructions: Option<String>,
    pub duration_minutes: u32,
    #[serde(default)]
    pub settings: ExamSettings,
    /// Groups of interchangeable questions; see [`crate::pools`]. Empty for
    /// an exam where everyone gets every question.
    #[serde(default)]
    pub pools: Vec<QuestionPool>,
    pub questions: Vec<Question>,
}

/// A set of interchangeable questions, of which each student gets `pick`.
/// Questions join a pool by naming it in [`Question::pool`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct QuestionPool {
    pub id: String,
    /// How many of the pool's questions each student gets.
    pub pick: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct ExamSettings {
    /// Present questions in a per-student order.
    pub shuffle_questions: bool,
    pub editor: EditorFeatures,
    pub integrity: IntegrityPolicy,
}

/// Editor assistance the student is allowed. Set exam-wide and optionally
/// overridden per code question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct EditorFeatures {
    /// Typing `(` inserts `)`, and likewise for brackets and quotes.
    pub auto_close_brackets: bool,
    /// Keep indentation on Enter and indent after `{` / `:`.
    pub auto_indent: bool,
    /// Highlight the bracket matching the one under the cursor.
    pub bracket_matching: bool,
    /// Suggest words that already appear in the student's own file.
    pub word_suggestions: bool,
    /// Language snippets such as `for` loops.
    pub snippets: bool,
}

impl Default for EditorFeatures {
    fn default() -> Self {
        Self {
            auto_close_brackets: true,
            auto_indent: true,
            bracket_matching: true,
            word_suggestions: false,
            snippets: false,
        }
    }
}

/// How integrity signals are judged for this exam. Nothing here ever changes
/// a grade; it only decides how prominently an event is shown to the proctor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct IntegrityPolicy {
    /// Time away from the exam that is ignored when the student was not using
    /// the computer (a notification, a stray dialog).
    pub grace_ms: u32,
    /// Time away after which an absence is flagged even with no input.
    pub flag_after_ms: u32,
    /// Pause the student's exam on a flag until the proctor resumes it.
    pub hold_on_flag: bool,
    /// Extra process names to treat as forbidden, on top of the built-in list.
    pub blocked_apps: Vec<String>,
}

impl Default for IntegrityPolicy {
    fn default() -> Self {
        Self {
            grace_ms: 2_000,
            flag_after_ms: 10_000,
            hold_on_flag: false,
            blocked_apps: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Question {
    /// Stable identifier, unique within the exam. Answers refer to it.
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// Markdown. Fenced code blocks are syntax-highlighted for the student.
    pub prompt: String,
    pub points: f64,
    /// The [`QuestionPool`] this question belongs to, if any. A pooled
    /// question is only given to the students it is picked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pool: Option<String>,
    #[serde(flatten)]
    pub kind: QuestionKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum QuestionKind {
    MultipleChoice(MultipleChoice),
    TrueFalse(TrueFalse),
    ShortAnswer(ShortAnswer),
    LongAnswer(LongAnswer),
    Code(CodeQuestion),
}

impl QuestionKind {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::MultipleChoice(_) => "multiple_choice",
            Self::TrueFalse(_) => "true_false",
            Self::ShortAnswer(_) => "short_answer",
            Self::LongAnswer(_) => "long_answer",
            Self::Code(_) => "code",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MultipleChoice {
    pub options: Vec<ChoiceOption>,
    /// Allow selecting more than one option.
    #[serde(default)]
    pub multiple: bool,
    /// Present options in a per-student order.
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default)]
    pub scoring: ChoiceScoring,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ChoiceOption {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub correct: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ChoiceScoring {
    /// Full points only for exactly the correct set.
    #[default]
    AllOrNothing,
    /// For multi-select: +1 per correct pick, -1 per wrong pick, floored at 0,
    /// scaled to the question's points.
    Partial,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TrueFalse {
    pub answer: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ShortAnswer {
    /// Ways an answer can be accepted automatically. Empty means the question
    /// is graded by hand.
    #[serde(default)]
    pub accept: Vec<Matcher>,
    #[serde(default)]
    pub case_sensitive: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum Matcher {
    /// Equal after trimming and collapsing internal whitespace.
    Exact { value: String },
    /// Regular expression that must match the whole (trimmed) answer.
    Regex { pattern: String },
    /// A number within `tolerance` of `value`.
    Numeric { value: f64, tolerance: f64 },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LongAnswer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub min_words: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub max_words: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CodeQuestion {
    /// Language id from the registry, e.g. `cpp`, `python`, `java`.
    pub language: String,
    /// Starter files. The first file is the one opened initially.
    pub files: Vec<SourceFile>,
    /// Whether the student may compile and run their code during the exam.
    #[serde(default = "default_true")]
    pub allow_run: bool,
    /// Text pre-filled into the Run panel's input box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub stdin: Option<String>,
    #[serde(default)]
    pub tests: Vec<TestCase>,
    #[serde(default = "default_time_limit_ms")]
    pub time_limit_ms: u32,
    #[serde(default = "default_memory_limit_mb")]
    pub memory_limit_mb: u32,
    /// Per-question override of the exam-wide editor features.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub editor: Option<EditorFeatures>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SourceFile {
    pub name: String,
    #[serde(default)]
    pub content: String,
    /// Shown to the student but not editable (e.g. a provided header).
    #[serde(default)]
    pub readonly: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TestCase {
    pub name: String,
    #[serde(default)]
    pub stdin: String,
    pub expected: String,
    /// Hidden tests are never sent to the student; they grade the submission.
    #[serde(default)]
    pub hidden: bool,
    /// Relative weight of this test within the question.
    #[serde(default = "default_weight")]
    pub weight: f64,
    #[serde(default)]
    pub compare: OutputCompare,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum OutputCompare {
    /// Ignore trailing whitespace on each line and trailing blank lines.
    #[default]
    Lines,
    /// Byte-for-byte.
    Exact,
    /// Compare whitespace-separated tokens.
    Tokens,
}

fn default_true() -> bool {
    true
}
fn default_time_limit_ms() -> u32 {
    2_000
}
fn default_memory_limit_mb() -> u32 {
    256
}
fn default_weight() -> f64 {
    1.0
}

/// A student's answer to one question.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum Answer {
    Choice { selected: Vec<String> },
    Boolean { value: bool },
    Text { text: String },
    Code { files: Vec<FileContent> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FileContent {
    pub name: String,
    pub content: String,
}

impl Exam {
    pub fn question(&self, id: &str) -> Option<&Question> {
        self.questions.iter().find(|q| q.id == id)
    }
}
