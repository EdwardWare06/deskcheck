//! `deskcheck-loadtest`: simulated students against a host.
//!
//! ```text
//! cargo run --release -p deskcheck-loadtest -- [--students N] [--seconds S] [--no-storm]
//!                                              [--connect ADDRESS:PORT --code CODE]
//! ```
//!
//! Without `--connect` it runs a host in this process, starts the exam once
//! everyone has joined, and checks the host's records afterwards. With
//! `--connect`, start the exam on that computer once the students have joined.

use std::process::ExitCode;
use std::time::Duration;

use deskcheck_loadtest::{Options, run};

#[tokio::main]
async fn main() -> ExitCode {
    let options = match parse(std::env::args().skip(1)) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("deskcheck-loadtest: {e}");
            eprintln!("usage: deskcheck-loadtest [--students N] [--seconds S] [--no-storm] [--connect ADDRESS:PORT --code CODE]");
            return ExitCode::from(2);
        }
    };
    match &options.remote {
        Some((address, code)) => eprintln!("{} students joining {code} at {address}; start the exam there.", options.students),
        None => eprintln!("{} students, {} s, against a host in this process…", options.students, options.duration.as_secs()),
    }
    let report = run(options).await;
    print!("{report}");
    if report.passed() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options = Options::default();
    let (mut address, mut code) = (None, None);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--students" => options.students = number(&value("--students")?)?,
            "--seconds" => options.duration = Duration::from_secs(number(&value("--seconds")?)? as u64),
            "--no-storm" => options.storm = false,
            "--connect" => address = Some(value("--connect")?),
            "--code" => code = Some(value("--code")?),
            other => return Err(format!("unexpected argument {other}")),
        }
    }
    options.remote = match (address, code) {
        (Some(a), Some(c)) => Some((a, c)),
        (None, None) => None,
        _ => return Err("--connect and --code go together".into()),
    };
    Ok(options)
}

fn number(text: &str) -> Result<usize, String> {
    text.parse::<usize>().ok().filter(|n| *n > 0).ok_or(format!("{text} isn't a positive number"))
}
