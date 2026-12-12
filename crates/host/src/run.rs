//! Students' Run requests: checked by the session, then queued for a small
//! pool of workers, so a class pressing Run at once waits its turn instead of
//! starting a compiler each. A student has at most one run in flight, which
//! also keeps the queue fair.

use std::collections::HashSet;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;

use deskcheck_exam_format::{CodeQuestion, FileContent};
use deskcheck_protocol::{HostMessage, RunResult};
use tokio::sync::mpsc::UnboundedSender;

use crate::session::Outgoing;

/// Compiles and runs code. Provided by the app (Docker); the host only queues.
pub trait CodeRunner: Send + Sync {
    /// Compile `files` and run them with `stdin`, within the question's limits.
    /// Blocks until done.
    fn run(&self, question: &CodeQuestion, files: &[FileContent], stdin: &str) -> RunResult;

    /// Called once when hosting starts, with every question students can run,
    /// so slow preparation (downloading compilers) happens before the exam.
    fn prepare(&self, _questions: &[CodeQuestion]) {}
}

/// Largest submission a Run accepts, all files together.
pub const MAX_RUN_SOURCE: usize = 512 * 1024;
pub const MAX_RUN_STDIN: usize = 64 * 1024;

struct Job {
    student: String,
    request_id: u32,
    question: CodeQuestion,
    files: Vec<FileContent>,
    stdin: String,
    reply: UnboundedSender<Outgoing>,
}

pub(crate) struct RunPool {
    jobs: Sender<Job>,
    busy: Arc<Mutex<HashSet<String>>>,
}

impl RunPool {
    pub fn start(runner: Arc<dyn CodeRunner>) -> Self {
        let workers = thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, 4);
        let (jobs, rx) = channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        let busy = Arc::new(Mutex::new(HashSet::new()));
        for i in 0..workers {
            let (rx, busy, runner) = (Arc::clone(&rx), Arc::clone(&busy), Arc::clone(&runner));
            let spawned = thread::Builder::new().name(format!("deskcheck-run-{i}")).spawn(move || {
                loop {
                    // Hold the lock only to take a job; ends when the session drops the pool.
                    let job = match rx.lock().unwrap_or_else(|e| e.into_inner()).recv() {
                        Ok(job) => job,
                        Err(_) => break,
                    };
                    let result = runner.run(&job.question, &job.files, &job.stdin);
                    busy.lock().unwrap_or_else(|e| e.into_inner()).remove(&job.student);
                    // The student may have gone; their client gives up on the run itself.
                    let _ = job.reply.send(Outgoing::Message(HostMessage::RunResult { request_id: job.request_id, result }));
                }
            });
            if let Err(e) = spawned {
                tracing::error!(error = %e, "couldn't start a code runner thread");
            }
        }
        Self { jobs, busy }
    }

    /// Queue a run, unless this student already has one going.
    pub fn submit(
        &self,
        student: &str,
        request_id: u32,
        question: CodeQuestion,
        files: Vec<FileContent>,
        stdin: String,
        reply: UnboundedSender<Outgoing>,
    ) -> Result<(), RunResult> {
        if !self.busy.lock().unwrap_or_else(|e| e.into_inner()).insert(student.to_owned()) {
            return Err(RunResult::Busy);
        }
        let job = Job { student: student.to_owned(), request_id, question, files, stdin, reply };
        self.jobs.send(job).map_err(|_| {
            self.busy.lock().unwrap_or_else(|e| e.into_inner()).remove(student);
            RunResult::Unavailable { reason: "The code runner stopped. Tell your instructor.".into() }
        })
    }
}
