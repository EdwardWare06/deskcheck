//! Automatic grading of objective questions, and output comparison for code
//! tests. Pure functions: the same input always grades the same way, which is
//! what lets the instructor re-grade everyone after fixing an answer key.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::model::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
#[ts(export)]
pub enum GradeOutcome {
    /// Graded automatically.
    Graded { points: f64, max_points: f64, detail: String },
    /// Needs a person (essays, short answers with no answer key).
    Manual,
    /// A code question with tests; graded by running them.
    NeedsRunner,
}

/// How a question's points are decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradingMethod {
    /// From the answer key, as soon as the student submits.
    Automatic,
    /// By running the student's code against the question's tests.
    Runner,
    /// By the instructor.
    Manual,
}

pub fn grading_method(question: &Question) -> GradingMethod {
    match &question.kind {
        QuestionKind::LongAnswer(_) => GradingMethod::Manual,
        QuestionKind::ShortAnswer(sa) if sa.accept.is_empty() => GradingMethod::Manual,
        QuestionKind::Code(c) if c.tests.is_empty() => GradingMethod::Manual,
        QuestionKind::Code(_) => GradingMethod::Runner,
        QuestionKind::MultipleChoice(_) | QuestionKind::TrueFalse(_) | QuestionKind::ShortAnswer(_) => {
            GradingMethod::Automatic
        }
    }
}

pub fn auto_grade(question: &Question, answer: Option<&Answer>) -> GradeOutcome {
    let max = question.points;
    let graded = |fraction: f64, detail: String| GradeOutcome::Graded {
        points: round2(max * fraction.clamp(0.0, 1.0)),
        max_points: max,
        detail,
    };

    match grading_method(question) {
        GradingMethod::Manual => return GradeOutcome::Manual,
        // An empty submission scores nothing without running anything.
        GradingMethod::Runner if answer.is_some() => return GradeOutcome::NeedsRunner,
        _ => {}
    }

    match (&question.kind, answer) {
        (_, None) => graded(0.0, "No answer".into()),

        (QuestionKind::MultipleChoice(mc), Some(Answer::Choice { selected })) => {
            let (fraction, detail) = grade_choice(mc, selected);
            graded(fraction, detail)
        }
        (QuestionKind::TrueFalse(tf), Some(Answer::Boolean { value })) => {
            if *value == tf.answer {
                graded(1.0, "Correct".into())
            } else {
                graded(0.0, "Incorrect".into())
            }
        }
        (QuestionKind::ShortAnswer(sa), Some(Answer::Text { text })) => {
            if text.trim().is_empty() {
                graded(0.0, "No answer".into())
            } else if short_answer_matches(sa, text) {
                graded(1.0, "Matches an accepted answer".into())
            } else {
                graded(0.0, "Does not match an accepted answer".into())
            }
        }
        (_, Some(_)) => graded(0.0, "Answer has the wrong type for this question".into()),
    }
}

fn grade_choice(mc: &MultipleChoice, selected: &[String]) -> (f64, String) {
    let correct: Vec<&str> = mc.options.iter().filter(|o| o.correct).map(|o| o.id.as_str()).collect();
    let picked_right = selected.iter().filter(|s| correct.contains(&s.as_str())).count();
    let picked_wrong = selected.len() - picked_right;

    if selected.is_empty() {
        return (0.0, "No answer".into());
    }
    let exact = picked_wrong == 0 && picked_right == correct.len();
    if exact {
        return (1.0, "Correct".into());
    }
    match (mc.multiple, mc.scoring) {
        (true, ChoiceScoring::Partial) => {
            let net = picked_right as f64 - picked_wrong as f64;
            let fraction = (net / correct.len() as f64).max(0.0);
            (fraction, format!("{picked_right} of {} correct choices, {picked_wrong} incorrect", correct.len()))
        }
        _ => (0.0, "Incorrect".into()),
    }
}

/// Collapse runs of whitespace and trim.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn short_answer_matches(sa: &ShortAnswer, text: &str) -> bool {
    let given = normalize_ws(text);
    sa.accept.iter().any(|m| match m {
        Matcher::Exact { value } => {
            let want = normalize_ws(value);
            if sa.case_sensitive { given == want } else { given.to_lowercase() == want.to_lowercase() }
        }
        Matcher::Regex { pattern } => {
            let flags = if sa.case_sensitive { "" } else { "(?i)" };
            regex::Regex::new(&format!("{flags}^(?:{pattern})$")).is_ok_and(|re| re.is_match(&given))
        }
        Matcher::Numeric { value, tolerance } => {
            given.parse::<f64>().is_ok_and(|n| n.is_finite() && (n - value).abs() <= *tolerance + f64::EPSILON)
        }
    })
}

/// Whether a program's output matches the expected output for a test.
pub fn outputs_match(compare: OutputCompare, expected: &str, actual: &str) -> bool {
    match compare {
        OutputCompare::Exact => expected == actual,
        OutputCompare::Tokens => expected.split_whitespace().eq(actual.split_whitespace()),
        OutputCompare::Lines => {
            let lines = |s: &str| {
                let mut v: Vec<String> =
                    s.replace("\r\n", "\n").lines().map(|l| l.trim_end().to_owned()).collect();
                while v.last().is_some_and(|l| l.is_empty()) {
                    v.pop();
                }
                v
            };
            lines(expected) == lines(actual)
        }
    }
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mc(multiple: bool, scoring: ChoiceScoring, correct: &[&str]) -> Question {
        let options = ["a", "b", "c", "d"]
            .iter()
            .map(|id| ChoiceOption { id: id.to_string(), text: id.to_uppercase(), correct: correct.contains(id) })
            .collect();
        Question {
            id: "q".into(),
            title: None,
            prompt: "?".into(),
            points: 4.0,
            pool: None,
            kind: QuestionKind::MultipleChoice(MultipleChoice { options, multiple, shuffle: false, scoring }),
        }
    }

    fn choice(ids: &[&str]) -> Answer {
        Answer::Choice { selected: ids.iter().map(|s| s.to_string()).collect() }
    }

    fn points(o: GradeOutcome) -> f64 {
        match o {
            GradeOutcome::Graded { points, .. } => points,
            other => panic!("expected a grade, got {other:?}"),
        }
    }

    #[test]
    fn grading_methods() {
        assert_eq!(grading_method(&mc(false, ChoiceScoring::AllOrNothing, &["a"])), GradingMethod::Automatic);
        let mut q = mc(false, ChoiceScoring::AllOrNothing, &["a"]);
        q.kind = QuestionKind::LongAnswer(LongAnswer { min_words: None, max_words: None });
        assert_eq!(grading_method(&q), GradingMethod::Manual);
        assert_eq!(auto_grade(&q, None), GradeOutcome::Manual);
        q.kind = QuestionKind::ShortAnswer(short(vec![], false));
        assert_eq!(grading_method(&q), GradingMethod::Manual);
    }

    #[test]
    fn single_choice() {
        let q = mc(false, ChoiceScoring::AllOrNothing, &["b"]);
        assert_eq!(points(auto_grade(&q, Some(&choice(&["b"])))), 4.0);
        assert_eq!(points(auto_grade(&q, Some(&choice(&["a"])))), 0.0);
        assert_eq!(points(auto_grade(&q, None)), 0.0);
    }

    #[test]
    fn multi_all_or_nothing() {
        let q = mc(true, ChoiceScoring::AllOrNothing, &["a", "c"]);
        assert_eq!(points(auto_grade(&q, Some(&choice(&["c", "a"])))), 4.0);
        assert_eq!(points(auto_grade(&q, Some(&choice(&["a"])))), 0.0);
    }

    #[test]
    fn multi_partial_penalizes_wrong_picks() {
        let q = mc(true, ChoiceScoring::Partial, &["a", "c"]);
        assert_eq!(points(auto_grade(&q, Some(&choice(&["a"])))), 2.0);
        assert_eq!(points(auto_grade(&q, Some(&choice(&["a", "b"])))), 0.0);
        assert_eq!(points(auto_grade(&q, Some(&choice(&["a", "b", "d"])))), 0.0, "floored at zero");
        // Selecting everything must not earn full credit.
        assert_eq!(points(auto_grade(&q, Some(&choice(&["a", "b", "c", "d"])))), 0.0);
    }

    fn short(accept: Vec<Matcher>, case_sensitive: bool) -> ShortAnswer {
        ShortAnswer { accept, case_sensitive }
    }

    #[test]
    fn short_answer_exact_ignores_case_and_spacing() {
        let sa = short(vec![Matcher::Exact { value: "linked list".into() }], false);
        assert!(short_answer_matches(&sa, "  Linked   List "));
        assert!(!short_answer_matches(&sa, "linkedlist"));
        let cs = short(vec![Matcher::Exact { value: "Foo".into() }], true);
        assert!(!short_answer_matches(&cs, "foo"));
    }

    #[test]
    fn short_answer_regex_is_anchored() {
        let sa = short(vec![Matcher::Regex { pattern: r"o\(n\s*log\s*n\)".into() }], false);
        assert!(short_answer_matches(&sa, "O(n log n)"));
        assert!(short_answer_matches(&sa, "O(nlogn)"));
        assert!(!short_answer_matches(&sa, "not O(n log n) at all"));
    }

    #[test]
    fn short_answer_numeric() {
        let sa = short(vec![Matcher::Numeric { value: 2.75, tolerance: 0.01 }], false);
        assert!(short_answer_matches(&sa, "2.751"));
        assert!(short_answer_matches(&sa, " 2.76 "));
        assert!(!short_answer_matches(&sa, "2.8"));
        assert!(!short_answer_matches(&sa, "two point seven five"));
    }

    #[test]
    fn output_comparison_modes() {
        assert!(outputs_match(OutputCompare::Lines, "6\n", "6"));
        assert!(outputs_match(OutputCompare::Lines, "a\nb\n", "a  \r\nb\n\n\n"));
        assert!(!outputs_match(OutputCompare::Lines, "a\nb", "a\n\nb"));
        assert!(outputs_match(OutputCompare::Tokens, "1 2 3", "1\n2\t3\n"));
        assert!(!outputs_match(OutputCompare::Exact, "6\n", "6"));
    }
}
