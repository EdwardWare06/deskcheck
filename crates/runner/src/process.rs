//! Running one process with input, a wall-clock limit and capped output.

use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// How a process ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Code(i32),
    /// Killed by a signal (Unix) or ended without a code.
    Killed,
    /// Still running at the deadline, so we killed it.
    TimedOut,
}

#[derive(Debug, Clone)]
pub struct Finished {
    pub exit: Exit,
    pub stdout: String,
    pub stderr: String,
    /// Some output was dropped because it went over the limit.
    pub truncated: bool,
    pub elapsed: Duration,
}

/// Run `command` to completion, feeding it `stdin`. Output beyond `max_output`
/// bytes per stream is read and discarded, so a program printing forever
/// can't fill memory or block on a full pipe.
pub fn run(command: &mut Command, stdin: &str, timeout: Duration, max_output: usize) -> std::io::Result<Finished> {
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let start = Instant::now();
    let mut child = command.spawn()?;

    let input = stdin.as_bytes().to_vec();
    let mut pipe_in = child.stdin.take().expect("stdin is piped");
    // A program that never reads its input must not block us, so write from a thread.
    let writer = thread::spawn(move || {
        let _ = pipe_in.write_all(&input);
    });
    let out = capture(child.stdout.take().expect("stdout is piped"), max_output);
    let err = capture(child.stderr.take().expect("stderr is piped"), max_output);

    let exit = wait(&mut child, timeout)?;
    let elapsed = start.elapsed();
    // A process the program started can outlive it and hold the pipes open;
    // give the readers a moment to drain, then take what they have.
    let drain = Instant::now() + Duration::from_secs(2);
    while !(out.0.is_finished() && err.0.is_finished() && writer.is_finished()) && Instant::now() < drain {
        thread::sleep(Duration::from_millis(5));
    }
    let take = |c: &Captured| {
        let (bytes, cut) = &*c.1.lock().unwrap_or_else(|e| e.into_inner());
        (String::from_utf8_lossy(bytes).into_owned(), *cut)
    };
    let ((stdout, out_cut), (stderr, err_cut)) = (take(&out), take(&err));
    Ok(Finished { exit, stdout, stderr, truncated: out_cut || err_cut, elapsed })
}

type Captured = (thread::JoinHandle<()>, Arc<Mutex<(Vec<u8>, bool)>>);

fn capture(mut pipe: impl Read + Send + 'static, max: usize) -> Captured {
    let shared = Arc::new(Mutex::new((Vec::new(), false)));
    let sink = Arc::clone(&shared);
    let handle = thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let mut kept = sink.lock().unwrap_or_else(|e| e.into_inner());
                    let room = max.saturating_sub(kept.0.len());
                    kept.0.extend_from_slice(&buf[..n.min(room)]);
                    kept.1 |= n > room;
                }
            }
        }
    });
    (handle, shared)
}

fn wait(child: &mut Child, timeout: Duration) -> std::io::Result<Exit> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status.code().map_or(Exit::Killed, Exit::Code));
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(Exit::TimedOut);
        }
        thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(script: &str) -> Command {
        if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/C", script]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", script]);
            c
        }
    }

    #[test]
    fn captures_output_and_exit_code() {
        let f = run(&mut shell("echo hi && exit 3"), "", Duration::from_secs(10), 1024).unwrap();
        assert_eq!(f.exit, Exit::Code(3));
        assert_eq!(f.stdout.trim(), "hi");
        assert!(!f.truncated);
    }

    #[test]
    fn kills_at_the_deadline() {
        let started = Instant::now();
        // Through a shell, so the sleeping process is a grandchild that keeps the pipes open.
        let script = if cfg!(windows) { "ping -n 30 127.0.0.1" } else { "sleep 30" };
        let f = run(&mut shell(script), "", Duration::from_millis(300), 1024).unwrap();
        assert_eq!(f.exit, Exit::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(5), "took {:?}", started.elapsed());
    }

    #[test]
    fn caps_output() {
        let script = if cfg!(windows) {
            "for /L %i in (1,1,2000) do @echo 0123456789"
        } else {
            "i=0; while [ $i -lt 2000 ]; do echo 0123456789; i=$((i+1)); done"
        };
        let f = run(&mut shell(script), "", Duration::from_secs(30), 100).unwrap();
        assert_eq!(f.stdout.len(), 100);
        assert!(f.truncated);
    }
}
