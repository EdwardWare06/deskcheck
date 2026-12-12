//! Compiles a student's code once and runs it against each of a question's
//! tests, in a sandbox (see [`sandbox`]).
//!
//! The result is a suggestion: the instructor sees what passed and decides
//! the points.

pub mod process;
pub mod sandbox;

use std::path::Path;
use std::time::Duration;

use deskcheck_exam_format::{CodeQuestion, FileContent, Language, language, outputs_match};
use serde::Serialize;
use ts_rs::TS;

use crate::process::{Exit, Finished};
pub use crate::sandbox::{Docker, Limits, Sandbox, SandboxError};
#[cfg(any(test, feature = "local"))]
pub use crate::sandbox::Local;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TestStatus {
    Passed,
    WrongOutput,
    /// Exited with an error (an exception, a crash, a nonzero exit code).
    Crashed,
    TimedOut,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct TestResult {
    pub name: String,
    pub hidden: bool,
    pub weight: f64,
    pub status: TestStatus,
    pub stdin: String,
    pub expected: String,
    pub stdout: String,
    pub stderr: String,
    #[ts(optional)]
    pub exit_code: Option<i32>,
    /// Output was cut off at the limit.
    pub truncated: bool,
    #[ts(type = "number")]
    pub time_ms: u64,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct TestReport {
    pub language: String,
    /// Set when the code didn't compile; no tests ran.
    #[ts(optional)]
    pub compile_error: Option<String>,
    /// Compiler warnings, when it did compile.
    #[ts(optional)]
    pub compile_output: Option<String>,
    pub tests: Vec<TestResult>,
    /// Points the passing tests are worth, by weight.
    pub suggested_points: f64,
    pub max_points: f64,
}

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("Deskcheck can't run {0} code.")]
    UnknownLanguage(String),
    #[error("Running {0} code isn't supported yet.")]
    NoImage(String),
    #[error("This question has no tests to run.")]
    NoTests,
    #[error("The file name {0:?} isn't allowed.")]
    BadFileName(String),
    #[error(transparent)]
    Sandbox(#[from] SandboxError),
}

/// The files to compile: the question's own files, with the student's text for
/// those they could edit. Read-only files always come from the question, so
/// nobody can change a provided test harness.
pub fn job_files(question: &CodeQuestion, submitted: &[FileContent]) -> Vec<FileContent> {
    question
        .files
        .iter()
        .map(|f| {
            let content = if f.readonly {
                f.content.clone()
            } else {
                submitted.iter().find(|s| s.name == f.name).map_or_else(|| f.content.clone(), |s| s.content.clone())
            };
            FileContent { name: f.name.clone(), content }
        })
        .collect()
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name.len() <= 100
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// Fill in `{sources}`, `{main}` and `{stem}` (see languages.toml).
pub fn expand(argv: &[String], language: &Language, files: &[FileContent]) -> Vec<String> {
    let main = files
        .iter()
        .find(|f| f.name == language.main_file)
        .or_else(|| files.first())
        .map_or(language.main_file.as_str(), |f| f.name.as_str());
    let stem = main.rsplit_once('.').map_or(main, |(s, _)| s);
    let ext = format!(".{}", language.extension);
    argv.iter()
        .flat_map(|a| match a.as_str() {
            "{sources}" => files.iter().filter(|f| f.name.ends_with(&ext)).map(|f| f.name.clone()).collect(),
            "{main}" => vec![main.to_owned()],
            "{stem}" => vec![stem.to_owned()],
            other => vec![other.to_owned()],
        })
        .collect()
}

/// Weighted share of the question's points for the tests that passed.
pub fn suggested_points(tests: &[TestResult], max_points: f64) -> f64 {
    let total: f64 = tests.iter().map(|t| t.weight).sum();
    if total <= 0.0 {
        return 0.0;
    }
    let passed: f64 = tests.iter().filter(|t| t.status == TestStatus::Passed).map(|t| t.weight).sum();
    (max_points * passed / total * 100.0).round() / 100.0
}

/// Compiled code, ready to run.
struct Built {
    lang: &'static Language,
    run: Vec<String>,
    /// Compiler warnings, if any.
    output: Option<String>,
}

/// Write the job's files to `work` and compile them. The inner `Err` is the
/// student's compile error; the outer one means we couldn't try.
fn build(
    sandbox: &dyn Sandbox,
    work: &Path,
    question: &CodeQuestion,
    submitted: &[FileContent],
) -> Result<Result<Built, String>, RunError> {
    let lang = language(&question.language).ok_or_else(|| RunError::UnknownLanguage(question.language.clone()))?;
    if lang.image.starts_with("deskcheck/") {
        return Err(RunError::NoImage(lang.name.clone()));
    }
    let files = job_files(question, submitted);
    for f in &files {
        if !safe_name(&f.name) {
            return Err(RunError::BadFileName(f.name.clone()));
        }
        std::fs::write(work.join(&f.name), &f.content).map_err(SandboxError::from)?;
    }
    open_to_sandbox_user(work)?;
    sandbox.prepare(lang)?;

    let mut output = None;
    if let Some(compile) = &lang.compile {
        let argv = expand(compile, lang, &files);
        let f = sandbox.exec(lang, work, &argv, "", sandbox::compile_limits(), true)?;
        let text = format!("{}{}", f.stdout, f.stderr).trim().to_owned();
        match f.exit {
            Exit::Code(0) => output = Some(text).filter(|o| !o.is_empty()),
            Exit::TimedOut => return Ok(Err("Compiling took too long.".into())),
            _ => return Ok(Err(if text.is_empty() { "The code didn't compile.".into() } else { text })),
        }
    }
    Ok(Ok(Built { lang, run: expand(&lang.run, lang, &files), output }))
}

fn limits_of(question: &CodeQuestion) -> Limits {
    Limits { time: Duration::from_millis(u64::from(question.time_limit_ms)), memory_mb: question.memory_limit_mb }
}

/// Compile `submitted` and run every test of `question` in `sandbox`. `work`
/// is an empty directory for the job's files; the caller removes it.
pub fn run_tests(
    sandbox: &dyn Sandbox,
    work: &Path,
    question: &CodeQuestion,
    max_points: f64,
    submitted: &[FileContent],
) -> Result<TestReport, RunError> {
    if question.tests.is_empty() {
        return Err(RunError::NoTests);
    }
    let mut report = TestReport {
        language: language(&question.language).map_or_else(|| question.language.clone(), |l| l.name.clone()),
        compile_error: None,
        compile_output: None,
        tests: Vec::new(),
        suggested_points: 0.0,
        max_points,
    };
    let built = match build(sandbox, work, question, submitted)? {
        Ok(b) => b,
        Err(e) => {
            report.compile_error = Some(e);
            return Ok(report);
        }
    };
    report.compile_output = built.output.clone();
    for t in &question.tests {
        let f = sandbox.exec(built.lang, work, &built.run, &t.stdin, limits_of(question), false)?;
        report.tests.push(judge(t, f));
    }
    report.suggested_points = suggested_points(&report.tests, max_points);
    Ok(report)
}

/// What happened when a student pressed Run.
#[derive(Debug, Clone)]
pub enum RunOnce {
    CompileError(String),
    Ran(Finished),
}

/// Compile `submitted` and run it once with the student's own input, as the
/// Run button does during an exam.
pub fn run_once(
    sandbox: &dyn Sandbox,
    work: &Path,
    question: &CodeQuestion,
    submitted: &[FileContent],
    stdin: &str,
) -> Result<RunOnce, RunError> {
    match build(sandbox, work, question, submitted)? {
        Err(e) => Ok(RunOnce::CompileError(e)),
        Ok(b) => Ok(RunOnce::Ran(sandbox.exec(b.lang, work, &b.run, stdin, limits_of(question), false)?)),
    }
}

fn judge(test: &deskcheck_exam_format::TestCase, f: Finished) -> TestResult {
    let status = match f.exit {
        Exit::TimedOut => TestStatus::TimedOut,
        Exit::Code(0) if outputs_match(test.compare, &test.expected, &f.stdout) => TestStatus::Passed,
        Exit::Code(0) => TestStatus::WrongOutput,
        _ => TestStatus::Crashed,
    };
    TestResult {
        name: test.name.clone(),
        hidden: test.hidden,
        weight: test.weight,
        status,
        stdin: test.stdin.clone(),
        expected: test.expected.clone(),
        stdout: f.stdout,
        stderr: f.stderr,
        exit_code: match f.exit {
            Exit::Code(c) => Some(c),
            _ => None,
        },
        truncated: f.truncated,
        time_ms: f.elapsed.as_millis() as u64,
    }
}

/// The sandbox runs as an unprivileged user, which must be able to write
/// compiler output into the job directory.
fn open_to_sandbox_user(dir: &Path) -> Result<(), SandboxError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o777))?;
        for entry in std::fs::read_dir(dir)? {
            std::fs::set_permissions(entry?.path(), std::fs::Permissions::from_mode(0o666))?;
        }
    }
    let _ = dir;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskcheck_exam_format::{OutputCompare, SourceFile, TestCase};

    fn result(status: TestStatus, weight: f64) -> TestResult {
        TestResult {
            name: String::new(),
            hidden: false,
            weight,
            status,
            stdin: String::new(),
            expected: String::new(),
            stdout: String::new(),
            stderr: String::new(),
            exit_code: None,
            truncated: false,
            time_ms: 0,
        }
    }

    #[test]
    fn points_follow_test_weights() {
        let tests = [result(TestStatus::Passed, 1.0), result(TestStatus::WrongOutput, 1.0), result(TestStatus::Passed, 2.0)];
        assert_eq!(suggested_points(&tests, 8.0), 6.0);
        assert_eq!(suggested_points(&[], 8.0), 0.0);
    }

    #[test]
    fn placeholders_expand() {
        let java = language("java").unwrap();
        let files = vec![
            FileContent { name: "Main.java".into(), content: String::new() },
            FileContent { name: "List.java".into(), content: String::new() },
            FileContent { name: "notes.txt".into(), content: String::new() },
        ];
        let compile = expand(java.compile.as_ref().unwrap(), java, &files);
        assert_eq!(compile[compile.len() - 2..], ["Main.java", "List.java"]);
        assert_eq!(expand(&java.run, java, &files).last().unwrap(), "Main");
    }

    #[test]
    fn read_only_files_come_from_the_question() {
        let q = CodeQuestion {
            language: "python".into(),
            files: vec![
                SourceFile { name: "main.py".into(), content: "starter".into(), readonly: false },
                SourceFile { name: "harness.py".into(), content: "provided".into(), readonly: true },
            ],
            allow_run: false,
            stdin: None,
            tests: vec![],
            time_limit_ms: 1000,
            memory_limit_mb: 64,
            editor: None,
        };
        let submitted = [
            FileContent { name: "main.py".into(), content: "mine".into() },
            FileContent { name: "harness.py".into(), content: "tampered".into() },
            FileContent { name: "extra.py".into(), content: "ignored".into() },
        ];
        let files = job_files(&q, &submitted);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].content, "mine");
        assert_eq!(files[1].content, "provided");
    }

    #[test]
    fn file_names_cant_escape_the_job() {
        for bad in ["../x.py", "a/b.py", ".hidden", "", "a\\b.py"] {
            assert!(!safe_name(bad), "{bad:?}");
        }
        assert!(safe_name("Main.java"));
    }

    #[test]
    fn judging() {
        let t = TestCase {
            name: "t".into(),
            stdin: String::new(),
            expected: "3\n".into(),
            hidden: false,
            weight: 1.0,
            compare: OutputCompare::Lines,
        };
        let done = |exit, out: &str| Finished {
            exit,
            stdout: out.into(),
            stderr: String::new(),
            truncated: false,
            elapsed: Duration::ZERO,
        };
        assert_eq!(judge(&t, done(Exit::Code(0), "3  \n\n")).status, TestStatus::Passed);
        assert_eq!(judge(&t, done(Exit::Code(0), "4")).status, TestStatus::WrongOutput);
        assert_eq!(judge(&t, done(Exit::Code(1), "3")).status, TestStatus::Crashed);
        assert_eq!(judge(&t, done(Exit::TimedOut, "3")).status, TestStatus::TimedOut);
    }
}
