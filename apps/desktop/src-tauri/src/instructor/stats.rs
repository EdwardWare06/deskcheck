//! How a class did, per question: for the instructor to spot questions that
//! were too hard, confusing, or keyed wrong.

use std::collections::HashMap;

use deskcheck_exam_format::{Answer, Exam, QuestionKind};
use deskcheck_host::{StudentDetail, StudentStatus};
use serde::Serialize;
use tauri::{AppHandle, Runtime, State};
use ts_rs::TS;

use super::grading::GradeBook;
use super::hosting::{Hosting, ResultsTable, load_session, results_table};

/// Below this many graded students, a discrimination figure is noise.
const MIN_FOR_DISCRIMINATION: usize = 5;
/// How many distinct short answers to list.
const TOP_ANSWERS: usize = 6;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ExamStats {
    /// Students counted: everyone who joined and wasn't removed.
    pub students: u32,
    /// Students with every answer graded; the score summary is theirs.
    pub fully_graded: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub scores: Option<ScoreSummary>,
    /// Ten bins of the score as a percentage: 0–10%, 10–20%, … 90–100%.
    pub histogram: Vec<u32>,
    pub questions: Vec<QuestionStats>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ScoreSummary {
    /// Percentages of what each student's exam was worth.
    pub mean: f64,
    pub median: f64,
    pub min: f64,
    pub max: f64,
    pub std_dev: f64,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct QuestionStats {
    pub question_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// The question type, as in the exam file ("multiple_choice", …).
    pub kind: String,
    pub points: f64,
    /// Students given this question.
    pub given: u32,
    /// Students who answered it at all.
    pub answered: u32,
    /// Students whose answer has points.
    pub graded: u32,
    /// Average points of the graded answers.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub mean: Option<f64>,
    pub full_credit: u32,
    pub zero: u32,
    /// How well the question tells stronger students from weaker ones: the
    /// correlation between its score and the rest of the exam, −1 to 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub discrimination: Option<f64>,
    /// Multiple choice and true/false: how many picked each option.
    pub options: Vec<OptionCount>,
    /// Short answers: the most common answers, normalized.
    pub answers: Vec<AnswerCount>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct OptionCount {
    pub id: String,
    pub text: String,
    pub correct: bool,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct AnswerCount {
    pub text: String,
    pub count: u32,
}

fn summary(values: &[f64]) -> Option<ScoreSummary> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    let mean = sorted.iter().sum::<f64>() / n as f64;
    let median = if n % 2 == 1 { sorted[n / 2] } else { (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0 };
    let var = sorted.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n as f64;
    Some(ScoreSummary { mean, median, min: sorted[0], max: sorted[n - 1], std_dev: var.sqrt() })
}

/// Pearson correlation; `None` when either side doesn't vary.
fn correlation(pairs: &[(f64, f64)]) -> Option<f64> {
    let n = pairs.len() as f64;
    let (mx, my) = pairs.iter().fold((0.0, 0.0), |(a, b), (x, y)| (a + x / n, b + y / n));
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (x, y) in pairs {
        sxy += (x - mx) * (y - my);
        sxx += (x - mx).powi(2);
        syy += (y - my).powi(2);
    }
    (sxx > 1e-12 && syy > 1e-12).then(|| sxy / (sxx * syy).sqrt())
}

fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

pub fn compute(exam: &Exam, table: &ResultsTable, details: &HashMap<String, StudentDetail>) -> ExamStats {
    let students: Vec<_> = table.students.iter().filter(|s| s.status != StudentStatus::Removed).collect();

    let mut percents = Vec::new();
    let mut histogram = vec![0u32; 10];
    for s in &students {
        if s.ungraded > 0 || s.total_points <= 0.0 {
            continue;
        }
        let pct = (s.points / s.total_points * 100.0).clamp(0.0, 100.0);
        percents.push(pct);
        histogram[((pct / 10.0) as usize).min(9)] += 1;
    }

    let questions = exam
        .questions
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let mut stats = QuestionStats {
                question_id: q.id.clone(),
                title: q.title.clone(),
                kind: q.kind.type_name().to_owned(),
                points: q.points,
                given: 0,
                answered: 0,
                graded: 0,
                mean: None,
                full_credit: 0,
                zero: 0,
                discrimination: None,
                options: match &q.kind {
                    QuestionKind::MultipleChoice(mc) => mc
                        .options
                        .iter()
                        .map(|o| OptionCount { id: o.id.clone(), text: o.text.clone(), correct: o.correct, count: 0 })
                        .collect(),
                    QuestionKind::TrueFalse(tf) => [true, false]
                        .into_iter()
                        .map(|v| OptionCount {
                            id: v.to_string(),
                            text: if v { "True" } else { "False" }.into(),
                            correct: tf.answer == v,
                            count: 0,
                        })
                        .collect(),
                    _ => Vec::new(),
                },
                answers: Vec::new(),
            };
            let mut sum = 0.0;
            let mut pairs = Vec::new();
            let mut texts: HashMap<String, u32> = HashMap::new();
            for s in &students {
                if s.outcomes.get(i).is_none_or(Option::is_none) {
                    continue;
                }
                stats.given += 1;
                let answer = details
                    .get(&s.key)
                    .and_then(|d| d.answers.iter().find(|a| a.question_id == q.id))
                    .map(|a| &a.answer);
                if let Some(answer) = answer {
                    stats.answered += 1;
                    match answer {
                        Answer::Choice { selected } => {
                            for o in stats.options.iter_mut().filter(|o| selected.contains(&o.id)) {
                                o.count += 1;
                            }
                        }
                        Answer::Boolean { value } => {
                            if let Some(o) = stats.options.iter_mut().find(|o| o.id == value.to_string()) {
                                o.count += 1;
                            }
                        }
                        Answer::Text { text } if matches!(q.kind, QuestionKind::ShortAnswer(_)) => {
                            let t = normalize(text);
                            if !t.is_empty() {
                                *texts.entry(t).or_default() += 1;
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(Some(p)) = s.scores.get(i) {
                    stats.graded += 1;
                    sum += p;
                    if *p >= q.points - 1e-9 {
                        stats.full_credit += 1;
                    }
                    if *p <= 1e-9 {
                        stats.zero += 1;
                    }
                    if s.ungraded == 0 {
                        pairs.push((*p, s.points - p));
                    }
                }
            }
            if stats.graded > 0 {
                stats.mean = Some(sum / f64::from(stats.graded));
            }
            if pairs.len() >= MIN_FOR_DISCRIMINATION {
                stats.discrimination = correlation(&pairs);
            }
            let mut texts: Vec<_> = texts.into_iter().map(|(text, count)| AnswerCount { text, count }).collect();
            texts.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.text.cmp(&b.text)));
            texts.truncate(TOP_ANSWERS);
            stats.answers = texts;
            stats
        })
        .collect();

    ExamStats {
        students: students.len() as u32,
        fully_graded: percents.len() as u32,
        scores: summary(&percents),
        histogram,
        questions,
    }
}

#[tauri::command]
pub async fn session_stats<R: Runtime>(
    app: AppHandle<R>,
    hosting: State<'_, Hosting>,
    session_id: String,
) -> Result<ExamStats, String> {
    let data = load_session(&app, &hosting, &session_id).await?;
    let book = GradeBook::load(&data.dir)?;
    let details = data.details.clone();
    let table = results_table(&data.exam, data.snapshot, data.details, &book);
    Ok(compute(&data.exam, &table, &details))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_of_scores() {
        let s = summary(&[50.0, 70.0, 90.0, 100.0]).unwrap();
        assert_eq!(s.median, 80.0);
        assert_eq!(s.mean, 77.5);
        assert_eq!((s.min, s.max), (50.0, 100.0));
        assert!(summary(&[]).is_none());
    }

    #[test]
    fn correlation_needs_variation() {
        assert!(correlation(&[(1.0, 2.0), (1.0, 3.0)]).is_none());
        let r = correlation(&[(0.0, 1.0), (1.0, 2.0), (2.0, 3.0)]).unwrap();
        assert!((r - 1.0).abs() < 1e-9);
        let r = correlation(&[(0.0, 3.0), (1.0, 2.0), (2.0, 1.0)]).unwrap();
        assert!((r + 1.0).abs() < 1e-9);
    }

    #[test]
    fn short_answers_group_ignoring_case_and_spacing() {
        assert_eq!(normalize("  Hello\n  World "), "hello world");
    }
}
