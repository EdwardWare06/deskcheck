# Deskcheck

A locked-down exam environment for programming courses. Students take exams in an editor that works like VS Code, on their own laptops, with the rest of the computer locked. Instructors host from their own computer: no server or accounts needed.

> Status: one app for both roles. Students can join live exams and practice; instructors can write exams, preview them, host them, proctor them, grade them and export results. Students can run their code during the exam, and instructors can run answers against the tests while grading; both use Docker on the instructor's computer. On networks that keep devices apart, students join through a relay (`docs/RELAY.md`).

## What's here

| Path | What it is |
|---|---|
| `apps/desktop` | The Deskcheck app (Tauri). On first launch it asks whether you're taking an exam or teaching. |
| `apps/desktop/src/student` | Student mode: join with a code, pre-flight checks, lockdown, the exam, and a practice mode that needs no host. |
| `apps/desktop/src/instructor` | Instructor mode: the exam library and editor (forms, or the raw file), preview as a student, hosting with a live dashboard, per-student details and actions, results and CSV export. Its Rust side is `src-tauri/src/instructor`. |
| `crates/exam-format` | Exam files (`*.deskcheck.toml`): parsing with precise errors, validation, the student view (answers removed, options shuffled per student), and auto-grading. |
| `crates/protocol` | Messages between student and host. TypeScript types are generated from these. |
| `crates/host` | The exam host: a session state machine, a WebSocket server, LAN discovery and SQLite persistence. Embedded in instructor mode; also runnable from a terminal. |
| `crates/integrity` | Decides how much a focus loss or other event matters. Nothing is penalized automatically; this decides what the proctor sees and how prominently. |
| `crates/relay` | The relay for networks where students can't reach the instructor's computer directly: join-code rendezvous over HTTPS, with student and host traffic encrypted end to end (Noise). A standalone server (`deskcheck-relay`) plus the client used by both roles. See `docs/RELAY.md`. |
| `crates/runner` | Compiles a code answer and runs it against the question's tests in Docker: no network, read-only system, no privileges, memory/process/time limits. Images are official multi-arch ones (`languages.toml`). |
| `crates/lockdown` | OS lockdown and monitoring for macOS and Windows, and best-effort monitoring on Linux (X11 records the app switched to and input there; Wayland only focus changes). |
| `packages/exam-ui` | The exam interface (React + Monaco), shared by student mode and the instructor's preview. |
| `packages/ui` | Design tokens and basic components. |

## Requirements

- Rust (stable) and Node 22+ with pnpm (`corepack enable`)
- Windows: WebView2 (included in Windows 11). macOS: Xcode command line tools.

```sh
pnpm install
```

## Trying it

```sh
pnpm dev
```

The first screen asks for a role. Students switch from the settings menu at the top right; instructors from the bottom of the sidebar.

**Practice (student).** Choose **I'm taking an exam**, then **Practice exam**. No host needed.

**Write and host an exam (instructor).** Choose **I'm teaching**. A sample exam is already in the library.

The sidebar has **Home** (what's live, recent exams and sessions, a getting-started checklist), **Exams** and **Sessions**. Exams, previews and past sessions open as tabs, so you can keep writing next week's exam while one is live. Only one exam can be live at a time; its tab is pinned first, and the status bar shows its clock and anyone who needs you. `Ctrl+W` closes a tab, `Ctrl+Tab` cycles, `Ctrl+N` starts a new exam, `Ctrl+B` collapses the sidebar to icons, and `Ctrl+K` opens a command palette for jumping to any exam, session, student or action (`Cmd` on a Mac). **Settings** (`Ctrl+,`) holds the theme, text size (`Ctrl+=`/`Ctrl+-`, which also work for students during an exam), higher contrast, reduced motion, grading preferences, every keyboard shortcut (each can be changed), the Canvas connection and saved extra time.
- **Edit** opens it in forms, with a **Source** tab for the file itself. Everything saves as you type, and problems are shown next to the question they're about.
- **Preview** takes it as a student would, without locking your computer, then shows what your dashboard would have recorded.
- **Host** opens a waiting room with a join code. **Present** shows the code and clock full screen for a projector.
- **Sessions** keeps every hosted session: open one to see results and each student's answers, activity and messages. Once a student is selected, `↑`/`↓` move through the class. **Question stats** shows the score spread and, per question, the average, how many got full or no points, how well it separates stronger from weaker students, and which options were picked. **Host a makeup** gives the same exam, exactly as it was given, to the students who missed it, as a separate session.
- **Export…** saves a CSV, or sends grades to Canvas: pick a course you teach (this term's first) and a new or existing assignment. Students are matched by the ID they joined with (SIS ID, login or email) or failing that by name, and anyone unmatched can be paired by hand. Grades can be hidden until you post them, and your grading comments go along as one Canvas comment per student. Connect Canvas in Settings with a personal access token; it's kept in the Keychain on macOS and Credential Manager on Windows (a private file on Linux).
- **Rosters from Canvas.** When hosting, "Only let students on my roster join" can take the class list from a Canvas course instead of pasted IDs.
- **Extra time** set up in Settings (minutes, or a percentage such as time and a half) is given automatically to those students in every exam you host. Giving a student time during an exam can also save it for future ones.
- **Question pools** give each student a few of several interchangeable questions (`[pools.<name>] pick = N`, and `pool = "<name>"` on each question). The choice is fixed per student, so a reconnect or restart gives the same questions, and results only count the questions a student was given.
- **Replay**, in a student's details, plays back how a code or written answer was typed, at up to 20× speed, with marks where the exam lost focus and where a large block of text appeared at once.
- **Grade answers** (or a question's column in the results) grades one question across the class: written answers and code by hand, with partial credit and comments; automatic grades can be overridden. `↑`/`↓` move between students, `Alt+←`/`Alt+→` between questions, `Alt+N` to the next answer without points, `Alt+F`/`Alt+H`/`Alt+0` give full, half or no points. **Identical answers together** groups matching answers so one grade applies to the whole group (never replacing a grade you gave by hand unless you ask), and **Hide names** shows "Student 1", "Student 2"… for blind grading. Grades are kept in `grades.json` in the session's folder and are included in the CSV. Closing a session submits anyone who hadn't, so every student has results.
- **Run tests**, on a code answer, compiles it and runs the question's tests in Docker, then suggests points by test weight. **Run all tests** does every student's answer to the question in one go, then can grade the ones you haven't graded by hand from their results. It needs Docker Desktop running; each language's image downloads the first time.
- **Run during the exam.** On code questions that allow it, students press Run (or `Ctrl/Cmd+Enter`) and their code compiles and runs on the instructor's computer with their own input, within the question's time and memory limits. Each student has one run at a time, and a small queue keeps a class pressing Run at once from overloading the computer. Hosting downloads the compilers the exam needs in the background, and the host dialog warns if Docker isn't running. Run starts working as soon as Docker does, even mid-exam. Preview as student runs code the same way. When the code doesn't compile or crashes, the errors are underlined in the student's editor and listed under Output, each a link to its line. Like an IDE's build, that only happens when they press Run; the editor never checks code as they type.

Students are told once, in the waiting room, that the computer is monitored during the exam. They aren't shown what was recorded; only the instructor sees the activity log.

To be a student at the same time, run a second copy of the app on another computer on the same network, or use the console host below.

Exams are stored as `*.deskcheck.toml` files in the app's data folder (`%APPDATA%\edu.deskcheck.app\exams` on Windows, `~/Library/Application Support/edu.deskcheck.app/exams` on macOS). Hosted sessions are in `sessions/` next to them. If the app quits during an exam, Home and Sessions offer to resume the session, and students reconnect with the same code. Deleted sessions move to `sessions/.trash`.

**Console host.** For testing without the instructor UI:

```sh
cargo run -p deskcheck-host --example serve            # or: ... --example serve path/to/exam.deskcheck.toml
```

It prints a join code and this computer's addresses. In the host terminal, type `start`, `pause`, `resume`, `end`, `say <message>` or `status`. It keeps its session in `target/dev-session`; restart it with `--resume` to continue one.

Development builds lock the computer during an exam, just like a real one. To work on the exam UI without that, set `DESKCHECK_DEV_NO_LOCK=1`. To run code without Docker while developing, set `DESKCHECK_DEV_LOCAL_RUNNER=1`: it uses the compilers installed on your computer, with no sandbox. Release builds ignore both variables. To try the relay locally, run `cargo run -p deskcheck-relay --features server` and start the app with `DESKCHECK_RELAY_URL=http://localhost:8080`.

To install a release (for instructors trying it out), see [docs/INSTALL.md](docs/INSTALL.md).

To build installers and publish a release, see [docs/RELEASING.md](docs/RELEASING.md). Releases include Linux `.deb` and `.AppImage` builds, and installed copies update themselves from GitHub Releases (never during an exam); the signing setup is in the same file.

## Checks

```sh
cargo test --workspace     # Rust tests, including real-socket host/client tests
pnpm typecheck
pnpm format:check          # Prettier; `pnpm format` rewrites
pnpm bindings              # regenerate TS types after changing Rust types in the protocol
pnpm -r test               # frontend unit tests (Vitest)
```

**Load test.** Simulated students against one host: they join, autosave every second, all drop and resume at once halfway through, then submit, and the host's records are checked against what they sent. A small version runs with `cargo test`.

```sh
cargo run --release -p deskcheck-loadtest -- --students 150 --seconds 30
cargo run --release -p deskcheck-loadtest -- --connect 10.0.0.5:47820 --code K7M4QX   # a real instructor's computer
```

On a Windows laptop, 150 students saving every second (4,500 saves) got every save acknowledged at a median of 0.6 ms (p99 11 ms), and everyone was back within about 30 ms of the mass disconnect.

## How a live exam works

1. The instructor's computer hosts the session. Students find it by join code, either through mDNS on the local network or by typing the instructor's address. Where that doesn't work, both sides meet at a relay over HTTPS, and the student's traffic is encrypted end to end so the relay sees only ciphertext.
2. Everything a student does is written to a journal on their own disk, and that journal is what gets sent to the host. The host acknowledges each entry. If the connection, the student's app or the instructor's app goes away, nothing is lost: the student keeps working, and the journal resyncs when both sides are back.
3. The host's clock decides when time is up. A student can be given extra time, the whole class can be paused, and a proctor hold stops one student's clock.
4. When a student submits, they get a receipt with a SHA-256 fingerprint of their answers. The instructor sees the same fingerprint.
