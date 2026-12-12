//! Runs real programs with the local backend, for the toolchains this computer
//! has. A test is skipped (with a note) when its toolchain is missing.

use std::process::Command;

use deskcheck_exam_format::{CodeQuestion, FileContent, OutputCompare, SourceFile, TestCase};
use deskcheck_runner::process::Exit;
use deskcheck_runner::{Local, RunOnce, TestStatus, run_once, run_tests};

fn has(program: &str, arg: &str) -> bool {
    let ok = Command::new(program).arg(arg).output().is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("skipping: {program} isn't installed");
    }
    ok
}

fn test(name: &str, stdin: &str, expected: &str, weight: f64) -> TestCase {
    TestCase {
        name: name.into(),
        stdin: stdin.into(),
        expected: expected.into(),
        hidden: false,
        weight,
        compare: OutputCompare::Lines,
    }
}

fn question(language: &str, main: &str, tests: Vec<TestCase>) -> CodeQuestion {
    CodeQuestion {
        language: language.into(),
        files: vec![SourceFile { name: main.into(), content: String::new(), readonly: false }],
        allow_run: false,
        stdin: None,
        tests,
        // Generous: a cold interpreter on a CI machine can take seconds to start.
        time_limit_ms: 30_000,
        memory_limit_mb: 256,
        editor: None,
    }
}

fn file(name: &str, content: &str) -> Vec<FileContent> {
    vec![FileContent { name: name.into(), content: content.into() }]
}

#[test]
fn python_passes_fails_and_times_out() {
    if !has(if cfg!(windows) { "python" } else { "python3" }, "--version") {
        return;
    }
    let mut q = question(
        "python",
        "main.py",
        vec![test("sum", "1 2 3\n", "6\n", 2.0), test("empty", "\n", "0\n", 1.0), test("big", "5 5\n", "11\n", 1.0)],
    );
    let code = "print(sum(int(x) for x in input().split()))\n";
    let dir = tempfile::tempdir().unwrap();
    let report = run_tests(&Local, dir.path(), &q, 8.0, &file("main.py", code)).unwrap();
    let statuses: Vec<_> = report.tests.iter().map(|t| t.status).collect();
    assert_eq!(statuses, [TestStatus::Passed, TestStatus::Passed, TestStatus::WrongOutput]);
    assert_eq!(report.suggested_points, 6.0);

    q.time_limit_ms = 300;
    q.tests.truncate(1);
    let dir = tempfile::tempdir().unwrap();
    let report = run_tests(&Local, dir.path(), &q, 8.0, &file("main.py", "while True: pass\n")).unwrap();
    assert_eq!(report.tests[0].status, TestStatus::TimedOut);

    let dir = tempfile::tempdir().unwrap();
    let report = run_tests(&Local, dir.path(), &q, 8.0, &file("main.py", "raise SystemExit(2)\n")).unwrap();
    assert_eq!(report.tests[0].status, TestStatus::Crashed);
}

#[test]
fn java_compiles_once_and_reports_compile_errors() {
    if !has("javac", "-version") {
        return;
    }
    let q = question("java", "Main.java", vec![test("echo", "hello\n", "HELLO\n", 1.0)]);
    let good = "import java.util.Scanner;\npublic class Main { public static void main(String[] a) { System.out.println(new Scanner(System.in).nextLine().toUpperCase()); } }\n";
    let dir = tempfile::tempdir().unwrap();
    let report = run_tests(&Local, dir.path(), &q, 4.0, &file("Main.java", good)).unwrap();
    assert_eq!(report.compile_error, None);
    assert_eq!(report.tests[0].status, TestStatus::Passed, "{:?}", report.tests[0]);
    assert_eq!(report.suggested_points, 4.0);

    let dir = tempfile::tempdir().unwrap();
    let report = run_tests(&Local, dir.path(), &q, 4.0, &file("Main.java", "public class Main { oops }")).unwrap();
    assert!(report.compile_error.as_deref().is_some_and(|e| e.contains("Main.java")), "{report:?}");
    assert!(report.tests.is_empty());
    assert_eq!(report.suggested_points, 0.0);
}

#[test]
fn run_once_uses_the_students_input() {
    if !has(if cfg!(windows) { "python" } else { "python3" }, "--version") {
        return;
    }
    let q = question("python", "main.py", vec![]);
    let dir = tempfile::tempdir().unwrap();
    let out = run_once(&Local, dir.path(), &q, &file("main.py", "print(input()[::-1])\n"), "abc\n").unwrap();
    let RunOnce::Ran(f) = out else { panic!("{out:?}") };
    assert_eq!(f.exit, Exit::Code(0));
    assert_eq!(f.stdout.trim(), "cba");
}
