//! A console exam host, for development and demos before the instructor app.
//!
//!     cargo run -p deskcheck-host --example serve [exam.deskcheck.toml]
//!
//! Then type `start`, `pause`, `resume`, `end`, `status`, `say <text>`, or
//! `quit`. The session is kept in `target/dev-session`; run with `--resume` to
//! reopen it after quitting.

use std::io::BufRead;

use deskcheck_exam_format::{SAMPLE_EXAM, parse_exam};
use deskcheck_host::{Command, HostConfig, HostEvent, StudentStatus};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_env_filter("info").init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let resume = args.iter().any(|a| a == "--resume");
    let path = args.iter().find(|a| !a.starts_with("--"));

    let exam = if resume {
        None
    } else {
        let source = match path {
            Some(p) => std::fs::read_to_string(p).expect("read the exam file"),
            None => SAMPLE_EXAM.to_owned(),
        };
        match parse_exam(&source) {
            Ok(parsed) => Some(parsed.exam),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    };

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/dev-session");
    if !resume {
        let _ = std::fs::remove_dir_all(&dir);
    }
    let host = deskcheck_host::start(HostConfig {
        session_dir: dir,
        exam,
        instructor: "Instructor".into(),
        port: deskcheck_host::DEFAULT_PORT,
        advertise: true,
        roster: None,
        accommodations: None,
        runner: None,
        relay: None,
    })
    .await
    .expect("start hosting");

    let snapshot = host.snapshot().await.unwrap();
    let code = host.join_code();
    println!();
    println!("  {}  ·  join code {}-{}", snapshot.exam_title, &code[..3], &code[3..]);
    let addresses: Vec<String> = snapshot.lan_addresses.iter().map(|a| format!("{a}:{}", host.port())).collect();
    println!("  address {}", addresses.join(", "));
    println!("  commands: start, pause, resume, end, status, say <text>, quit");
    println!();

    let mut events = host.subscribe();
    tokio::spawn(async move {
        while let Ok(event) = events.recv().await {
            match event {
                HostEvent::Student { student } => {
                    println!("  · {} ({}): {:?}, {} answered", student.name, student.student_id, student.status, student.answered);
                    if student.rejoin_requested {
                        println!("    wants to rejoin from another computer: `allow {}`", student.key);
                    }
                }
                HostEvent::Timeline { student_key, entry } => {
                    println!("  ! [{student_key}] {:?}: {}", entry.level, entry.summary);
                }
                HostEvent::StudentMessage { student_key, message } => {
                    println!("  ? [{student_key}] {}", message.text);
                }
                HostEvent::Session { .. } => {}
            }
        }
    });

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });

    while let Some(line) = rx.recv().await {
        let line = line.trim();
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let cmd = match word {
            "start" => Command::Start,
            "pause" => Command::Pause,
            "resume" => Command::Resume,
            "end" => Command::End,
            "say" => Command::Announce { text: rest.into() },
            "allow" => Command::AllowRejoin { key: rest.into() },
            "release" => Command::ReleaseHold { key: rest.into() },
            "status" => {
                let s = host.snapshot().await.unwrap();
                println!("  {:?}, {} remaining", s.phase, s.remaining_ms.map_or("-".into(), |ms| format!("{} s", ms / 1000)));
                for st in &s.students {
                    let done = if st.status == StudentStatus::Submitted { " ✓" } else { "" };
                    println!("  {:<24} {:<10} {:?} {}/{}{done}", st.name, st.student_id, st.status, st.answered, s.questions.len());
                }
                continue;
            }
            "quit" | "exit" => break,
            "" => continue,
            other => {
                println!("  unknown command `{other}`");
                continue;
            }
        };
        match host.command(cmd).await {
            Ok(Ok(())) => println!("  ok"),
            Ok(Err(e)) => println!("  {e}"),
            Err(e) => println!("  {e}"),
        }
    }
    host.shutdown();
}
