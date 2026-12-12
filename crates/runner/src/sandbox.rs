//! Where code runs. Instructors get Docker: no network, a read-only system,
//! no privileges, and limits on memory, processes and time. The local backend
//! runs code directly and exists only for development and tests.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use deskcheck_exam_format::Language;

use crate::process::{self, Exit, Finished};

/// Output kept per stream; enough to see what went wrong.
pub const MAX_OUTPUT: usize = 64 * 1024;
/// Memory for compilers, which need more than the programs they build.
const COMPILE_MEMORY_MB: u32 = 1024;
pub const COMPILE_TIMEOUT: Duration = Duration::from_secs(60);
/// Starting a container takes time that isn't the student's.
const CONTAINER_OVERHEAD: Duration = Duration::from_secs(10);
/// Exit status of `timeout(1)` when it stopped the program.
const TIMEOUT_EXIT: i32 = 124;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub time: Duration,
    pub memory_mb: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum SandboxError {
    #[error("Docker isn't available: {0}")]
    NoDocker(String),
    #[error("Couldn't download the {image} runner image: {detail}")]
    Pull { image: String, detail: String },
    #[error("{0}")]
    Unavailable(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

pub trait Sandbox: Send + Sync {
    /// Get ready to run `language` (downloading what it needs).
    fn prepare(&self, language: &Language) -> Result<(), SandboxError>;
    /// Run `argv` in `dir`, which holds the student's files. `writable` lets
    /// the program write there (compilers do; tests don't).
    fn exec(
        &self,
        language: &Language,
        dir: &Path,
        argv: &[String],
        stdin: &str,
        limits: Limits,
        writable: bool,
    ) -> Result<Finished, SandboxError>;
}

// Docker ----------------------------------------------------------------------

pub struct Docker {
    program: PathBuf,
}

impl Docker {
    /// Find a working Docker. On macOS, apps started from the Dock don't see
    /// the shell's PATH, so look where Docker Desktop installs too.
    pub fn detect() -> Result<(Self, String), SandboxError> {
        let candidates = [
            "docker",
            "/usr/local/bin/docker",
            "/opt/homebrew/bin/docker",
            "/Applications/Docker.app/Contents/Resources/bin/docker",
        ];
        let mut last = "Docker isn't installed. Install Docker Desktop, start it, then try again.".to_owned();
        for program in candidates {
            let mut cmd = Command::new(program);
            cmd.args(["version", "--format", "{{.Server.Version}}"]);
            match process::run(&mut cmd, "", Duration::from_secs(15), 4096) {
                Ok(f) if f.exit == Exit::Code(0) => {
                    return Ok((Self { program: program.into() }, f.stdout.trim().to_owned()));
                }
                Ok(f) => {
                    last = if f.stderr.contains("daemon") || f.stderr.contains("connect") {
                        "Docker is installed but not running. Start Docker Desktop, then try again.".to_owned()
                    } else {
                        f.stderr.trim().to_owned()
                    }
                }
                Err(_) => continue,
            }
        }
        Err(SandboxError::NoDocker(last))
    }

    fn command(&self) -> Command {
        Command::new(&self.program)
    }
}

/// The `docker run` arguments for one sandboxed command. Pure, so it can be tested.
pub fn docker_run_args(
    name: &str,
    image: &str,
    dir: &Path,
    argv: &[String],
    limits: Limits,
    writable: bool,
) -> Vec<String> {
    let mount = format!("type=bind,source={},target=/work{}", dir.display(), if writable { "" } else { ",readonly" });
    let secs = limits.time.as_secs_f64().max(0.1);
    let mut args: Vec<String> = [
        "run",
        "--rm",
        "--interactive",
        "--pull=never",
        "--network=none",
        "--cap-drop=ALL",
        "--security-opt=no-new-privileges",
        "--read-only",
        "--tmpfs=/tmp:rw,exec,size=256m",
        "--pids-limit=128",
        "--cpus=1",
        "--user=65534:65534",
        "--workdir=/work",
        "--env=HOME=/tmp",
        "--env=GOCACHE=/tmp/go-cache",
        "--env=DOTNET_CLI_HOME=/tmp",
    ]
    .map(String::from)
    .into();
    args.push(format!("--name={name}"));
    args.push(format!("--memory={}m", limits.memory_mb));
    args.push(format!("--memory-swap={}m", limits.memory_mb));
    args.push(format!("--mount={mount}"));
    args.push(image.to_owned());
    // timeout(1) inside the container measures the program, not container startup.
    args.extend(["timeout", "--kill-after=1", &format!("{secs:.2}")].map(String::from));
    args.extend(argv.iter().cloned());
    args
}

impl Sandbox for Docker {
    fn prepare(&self, language: &Language) -> Result<(), SandboxError> {
        let mut inspect = self.command();
        inspect.args(["image", "inspect", "--format", "{{.Id}}", &language.image]);
        if process::run(&mut inspect, "", Duration::from_secs(30), 4096)?.exit == Exit::Code(0) {
            return Ok(());
        }
        let mut pull = self.command();
        pull.args(["pull", &language.image]);
        let f = process::run(&mut pull, "", Duration::from_secs(15 * 60), MAX_OUTPUT)?;
        match f.exit {
            Exit::Code(0) => Ok(()),
            _ => Err(SandboxError::Pull { image: language.image.clone(), detail: f.stderr.trim().to_owned() }),
        }
    }

    fn exec(
        &self,
        language: &Language,
        dir: &Path,
        argv: &[String],
        stdin: &str,
        limits: Limits,
        writable: bool,
    ) -> Result<Finished, SandboxError> {
        let name = container_name();
        let mut cmd = self.command();
        cmd.args(docker_run_args(&name, &language.image, dir, argv, limits, writable));
        let mut f = process::run(&mut cmd, stdin, limits.time + CONTAINER_OVERHEAD, MAX_OUTPUT)?;
        // Killing `docker run` doesn't stop the container; remove it by name.
        if f.exit == Exit::TimedOut {
            let mut rm = self.command();
            rm.args(["rm", "--force", &name]);
            let _ = process::run(&mut rm, "", Duration::from_secs(30), 4096);
        }
        if f.exit == Exit::Code(TIMEOUT_EXIT) {
            f.exit = Exit::TimedOut;
        }
        // 125: Docker itself failed (bad image, daemon gone) rather than the program.
        if f.exit == Exit::Code(125) {
            return Err(SandboxError::NoDocker(f.stderr.trim().to_owned()));
        }
        Ok(f)
    }
}

fn container_name() -> String {
    let mut bytes = [0u8; 6];
    let _ = getrandom::fill(&mut bytes);
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("deskcheck-run-{hex}")
}

// Local (development only) -------------------------------------------------------

/// Runs commands directly on this computer, with only a time limit. Student
/// code could do anything the user can, so this is never used for real exams.
#[cfg(any(test, feature = "local"))]
pub struct Local;

#[cfg(any(test, feature = "local"))]
impl Sandbox for Local {
    fn prepare(&self, _: &Language) -> Result<(), SandboxError> {
        Ok(())
    }

    fn exec(
        &self,
        _: &Language,
        dir: &Path,
        argv: &[String],
        stdin: &str,
        limits: Limits,
        _: bool,
    ) -> Result<Finished, SandboxError> {
        let mut argv = argv.to_vec();
        // The registry targets Linux images; adapt the two spellings that differ on Windows.
        if cfg!(windows) {
            if argv[0] == "python3" {
                argv[0] = "python".into();
            }
            if argv[0] == "./main" {
                argv[0] = dir.join("main.exe").display().to_string();
            }
        } else if argv[0] == "./main" {
            argv[0] = dir.join("main").display().to_string();
        }
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..]).current_dir(dir);
        process::run(&mut cmd, stdin, limits.time, MAX_OUTPUT).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => SandboxError::Unavailable(format!("{} isn't installed on this computer.", argv[0])),
            _ => e.into(),
        })
    }
}

pub(crate) fn compile_limits() -> Limits {
    Limits { time: COMPILE_TIMEOUT, memory_mb: COMPILE_MEMORY_MB }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docker_runs_locked_down() {
        let args = docker_run_args(
            "deskcheck-run-1",
            "python:3.12-slim",
            Path::new("/tmp/job"),
            &["python3".into(), "main.py".into()],
            Limits { time: Duration::from_millis(1500), memory_mb: 128 },
            false,
        );
        for flag in ["--network=none", "--read-only", "--cap-drop=ALL", "--pull=never", "--memory=128m"] {
            assert!(args.iter().any(|a| a == flag), "missing {flag}");
        }
        assert!(args.contains(&"--mount=type=bind,source=/tmp/job,target=/work,readonly".to_owned()));
        let image = args.iter().position(|a| a == "python:3.12-slim").unwrap();
        assert_eq!(args[image + 1..], ["timeout", "--kill-after=1", "1.50", "python3", "main.py"]);
    }

    #[test]
    fn compiling_may_write_the_work_dir() {
        let args = docker_run_args(
            "n",
            "gcc:14",
            Path::new("/w"),
            &[],
            Limits { time: COMPILE_TIMEOUT, memory_mb: COMPILE_MEMORY_MB },
            true,
        );
        assert!(args.contains(&"--mount=type=bind,source=/w,target=/work".to_owned()));
    }
}
