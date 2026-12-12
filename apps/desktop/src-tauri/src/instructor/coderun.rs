//! Running code on the instructor's computer: for students pressing Run during
//! an exam (through the host), and for the instructor running tests while
//! grading.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use deskcheck_exam_format::{CodeQuestion, FileContent, language};
use deskcheck_host::CodeRunner;
use deskcheck_protocol::RunResult;
use deskcheck_runner::process::Exit;
use deskcheck_runner::{Docker, RunError, RunOnce, Sandbox, SandboxError, run_once};

/// The sandbox to run code in: Docker, or in a debug build with
/// `DESKCHECK_DEV_LOCAL_RUNNER=1`, this computer directly (for developing
/// without Docker).
pub fn detect_sandbox() -> Result<Arc<dyn Sandbox>, String> {
    #[cfg(debug_assertions)]
    if std::env::var_os("DESKCHECK_DEV_LOCAL_RUNNER").is_some() {
        return Ok(Arc::new(deskcheck_runner::Local));
    }
    Docker::detect().map(|(d, _)| Arc::new(d) as Arc<dyn Sandbox>).map_err(|e| e.to_string())
}

/// A fresh, empty folder under `root` for one job's files.
pub fn job_dir(root: &Path) -> Result<PathBuf, String> {
    let mut bytes = [0u8; 6];
    let _ = getrandom::fill(&mut bytes);
    let name: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let path = root.join(name);
    std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Runs students' code for the host. Docker is found on first use rather than
/// when hosting starts, so starting Docker Desktop mid-exam fixes Run.
pub struct ExamRunner {
    work_root: PathBuf,
    sandbox: Mutex<Option<Arc<dyn Sandbox>>>,
}

impl ExamRunner {
    pub fn new(work_root: PathBuf) -> Self {
        Self { work_root, sandbox: Mutex::new(None) }
    }

    fn sandbox(&self) -> Result<Arc<dyn Sandbox>, String> {
        let mut slot = self.sandbox.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = slot.as_ref() {
            return Ok(Arc::clone(s));
        }
        let s = detect_sandbox()?;
        *slot = Some(Arc::clone(&s));
        Ok(s)
    }

    fn forget_sandbox(&self) {
        *self.sandbox.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// What students see when the problem is on the instructor's side. The detail
/// goes to the log, not to the student.
const RUNNER_DOWN: &str = "Your instructor's computer can't run code right now. Your work is saved; tell your instructor.";

impl CodeRunner for ExamRunner {
    fn run(&self, question: &CodeQuestion, files: &[FileContent], stdin: &str) -> RunResult {
        let sandbox = match self.sandbox() {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(error = %e, "a student pressed Run but code can't be run");
                return RunResult::Unavailable { reason: RUNNER_DOWN.into() };
            }
        };
        let work = match job_dir(&self.work_root) {
            Ok(w) => w,
            Err(e) => {
                tracing::error!(error = %e, "couldn't make a folder for a run");
                return RunResult::Unavailable { reason: RUNNER_DOWN.into() };
            }
        };
        let outcome = run_once(sandbox.as_ref(), &work, question, files, stdin);
        let _ = std::fs::remove_dir_all(&work);
        match outcome {
            Ok(RunOnce::CompileError(output)) => RunResult::CompileError { output },
            Ok(RunOnce::Ran(f)) => {
                let duration_ms = f.elapsed.as_millis().min(u128::from(u32::MAX)) as u32;
                match f.exit {
                    Exit::TimedOut => {
                        RunResult::TimedOut { stdout: f.stdout, stderr: f.stderr, limit_ms: question.time_limit_ms }
                    }
                    exit => {
                        let exit_code = match exit {
                            Exit::Code(c) => c,
                            _ => -1,
                        };
                        let mut stderr = f.stderr;
                        // 137 is SIGKILL, which in the sandbox means the memory limit.
                        if exit_code == 137 {
                            stderr.push_str(&format!(
                                "\n(Stopped: the program used more than {} MB of memory.)",
                                question.memory_limit_mb
                            ));
                        }
                        RunResult::Finished { stdout: f.stdout, stderr, exit_code, duration_ms, truncated: f.truncated }
                    }
                }
            }
            Err(RunError::NoImage(name)) => {
                RunResult::Unavailable { reason: format!("Running {name} code isn't supported yet.") }
            }
            Err(RunError::BadFileName(name)) => {
                RunResult::Unavailable { reason: format!("The file name {name:?} isn't allowed.") }
            }
            Err(e) => {
                tracing::warn!(error = %e, "a student's run failed");
                if matches!(e, RunError::Sandbox(SandboxError::NoDocker(_) | SandboxError::Unavailable(_))) {
                    // Docker may have quit; look for it again next time.
                    self.forget_sandbox();
                }
                RunResult::Unavailable { reason: RUNNER_DOWN.into() }
            }
        }
    }

    fn prepare(&self, questions: &[CodeQuestion]) {
        let Ok(sandbox) = self.sandbox() else { return };
        let languages: HashSet<&str> = questions.iter().map(|q| q.language.as_str()).collect();
        for id in languages {
            if let Some(lang) = language(id)
                && let Err(e) = sandbox.prepare(lang)
            {
                tracing::warn!(language = id, error = %e, "couldn't prepare to run code");
            }
        }
    }
}
