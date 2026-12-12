use deskcheck_exam_format::*;

fn parse_ok(src: &str) -> ParsedExam {
    match parse_exam(src) {
        Ok(p) => p,
        Err(ExamFileError::Invalid(diags)) => {
            panic!("invalid exam:\n{}", diags.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n"))
        }
        Err(e) => panic!("{e}"),
    }
}

fn errors(src: &str) -> Vec<String> {
    match parse_exam(src) {
        Err(ExamFileError::Invalid(diags)) => diags.iter().map(|d| d.to_string()).collect(),
        Err(e) => vec![e.to_string()],
        Ok(_) => panic!("expected the exam to be rejected"),
    }
}

const HEADER: &str = "title = \"T\"\nduration_minutes = 10\n";

#[test]
fn sample_exam_parses_without_warnings() {
    let parsed = parse_ok(SAMPLE_EXAM);
    assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
    let exam = parsed.exam;
    assert_eq!(exam.questions.len(), 7);
    assert_eq!(exam.total_points(), 25.0);

    let QuestionKind::MultipleChoice(mc) = &exam.question("complexity").unwrap().kind else { panic!() };
    let ids: Vec<_> = mc.options.iter().map(|o| o.id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "c", "d"], "option ids are assigned by position");
    assert!(mc.options[1].correct);

    let QuestionKind::Code(code) = &exam.question("reverse-linked-list").unwrap().kind else { panic!() };
    assert_eq!(code.files.len(), 2);
    assert!(code.files[1].readonly);
    assert_eq!(code.tests.iter().filter(|t| t.hidden).count(), 2);
}

#[test]
fn round_trips_through_toml() {
    let original = parse_ok(SAMPLE_EXAM).exam;
    let written = to_toml(&original);
    let reparsed = parse_ok(&written).exam;
    assert_eq!(original, reparsed, "written file:\n{written}");
}

#[test]
fn round_trips_through_json() {
    let original = parse_ok(SAMPLE_EXAM).exam;
    let json = serde_json::to_string(&original).unwrap();
    let back: Exam = serde_json::from_str(&json).unwrap();
    assert_eq!(original, back);
}

#[test]
fn misspelled_key_is_an_error_naming_the_question() {
    let src = format!(
        "{HEADER}[[questions]]\nid = \"q\"\ntype = \"multiple_choice\"\nprompt = \"?\"\noptoins = []\n"
    );
    let errs = errors(&src);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(errs[0].contains("questions[0] (\"q\")"), "{}", errs[0]);
    assert!(errs[0].contains("optoins"), "{}", errs[0]);
}

#[test]
fn unknown_question_type_lists_valid_types() {
    let src = format!("{HEADER}[[questions]]\ntype = \"essay\"\nprompt = \"?\"\n");
    let errs = errors(&src);
    assert!(errs[0].contains("unknown question type `essay`"), "{}", errs[0]);
    assert!(errs[0].contains("long_answer"));
}

#[test]
fn reports_every_problem_at_once() {
    let src = format!(
        "{HEADER}\
[[questions]]
id = \"a\"
type = \"multiple_choice\"
prompt = \"?\"
options = [{{ text = \"x\" }}, {{ text = \"y\" }}]

[[questions]]
id = \"a\"
type = \"code\"
language = \"cobol\"
prompt = \"?\"
"
    );
    let errs = errors(&src).join("\n");
    assert!(errs.contains("no option is marked"), "{errs}");
    assert!(errs.contains("already uses the id `a`"), "{errs}");
    assert!(errs.contains("unknown language `cobol`"), "{errs}");
}

#[test]
fn single_select_with_two_correct_answers_is_rejected() {
    let src = format!(
        "{HEADER}[[questions]]\ntype = \"multiple_choice\"\nprompt = \"?\"\n\
         options = [{{ text = \"x\", correct = true }}, {{ text = \"y\", correct = true }}]\n"
    );
    assert!(errors(&src)[0].contains("set `multiple = true`"));
}

#[test]
fn unsafe_file_names_are_rejected() {
    let src = format!(
        "{HEADER}[[questions]]\ntype = \"code\"\nlanguage = \"python\"\nprompt = \"?\"\n\
         [[questions.files]]\nname = \"../../etc/passwd\"\n"
    );
    assert!(errors(&src).join("\n").contains("must be a plain name"));
}

#[test]
fn code_question_without_files_gets_language_main_file() {
    let src = format!("{HEADER}[[questions]]\ntype = \"code\"\nlanguage = \"java\"\nprompt = \"?\"\n");
    let parsed = parse_ok(&src);
    let QuestionKind::Code(c) = &parsed.exam.questions[0].kind else { panic!() };
    assert_eq!(c.files[0].name, "Main.java");
    assert!(parsed.warnings.iter().any(|w| w.message.contains("graded by hand")));
}

#[test]
fn per_question_editor_override_merges_with_exam_settings() {
    let src = format!(
        "{HEADER}[settings.editor]\nword_suggestions = true\n\
         [[questions]]\ntype = \"code\"\nlanguage = \"c\"\nprompt = \"?\"\n\
         editor = {{ auto_close_brackets = false }}\n"
    );
    let exam = parse_ok(&src).exam;
    let QuestionKind::Code(c) = &exam.questions[0].kind else { panic!() };
    let e = c.editor.expect("override present");
    assert!(!e.auto_close_brackets, "overridden");
    assert!(e.word_suggestions, "inherited from the exam");

    // And it survives a write/read cycle as a minimal override.
    let written = to_toml(&exam);
    assert_eq!(parse_ok(&written).exam, exam, "{written}");
}

#[test]
fn newer_format_version_is_refused() {
    let src = format!("format_version = 99\n{HEADER}");
    assert!(matches!(parse_exam(&src), Err(ExamFileError::UnsupportedVersion { found: 99, .. })));
}

#[test]
fn student_view_hides_answers_and_hidden_tests() {
    let exam = parse_ok(SAMPLE_EXAM).exam;
    let view = student_view(&exam, 1234);
    let json = serde_json::to_string(&view).unwrap();

    assert!(!json.contains("\"correct\""), "option correctness leaked");
    assert!(!json.contains("\"answer\""), "true/false answer leaked");
    assert!(!json.contains("accept"), "short-answer key leaked");
    assert!(!json.contains("4000000000"), "hidden test leaked");
    assert!(!json.contains("Negative numbers"), "hidden test name leaked");
    assert!(json.contains("4 5 6"), "visible example should be present");
}

#[test]
fn student_view_shuffle_is_stable_per_seed() {
    let exam = parse_ok(SAMPLE_EXAM).exam;
    let options = |seed| {
        let view = student_view(&exam, seed);
        let StudentQuestionKind::MultipleChoice { options, .. } = &view.questions[0].kind else { panic!() };
        options.iter().map(|o| o.id.clone()).collect::<Vec<_>>()
    };
    assert_eq!(options(1), options(1));
    let distinct: std::collections::HashSet<_> = (0..12).map(options).collect();
    assert!(distinct.len() > 1, "shuffle = true should vary between students");
}

#[test]
fn half_written_exams_still_open_for_editing() {
    let src = r#"
title = "Draft"
duration_minutes = 30

[[questions]]
id = "q1"
type = "multiple_choice"
prompt = "Pick one"
options = [{ text = "A" }, { text = "B" }]
"#;
    assert!(matches!(parse_exam(src), Err(ExamFileError::Invalid(_))));
    let draft = parse_exam_for_editing(src).unwrap();
    assert!(draft.complete);
    assert_eq!(draft.exam.questions.len(), 1);
    assert!(draft.diagnostics.iter().any(|d| d.severity == Severity::Error));
}

#[test]
fn a_question_that_cannot_be_read_marks_the_draft_incomplete() {
    let src = r#"
title = "Draft"
duration_minutes = 30

[[questions]]
id = "q1"
type = "essay_question"
prompt = "?"
"#;
    let draft = parse_exam_for_editing(src).unwrap();
    assert!(!draft.complete, "saving this exam would drop the unreadable question");
    assert!(draft.exam.questions.is_empty());
}

// ---------------------------------------------------------------------------
// Question pools
// ---------------------------------------------------------------------------

/// Two ordinary questions around a pool of three, of which students get two.
const POOLED: &str = r#"
title = "Pooled"
duration_minutes = 30

[pools.tracing]
pick = 2

[[questions]]
id = "intro"
type = "true_false"
points = 1
prompt = "Warm-up"
answer = true

[[questions]]
id = "trace-a"
type = "short_answer"
pool = "tracing"
points = 3
prompt = "Trace A"
accept = ["1"]

[[questions]]
id = "trace-b"
type = "short_answer"
pool = "tracing"
points = 3
prompt = "Trace B"
accept = ["2"]

[[questions]]
id = "trace-c"
type = "short_answer"
pool = "tracing"
points = 3
prompt = "Trace C"
accept = ["3"]

[[questions]]
id = "outro"
type = "true_false"
points = 1
prompt = "Last one"
answer = false
"#;

fn warnings(src: &str) -> Vec<String> {
    parse_ok(src).warnings.iter().map(|d| d.to_string()).collect()
}

#[test]
fn pools_parse_and_round_trip() {
    let exam = parse_ok(POOLED).exam;
    assert_eq!(exam.pools, [QuestionPool { id: "tracing".into(), pick: 2 }]);
    assert_eq!(exam.question("trace-b").unwrap().pool.as_deref(), Some("tracing"));
    assert_eq!(exam.question("intro").unwrap().pool, None);
    assert_eq!(exam.questions_per_student(), 4);
    assert_eq!(exam.total_points(), 8.0);

    let written = to_toml(&exam);
    assert!(written.contains("[pools.tracing]"), "{written}");
    assert_eq!(parse_ok(&written).exam, exam, "{written}");

    let json = serde_json::to_string(&exam).unwrap();
    assert_eq!(serde_json::from_str::<Exam>(&json).unwrap(), exam);
}

#[test]
fn exams_without_pools_are_written_without_them() {
    let written = to_toml(&parse_ok(SAMPLE_EXAM).exam);
    assert!(!written.contains("pool"), "{written}");
}

#[test]
fn exams_stored_before_pools_existed_still_deserialize() {
    // Sessions keep their exam as JSON; ones hosted by older versions have no pool fields.
    let mut json: serde_json::Value = serde_json::to_value(parse_ok(SAMPLE_EXAM).exam).unwrap();
    json.as_object_mut().unwrap().remove("pools");
    let exam: Exam = serde_json::from_value(json).unwrap();
    assert!(exam.pools.is_empty());
    assert_eq!(exam.total_points(), 25.0);
}

#[test]
fn student_view_leaves_out_unpicked_questions() {
    let exam = parse_ok(POOLED).exam;
    for seed in 0..20 {
        let view = student_view(&exam, seed);
        let ids: Vec<&str> = view.questions.iter().map(|q| q.id.as_str()).collect();
        assert_eq!(ids.len(), 4, "{ids:?}");
        assert_eq!(ids.iter().filter(|id| id.starts_with("trace-")).count(), 2, "{ids:?}");
        assert_eq!(view.total_points, 8.0);
        assert_eq!(view, student_view(&exam, seed), "the same seed gives the same exam");

        let json = serde_json::to_string(&view).unwrap();
        let unpicked = exam.questions.iter().find(|q| !ids.contains(&q.id.as_str())).unwrap();
        assert!(!json.contains(&unpicked.prompt), "an unpicked question was sent: {}", unpicked.id);
    }
}

#[test]
fn student_view_is_unchanged_for_exams_without_pools() {
    // A session hosted before pools existed must give a resumed student the same exam.
    let exam = parse_ok(SAMPLE_EXAM).exam;
    let view = student_view(&exam, 77);
    assert_eq!(view.questions.len(), exam.questions.len());
    assert_eq!(view.total_points, exam.total_points());
}

#[test]
fn a_pool_that_picks_more_than_it_has_is_rejected() {
    let errs = errors(&POOLED.replace("pick = 2", "pick = 4")).join("\n");
    assert!(errs.contains("pools.tracing: picks 4 questions, but the pool has only 3"), "{errs}");
}

#[test]
fn a_pool_that_picks_nothing_is_rejected() {
    let errs = errors(&POOLED.replace("pick = 2", "pick = 0")).join("\n");
    assert!(errs.contains("pools.tracing: pick must be at least 1"), "{errs}");
}

#[test]
fn an_undefined_pool_is_rejected_at_the_question() {
    let typo = POOLED.replace("pool = \"tracing\"\npoints = 3\nprompt = \"Trace C\"", "pool = \"tracng\"\npoints = 3\nprompt = \"Trace C\"");
    let errs = errors(&typo).join("\n");
    assert!(errs.contains("questions[3] (\"trace-c\"): pool `tracng` is not defined"), "{errs}");
}

#[test]
fn an_empty_pool_is_rejected() {
    let src = format!("{HEADER}[pools.unused]\npick = 1\n[[questions]]\ntype = \"true_false\"\nprompt = \"?\"\nanswer = true\n");
    let errs = errors(&src).join("\n");
    assert!(errs.contains("pools.unused: no question is in this pool"), "{errs}");
}

#[test]
fn a_misspelled_pool_key_is_an_error() {
    let err = parse_exam(&POOLED.replace("pick = 2", "pikc = 2")).unwrap_err().to_string();
    assert!(err.contains("pikc"), "{err}");
}

#[test]
fn unequal_points_in_a_pool_are_a_warning() {
    let src = POOLED.replacen("points = 3\nprompt = \"Trace B\"", "points = 5\nprompt = \"Trace B\"", 1);
    let warns = warnings(&src).join("\n");
    assert!(warns.contains("pools.tracing: the questions in this pool are worth different points (3, 5)"), "{warns}");
    assert!(warnings(POOLED).is_empty());
}
