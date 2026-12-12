//! Question pools: several interchangeable questions, of which each student
//! gets a few.
//!
//! In an exam file, a question joins a pool by naming it, and a `[pools]`
//! table says how many questions each student gets from each pool:
//!
//! ```toml
//! [pools.recursion]
//! pick = 1
//!
//! [[questions]]
//! id = "fibonacci"
//! pool = "recursion"
//! # ...
//!
//! [[questions]]
//! id = "factorial"
//! pool = "recursion"
//! # ...
//! ```
//!
//! Which questions a student gets depends only on their seed (the same one
//! that orders their options), so a student who reconnects, or whose
//! instructor's app restarts, gets the same questions. Picked questions keep
//! their place in the exam; the others are left out of the student's exam
//! entirely.

use std::collections::HashSet;

use crate::model::{Exam, Question, QuestionPool};
use crate::shuffle::{seed_from, shuffle};

impl Exam {
    pub fn pool(&self, id: &str) -> Option<&QuestionPool> {
        self.pools.iter().find(|p| p.id == id)
    }

    /// The questions in pool `id`, in exam order.
    pub fn pool_questions<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Question> + 'a {
        self.questions.iter().filter(move |q| q.pool.as_deref() == Some(id))
    }

    /// Whether `question` is given to some students only. A question naming a
    /// pool that doesn't exist is an error (see validation); until it's fixed
    /// it is treated as an ordinary question.
    fn is_pooled(&self, question: &Question) -> bool {
        question.pool.as_deref().is_some_and(|p| self.pool(p).is_some())
    }

    /// The questions a student with this seed is given, in exam order.
    pub fn questions_for(&self, seed: u64) -> Vec<&Question> {
        let mut picked: HashSet<&str> = HashSet::new();
        for pool in &self.pools {
            let mut members: Vec<&str> = self.pool_questions(&pool.id).map(|q| q.id.as_str()).collect();
            shuffle(&mut members, pool_seed(seed, &pool.id));
            picked.extend(members.into_iter().take(pool.pick as usize));
        }
        self.questions.iter().filter(|q| !self.is_pooled(q) || picked.contains(q.id.as_str())).collect()
    }

    /// How many questions each student gets. The same for every student.
    pub fn questions_per_student(&self) -> usize {
        let unpooled = self.questions.iter().filter(|q| !self.is_pooled(q)).count();
        let pooled: usize = self.pools.iter().map(|p| (p.pick as usize).min(self.pool_questions(&p.id).count())).sum();
        unpooled + pooled
    }

    /// The points a student's exam is worth: every question outside a pool,
    /// plus `pick` questions from each pool.
    ///
    /// When a pool's questions are worth different points (validation warns
    /// about this), students can earn different totals; each pool is then
    /// counted at its highest value, so this is the most any student can earn.
    /// A particular student's total is the sum over [`Exam::questions_for`].
    pub fn total_points(&self) -> f64 {
        let unpooled: f64 = self.questions.iter().filter(|q| !self.is_pooled(q)).map(|q| q.points).sum();
        let pooled: f64 = self
            .pools
            .iter()
            .map(|p| {
                let members: Vec<f64> = self.pool_questions(&p.id).map(|q| q.points).collect();
                let most = members.iter().copied().fold(0.0, f64::max);
                most * (p.pick as usize).min(members.len()) as f64
            })
            .sum();
        unpooled + pooled
    }
}

/// Each pool draws with its own seed, derived from the student's and the
/// pool's name, so adding a question to one pool doesn't change what students
/// get from another, and the draw isn't correlated with the student's option
/// or question order (which use the student's seed directly).
fn pool_seed(student_seed: u64, pool_id: &str) -> u64 {
    student_seed ^ seed_from(&format!("pool:{pool_id}"))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use crate::model::*;

    fn question(id: &str, points: f64, pool: Option<&str>) -> Question {
        Question {
            id: id.into(),
            title: None,
            prompt: "?".into(),
            points,
            pool: pool.map(Into::into),
            kind: QuestionKind::TrueFalse(TrueFalse { answer: true }),
        }
    }

    fn exam(pools: &[(&str, u32)], questions: Vec<Question>) -> Exam {
        Exam {
            title: "T".into(),
            course: None,
            instructions: None,
            duration_minutes: 10,
            settings: ExamSettings::default(),
            pools: pools.iter().map(|(id, pick)| QuestionPool { id: (*id).into(), pick: *pick }).collect(),
            questions,
        }
    }

    fn ids(exam: &Exam, seed: u64) -> Vec<&str> {
        exam.questions_for(seed).into_iter().map(|q| q.id.as_str()).collect()
    }

    /// Two pools between ordinary questions.
    fn pooled() -> Exam {
        exam(
            &[("a", 2), ("b", 1)],
            vec![
                question("first", 1.0, None),
                question("a1", 2.0, Some("a")),
                question("a2", 2.0, Some("a")),
                question("a3", 2.0, Some("a")),
                question("a4", 2.0, Some("a")),
                question("b1", 5.0, Some("b")),
                question("b2", 5.0, Some("b")),
                question("last", 1.0, None),
            ],
        )
    }

    #[test]
    fn without_pools_everyone_gets_everything() {
        let e = exam(&[], vec![question("x", 1.0, None), question("y", 2.0, None)]);
        assert_eq!(ids(&e, 1), ["x", "y"]);
        assert_eq!(e.questions_per_student(), 2);
        assert_eq!(e.total_points(), 3.0);
    }

    #[test]
    fn picks_the_right_number_from_each_pool_in_exam_order() {
        let e = pooled();
        for seed in 0..50 {
            let got = ids(&e, seed);
            assert_eq!(got.len(), 5, "{got:?}");
            assert_eq!(got.first(), Some(&"first"));
            assert_eq!(got.last(), Some(&"last"));
            assert_eq!(got.iter().filter(|id| id.starts_with('a')).count(), 2, "{got:?}");
            assert_eq!(got.iter().filter(|id| id.starts_with('b')).count(), 1, "{got:?}");
            let positions: Vec<usize> =
                got.iter().map(|id| e.questions.iter().position(|q| q.id == *id).unwrap()).collect();
            assert!(positions.is_sorted(), "picked questions keep their place: {got:?}");
        }
    }

    #[test]
    fn selection_is_deterministic_per_seed_and_varies_between_seeds() {
        let e = pooled();
        assert_eq!(ids(&e, 42), ids(&e, 42));
        let distinct: HashSet<Vec<&str>> = (0..40).map(|s| ids(&e, s)).collect();
        // 6 pairs from pool a times 2 from pool b: 12 possible exams.
        assert!(distinct.len() >= 8, "only {} distinct exams", distinct.len());
    }

    #[test]
    fn every_pool_question_gets_used_across_a_class() {
        let e = pooled();
        let used: HashSet<&str> = (0..40).flat_map(|s| ids(&e, s)).collect();
        assert_eq!(used.len(), e.questions.len());
    }

    #[test]
    fn a_pools_draw_does_not_depend_on_other_pools() {
        let before = pooled();
        let mut after = pooled();
        after.questions.push(question("b3", 5.0, Some("b")));
        for seed in 0..20 {
            let from_a = |e: &Exam| -> Vec<String> {
                e.questions_for(seed).iter().filter(|q| q.pool.as_deref() == Some("a")).map(|q| q.id.clone()).collect()
            };
            assert_eq!(from_a(&before), from_a(&after));
        }
    }

    #[test]
    fn points_count_only_one_students_questions() {
        let e = pooled();
        assert_eq!(e.questions_per_student(), 5);
        // 1 + 2×2 + 5 + 1
        assert_eq!(e.total_points(), 11.0);
        for seed in 0..10 {
            let sum: f64 = e.questions_for(seed).iter().map(|q| q.points).sum();
            assert_eq!(sum, e.total_points());
        }
    }

    #[test]
    fn unequal_pool_points_count_at_the_highest_value() {
        let e = exam(&[("p", 1)], vec![question("cheap", 1.0, Some("p")), question("dear", 4.0, Some("p"))]);
        assert_eq!(e.total_points(), 4.0);
    }

    #[test]
    fn a_question_in_an_undefined_pool_is_given_to_everyone() {
        let e = exam(&[], vec![question("x", 1.0, Some("nope")), question("y", 1.0, None)]);
        assert_eq!(ids(&e, 3), ["x", "y"]);
        assert_eq!(e.questions_per_student(), 2);
        assert_eq!(e.total_points(), 2.0);
    }

    #[test]
    fn a_pool_asking_for_too_many_gives_all_it_has() {
        let e = exam(&[("p", 5)], vec![question("x", 1.0, Some("p")), question("y", 1.0, Some("p"))]);
        assert_eq!(ids(&e, 9), ["x", "y"]);
        assert_eq!(e.questions_per_student(), 2);
        assert_eq!(e.total_points(), 2.0);
    }
}
