//! Rebuilding how an answer was written, for the instructor's replay.
//!
//! The student's editor journals every change as a [`TextChange`]: replace a
//! range of UTF-16 code units (JavaScript string offsets) with new text. When
//! one keystroke changes several places (several cursors), Monaco reports the
//! changes from the end of the document to the start, each against the text
//! as it was before the keystroke, so applying them one after another in the
//! order given is exact. The client keeps that order when it batches them.
//! Offsets are kept in UTF-16 here too, so the steps sent to the instructor's
//! window apply to JavaScript strings as they are.
//!
//! The edits can disagree with the answers the student saved: a client from
//! before written answers recorded edits, or an edit lost between the editor
//! and the journal. Each saved answer is journaled right after the edits that
//! produced it, so it is a checkpoint. Where the rebuilt text differs from it,
//! a [`StepSource::SavedAnswer`] step brings the text in line; an edit that
//! doesn't fit the text is dropped, along with the rest of the edits up to
//! the next saved answer, since they were made to a text we don't have.

use deskcheck_exam_format::{Answer, IntegrityPolicy, Question, QuestionKind};
use deskcheck_integrity::assess;
use deskcheck_protocol::{InsertSource, IntegrityEvent, JournalBody, JournalEntry, TextChange};

use crate::types::{EditReplay, ReplayAway, ReplayStep, StepSource};

/// An insertion at least this long (in UTF-16 code units) that wasn't pasted
/// from inside the exam stands out in the replay. The same threshold the
/// student's editor uses to report a large insertion to the activity log.
const LARGE_INSERTION_CHARS: usize = 80;

/// The replay of one file of a code question (or, with `file` empty, of a
/// written answer), from one student's journal. `None` if the question has no
/// such editable file, or isn't answered by typing.
pub fn build(
    question: &Question,
    file: &str,
    journal: &[JournalEntry],
    policy: &IntegrityPolicy,
) -> Option<EditReplay> {
    let (initial, language) = match &question.kind {
        QuestionKind::Code(c) => {
            let starter = c.files.iter().find(|f| f.name == file && !f.readonly)?;
            (normalize_newlines(&starter.content), Some(c.language.clone()))
        }
        QuestionKind::ShortAnswer(_) | QuestionKind::LongAnswer(_) if file.is_empty() => (String::new(), None),
        _ => return None,
    };

    let id = question.id.as_str();
    let mut text: Vec<u16> = initial.encode_utf16().collect();
    let mut steps: Vec<ReplayStep> = Vec::new();
    let mut edits_recorded = false;
    // False after an edit didn't fit: the edits that follow were made to a
    // text we don't have, until the next saved answer says what it was.
    let mut in_sync = true;
    let mut open_question: Option<&str> = None;
    let mut away = Vec::new();

    for entry in journal {
        match &entry.body {
            JournalBody::Edits { question_id, file: f, changes } if question_id == id && f == file => {
                edits_recorded = true;
                if !in_sync {
                    continue;
                }
                for change in changes {
                    if !apply(&mut text, change) {
                        in_sync = false;
                        break;
                    }
                    steps.push(edit_step(change));
                }
            }
            JournalBody::Answer { question_id, answer } if question_id == id => {
                if let Some(saved) = saved_text(answer, file) {
                    let saved: Vec<u16> = normalize_newlines(saved).encode_utf16().collect();
                    if saved != text {
                        steps.push(catch_up(&text, &saved, entry.at));
                        text = saved;
                    }
                    in_sync = true;
                }
            }
            JournalBody::Navigate { question_id } => open_question = Some(question_id),
            JournalBody::Integrity { event: event @ IntegrityEvent::Absence { duration_ms, .. } }
                if open_question == Some(id) =>
            {
                let judged = assess(event, policy);
                away.push(ReplayAway {
                    at: entry.at,
                    duration_ms: *duration_ms,
                    level: judged.level,
                    summary: judged.summary,
                });
            }
            _ => {}
        }
    }

    // Clocks can step backwards (a time sync mid-exam); the timeline can't.
    let mut latest = 0;
    for step in &mut steps {
        latest = latest.max(step.at);
        step.at = latest;
    }

    Some(EditReplay {
        question_id: question.id.clone(),
        file: file.to_owned(),
        language,
        initial,
        steps,
        edits_recorded,
        away,
    })
}

/// Monaco works with `\n` only (the student's editor sets it), and browsers
/// give text areas' values with `\n`; starter files and answers may have been
/// written with `\r\n`.
fn normalize_newlines(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

fn saved_text<'a>(answer: &'a Answer, file: &str) -> Option<&'a str> {
    match answer {
        Answer::Code { files } => files.iter().find(|f| f.name == file).map(|f| f.content.as_str()),
        Answer::Text { text } if file.is_empty() => Some(text),
        _ => None,
    }
}

/// Apply one change; false if it doesn't fit the text.
fn apply(text: &mut Vec<u16>, change: &TextChange) -> bool {
    let start = change.offset as usize;
    let Some(end) = start.checked_add(change.deleted as usize).filter(|end| *end <= text.len()) else {
        return false;
    };
    text.splice(start..end, change.text.encode_utf16());
    true
}

fn edit_step(change: &TextChange) -> ReplayStep {
    let source = match change.source {
        None => StepSource::Typed,
        Some(InsertSource::InternalPaste) => StepSource::InternalPaste,
        Some(InsertSource::Suggestion) => StepSource::Suggestion,
        Some(InsertSource::Editor) => StepSource::Editor,
    };
    ReplayStep {
        at: change.at,
        offset: change.offset,
        deleted: change.deleted,
        text: change.text.clone(),
        source,
        large: source == StepSource::Typed && change.text.encode_utf16().count() >= LARGE_INSERTION_CHARS,
    }
}

/// The smallest single replacement that turns `from` into `to`: everything
/// between their common start and common end.
fn catch_up(from: &[u16], to: &[u16], at: u64) -> ReplayStep {
    let mut prefix = from.iter().zip(to).take_while(|(a, b)| a == b).count();
    // Never cut a character in two: the replacement has to be valid text.
    if prefix > 0 && is_high_surrogate(to[prefix - 1]) {
        prefix -= 1;
    }
    let room = from.len().min(to.len()) - prefix;
    let mut suffix = from.iter().rev().zip(to.iter().rev()).take(room).take_while(|(a, b)| a == b).count();
    if suffix > 0 && is_low_surrogate(to[to.len() - suffix]) {
        suffix -= 1;
    }
    ReplayStep {
        at,
        offset: prefix as u32,
        deleted: (from.len() - suffix - prefix) as u32,
        text: String::from_utf16_lossy(&to[prefix..to.len() - suffix]),
        source: StepSource::SavedAnswer,
        large: false,
    }
}

fn is_high_surrogate(unit: u16) -> bool {
    (0xD800..0xDC00).contains(&unit)
}

fn is_low_surrogate(unit: u16) -> bool {
    (0xDC00..0xE000).contains(&unit)
}

#[cfg(test)]
mod tests {
    use deskcheck_exam_format::{CodeQuestion, FileContent, LongAnswer, SourceFile};
    use deskcheck_integrity::Level;

    use super::*;

    fn code_question(starter: &str) -> Question {
        Question {
            id: "q".into(),
            title: None,
            prompt: "?".into(),
            points: 1.0,
            pool: None,
            kind: QuestionKind::Code(CodeQuestion {
                language: "cpp".into(),
                files: vec![
                    SourceFile { name: "main.cpp".into(), content: starter.into(), readonly: false },
                    SourceFile { name: "list.h".into(), content: "// given".into(), readonly: true },
                ],
                allow_run: true,
                stdin: None,
                tests: Vec::new(),
                time_limit_ms: 2_000,
                memory_limit_mb: 256,
                editor: None,
            }),
        }
    }

    fn written_question() -> Question {
        Question { kind: QuestionKind::LongAnswer(LongAnswer::default()), ..code_question("") }
    }

    fn change(at: u64, offset: u32, deleted: u32, text: &str) -> TextChange {
        TextChange { at, offset, deleted, text: text.into(), source: None }
    }

    /// A journal, numbered in order.
    fn journal(bodies: Vec<JournalBody>) -> Vec<JournalEntry> {
        bodies
            .into_iter()
            .enumerate()
            .map(|(i, body)| JournalEntry { seq: i as u64 + 1, at: 1_000 * (i as u64 + 1), body })
            .collect()
    }

    fn edits(changes: Vec<TextChange>) -> JournalBody {
        JournalBody::Edits { question_id: "q".into(), file: "main.cpp".into(), changes }
    }

    fn saved_code(content: &str) -> JournalBody {
        JournalBody::Answer {
            question_id: "q".into(),
            answer: Answer::Code { files: vec![FileContent { name: "main.cpp".into(), content: content.into() }] },
        }
    }

    fn saved_text(text: &str) -> JournalBody {
        JournalBody::Answer { question_id: "q".into(), answer: Answer::Text { text: text.into() } }
    }

    fn replay(question: &Question, file: &str, bodies: Vec<JournalBody>) -> EditReplay {
        build(question, file, &journal(bodies), &IntegrityPolicy::default()).expect("a replay")
    }

    /// Plays steps the way the instructor's window does: on UTF-16 strings.
    fn play(replay: &EditReplay, through: usize) -> String {
        let mut text: Vec<u16> = replay.initial.encode_utf16().collect();
        for s in &replay.steps[..through] {
            let start = s.offset as usize;
            text.splice(start..start + s.deleted as usize, s.text.encode_utf16());
        }
        String::from_utf16(&text).expect("valid text after every step")
    }

    fn sources(replay: &EditReplay) -> Vec<StepSource> {
        replay.steps.iter().map(|s| s.source).collect()
    }

    #[test]
    fn typing_is_replayed_from_the_starter_file() {
        let r = replay(
            &code_question("int main() {\n}\n"),
            "main.cpp",
            vec![
                edits(vec![change(10, 13, 0, "\n"), change(11, 14, 0, "  r"), change(12, 17, 0, "eturn 0;")]),
                saved_code("int main() {\n\n  return 0;}\n"),
            ],
        );
        assert_eq!(r.initial, "int main() {\n}\n");
        assert_eq!(r.language.as_deref(), Some("cpp"));
        assert!(r.edits_recorded);
        assert_eq!(sources(&r), [StepSource::Typed; 3], "the saved answer matched, so no catch-up step");
        assert_eq!(play(&r, 0), "int main() {\n}\n");
        assert_eq!(play(&r, 2), "int main() {\n\n  r}\n");
        assert_eq!(play(&r, 3), "int main() {\n\n  return 0;}\n");
    }

    #[test]
    fn changes_from_several_cursors_apply_in_the_order_given() {
        // Typing `x` with cursors at offsets 1 and 3 of "abcd": Monaco reports
        // the later one first, both against the text before the keystroke.
        let r = replay(
            &code_question("abcd"),
            "main.cpp",
            vec![edits(vec![change(5, 3, 0, "x"), change(5, 1, 0, "x")]), saved_code("axbcxd")],
        );
        assert_eq!(play(&r, r.steps.len()), "axbcxd");
        assert!(!sources(&r).contains(&StepSource::SavedAnswer));
    }

    #[test]
    fn offsets_count_utf16_units_like_the_editor() {
        // The emoji is two UTF-16 units, so "!" after it goes at offset 5.
        let r = replay(
            &code_question("// 😀\n"),
            "main.cpp",
            vec![edits(vec![change(5, 5, 0, "!")]), saved_code("// 😀!\n")],
        );
        assert_eq!(play(&r, 1), "// 😀!\n");
        assert!(!sources(&r).contains(&StepSource::SavedAnswer));
    }

    #[test]
    fn windows_newlines_in_the_starter_file_are_normalized_like_the_editor() {
        let r = replay(
            &code_question("a\r\nb\r\n"),
            "main.cpp",
            vec![edits(vec![change(1, 2, 0, "c")]), saved_code("a\ncb\n")],
        );
        assert_eq!(r.initial, "a\nb\n");
        assert_eq!(sources(&r), [StepSource::Typed]);
    }

    #[test]
    fn a_missing_edit_is_bridged_by_the_saved_answer() {
        // The student typed "hello world" but the edit for " world" was lost.
        let r = replay(
            &code_question(""),
            "main.cpp",
            vec![edits(vec![change(1, 0, 0, "hello")]), saved_code("hello world"), edits(vec![change(9, 11, 0, "!")])],
        );
        assert_eq!(sources(&r), [StepSource::Typed, StepSource::SavedAnswer, StepSource::Typed]);
        let bridge = &r.steps[1];
        assert_eq!((bridge.offset, bridge.deleted, bridge.text.as_str()), (5, 0, " world"), "only the difference");
        assert_eq!(play(&r, 3), "hello world!");
    }

    #[test]
    fn edits_that_do_not_fit_are_skipped_until_the_next_saved_answer() {
        let r = replay(
            &code_question("abc"),
            "main.cpp",
            vec![
                edits(vec![change(1, 3, 0, "d")]),
                // Out of range for "abcd": this and the next edit are dropped.
                edits(vec![change(2, 40, 0, "?")]),
                edits(vec![change(3, 0, 0, "z")]),
                saved_code("zabcd?"),
                edits(vec![change(5, 6, 0, "!")]),
            ],
        );
        assert_eq!(sources(&r), [StepSource::Typed, StepSource::SavedAnswer, StepSource::Typed]);
        assert_eq!(play(&r, 2), "zabcd?");
        assert_eq!(play(&r, 3), "zabcd?!");
    }

    #[test]
    fn catching_up_never_splits_a_character() {
        // "😀" and "😃" share their first UTF-16 unit.
        let r = replay(&written_question(), "", vec![saved_text("a😀b"), saved_text("a😃b")]);
        let last = r.steps.last().unwrap();
        assert_eq!((last.offset, last.deleted, last.text.as_str()), (1, 2, "😃"));
        assert_eq!(play(&r, 2), "a😃b");
    }

    #[test]
    fn written_answers_without_edits_replay_their_saved_versions() {
        let r = replay(&written_question(), "", vec![saved_text("A stack is"), saved_text("A stack is LIFO.")]);
        assert!(!r.edits_recorded);
        assert_eq!(r.language, None);
        assert_eq!(sources(&r), [StepSource::SavedAnswer, StepSource::SavedAnswer]);
        assert_eq!(play(&r, 2), "A stack is LIFO.");
    }

    #[test]
    fn large_insertions_stand_out_unless_pasted_from_inside_the_exam() {
        let block = "x".repeat(LARGE_INSERTION_CHARS);
        let pasted = TextChange { source: Some(InsertSource::InternalPaste), ..change(3, 0, 0, &block) };
        let r = replay(
            &code_question(""),
            "main.cpp",
            vec![edits(vec![change(1, 0, 0, "short"), change(2, 0, 0, &block), pasted])],
        );
        let large: Vec<bool> = r.steps.iter().map(|s| s.large).collect();
        assert_eq!(large, [false, true, false]);
        assert_eq!(r.steps[2].source, StepSource::InternalPaste);
    }

    #[test]
    fn only_this_file_and_question_are_replayed() {
        let other_question = JournalBody::Edits {
            question_id: "other".into(),
            file: "main.cpp".into(),
            changes: vec![change(1, 0, 0, "nope")],
        };
        let other_file = JournalBody::Edits {
            question_id: "q".into(),
            file: "util.cpp".into(),
            changes: vec![change(1, 0, 0, "nope")],
        };
        let r = replay(
            &code_question(""),
            "main.cpp",
            vec![other_question, other_file, edits(vec![change(2, 0, 0, "yes")])],
        );
        assert_eq!(play(&r, r.steps.len()), "yes");
        assert!(build(&code_question(""), "list.h", &[], &IntegrityPolicy::default()).is_none(), "read-only file");
        assert!(build(&code_question(""), "missing.cpp", &[], &IntegrityPolicy::default()).is_none());
    }

    #[test]
    fn focus_losses_are_marked_only_while_the_question_was_open() {
        let away = |ms| JournalBody::Integrity {
            event: IntegrityEvent::Absence { duration_ms: ms, apps: Vec::new(), keyboard: true, pointer: true },
        };
        let r = replay(
            &code_question(""),
            "main.cpp",
            vec![
                away(30_000),
                JournalBody::Navigate { question_id: "q".into() },
                away(15_000),
                edits(vec![change(4_000, 0, 0, "x")]),
                JournalBody::Navigate { question_id: "other".into() },
                away(20_000),
            ],
        );
        assert_eq!(r.away.len(), 1);
        assert_eq!(r.away[0].duration_ms, 15_000);
        assert_eq!(r.away[0].at, 3_000);
        assert_eq!(r.away[0].level, Level::Flag);
    }

    #[test]
    fn catching_up_turns_any_text_into_any_other() {
        // Every pair of short strings over an alphabet with characters of one
        // and two UTF-16 units, and a newline.
        let alphabet = ["a", "b", "😀", "😃", "\n"];
        let strings: Vec<String> = (0..=alphabet.len().pow(3))
            .map(|mut n| {
                let mut s = String::new();
                while n > 0 {
                    s.push_str(alphabet[(n - 1) % alphabet.len()]);
                    n = (n - 1) / alphabet.len();
                }
                s
            })
            .collect();
        for from in &strings {
            for to in &strings {
                let mut text: Vec<u16> = from.encode_utf16().collect();
                let step = catch_up(&text, &to.encode_utf16().collect::<Vec<_>>(), 0);
                let start = step.offset as usize;
                text.splice(start..start + step.deleted as usize, step.text.encode_utf16());
                assert_eq!(String::from_utf16(&text).ok().as_ref(), Some(to), "{from:?} -> {to:?}: {step:?}");
            }
        }
    }

    #[test]
    fn step_times_never_go_backwards() {
        let r = replay(&code_question(""), "main.cpp", vec![edits(vec![change(50, 0, 0, "a"), change(40, 1, 0, "b")])]);
        let times: Vec<u64> = r.steps.iter().map(|s| s.at).collect();
        assert_eq!(times, [50, 50]);
    }
}
