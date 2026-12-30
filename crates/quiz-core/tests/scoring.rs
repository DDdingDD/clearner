//! 判分规则回归（SRS QUIZ-004/005/009/010）。

use quiz_core::{
    Answers, QuestionKey, QuestionKind, QuizCoreError, QuizKey, canonical_answers, score,
    validate_answers,
};

fn question(
    id: &str,
    kind: QuestionKind,
    points: u32,
    options: &[&str],
    correct: &[&str],
) -> QuestionKey {
    QuestionKey {
        question_id: id.to_string(),
        kind,
        points,
        option_ids: options.iter().map(ToString::to_string).collect(),
        correct: correct.iter().map(ToString::to_string).collect(),
    }
}

/// 三题 100 分、60 分及格：单选 60 + 多选 30 + 判断 10。
fn key() -> QuizKey {
    QuizKey {
        quiz_id: "intro-c-quiz".to_string(),
        total_score: 100,
        passing_score: 60,
        questions: vec![
            question(
                "q1",
                QuestionKind::SingleChoice,
                60,
                &["A", "B", "C", "D"],
                &["B"],
            ),
            question(
                "q2",
                QuestionKind::MultipleChoice,
                30,
                &["A", "B", "C", "D"],
                &["A", "C"],
            ),
            question("q3", QuestionKind::TrueFalse, 10, &["T", "F"], &["T"]),
        ],
    }
}

fn answers(pairs: &[(&str, &[&str])]) -> Answers {
    pairs
        .iter()
        .map(|(id, options)| {
            (
                id.to_string(),
                options.iter().map(ToString::to_string).collect(),
            )
        })
        .collect()
}

fn content(field: &str, reason: &str) -> QuizCoreError {
    QuizCoreError::ContentInvalid {
        field: field.to_string(),
        reason: reason.to_string(),
    }
}

fn answer(field: &str, reason: &str) -> QuizCoreError {
    QuizCoreError::AnswerInvalid {
        field: field.to_string(),
        reason: reason.to_string(),
    }
}

#[test]
fn single_choice_full_credit() {
    let result = score(&key(), &answers(&[("q1", &["B"])])).expect("应判分");
    assert_eq!(result.score, 60);
    assert_eq!(result.total_score, 100);
    assert_eq!(result.passing_score, 60);
    assert!(result.passed);
    assert_eq!(result.outcomes[0].earned, 60);
    assert_eq!(result.outcomes[0].selected, ["B"]);
}

#[test]
fn true_false_full_credit() {
    let result = score(&key(), &answers(&[("q3", &["T"])])).expect("应判分");
    assert_eq!(result.score, 10);
    assert!(!result.passed);
    assert_eq!(result.outcomes[2].earned, 10);
}

#[test]
fn multiple_choice_exact_set_is_order_insensitive() {
    let result = score(&key(), &answers(&[("q2", &["C", "A"])])).expect("应判分");
    assert_eq!(result.outcomes[1].earned, 30);
    // 结果里的所选与正确集合都是规范化后的顺序。
    assert_eq!(result.outcomes[1].selected, ["A", "C"]);
    assert_eq!(result.outcomes[1].correct, ["A", "C"]);
}

#[test]
fn multiple_choice_missing_or_extra_option_scores_zero() {
    let missing = score(&key(), &answers(&[("q2", &["A"])])).expect("应判分");
    assert_eq!(missing.outcomes[1].earned, 0);
    let extra = score(&key(), &answers(&[("q2", &["A", "C", "D"])])).expect("应判分");
    assert_eq!(extra.outcomes[1].earned, 0);
    assert_eq!(extra.score, 0);
}

#[test]
fn unanswered_question_scores_zero() {
    let result = score(&key(), &answers(&[])).expect("应判分");
    assert_eq!(result.score, 0);
    assert!(!result.passed);
    assert!(
        result
            .outcomes
            .iter()
            .all(|o| o.earned == 0 && o.selected.is_empty())
    );

    // 显式空列表与缺席同义。
    let explicit = score(&key(), &answers(&[("q1", &[])])).expect("应判分");
    assert_eq!(explicit, result);
}

#[test]
fn total_equals_sum_of_points() {
    let result = score(
        &key(),
        &answers(&[("q1", &["B"]), ("q2", &["A", "C"]), ("q3", &["T"])]),
    )
    .expect("应判分");
    assert_eq!(result.score, 100);
    assert_eq!(result.score, result.total_score);
    assert!(result.passed);
    assert_eq!(result.outcomes.len(), 3);
    assert_eq!(result.outcomes[0].kind, QuestionKind::SingleChoice);
    assert_eq!(result.outcomes[1].kind, QuestionKind::MultipleChoice);
    assert_eq!(result.outcomes[2].kind, QuestionKind::TrueFalse);
}

#[test]
fn score_equal_to_passing_is_pass() {
    // 只答对 60 分的单选即及格；只答对 30 + 10 = 40 分不及格。
    let just_passed = score(&key(), &answers(&[("q1", &["B"])])).expect("应判分");
    assert_eq!(just_passed.score, 60);
    assert!(just_passed.passed);
    let below = score(&key(), &answers(&[("q2", &["A", "C"]), ("q3", &["T"])])).expect("应判分");
    assert_eq!(below.score, 40);
    assert!(!below.passed);
}

#[test]
fn rejects_passing_score_zero() {
    let mut k = key();
    k.passing_score = 0;
    assert_eq!(
        score(&k, &answers(&[])),
        Err(content("passingScore", "passing-score-zero"))
    );
}

#[test]
fn rejects_passing_score_above_total() {
    let mut k = key();
    k.passing_score = 101;
    assert_eq!(
        score(&k, &answers(&[])),
        Err(content("passingScore", "passing-score-above-total"))
    );
}

#[test]
fn rejects_total_mismatch() {
    let mut k = key();
    k.total_score = 90;
    assert_eq!(
        score(&k, &answers(&[])),
        Err(content("totalScore", "total-score-mismatch"))
    );
}

#[test]
fn rejects_duplicate_question_id() {
    let mut k = key();
    k.questions.push(k.questions[0].clone());
    k.total_score += 60;
    assert_eq!(
        validate_answers(&k, &answers(&[])),
        Err(content("questions[q1].questionId", "duplicate-question-id"))
    );
}

#[test]
fn rejects_two_correct_on_single_choice() {
    let mut k = key();
    k.questions[0].correct = vec!["A".into(), "B".into()];
    assert_eq!(
        validate_answers(&k, &answers(&[])),
        Err(content(
            "questions[q1].correct",
            "single-choice-requires-one-correct"
        ))
    );
}

#[test]
fn rejects_multiple_choice_with_single_correct() {
    let mut k = key();
    k.questions[1].correct = vec!["A".into()];
    assert_eq!(
        validate_answers(&k, &answers(&[])),
        Err(content(
            "questions[q2].correct",
            "multiple-choice-requires-two-correct"
        ))
    );
}

#[test]
fn rejects_correct_not_in_options() {
    let mut k = key();
    k.questions[0].correct = vec!["E".into()];
    assert_eq!(
        validate_answers(&k, &answers(&[])),
        Err(content("questions[q1].correct", "correct-not-in-options"))
    );
}

#[test]
fn rejects_empty_correct_and_zero_points() {
    let mut empty_correct = key();
    empty_correct.questions[0].correct.clear();
    assert_eq!(
        validate_answers(&empty_correct, &answers(&[])),
        Err(content("questions[q1].correct", "correct-empty"))
    );

    let mut zero_points = key();
    zero_points.questions[2].points = 0;
    zero_points.total_score = 90;
    assert_eq!(
        validate_answers(&zero_points, &answers(&[])),
        Err(content("questions[q3].points", "points-zero"))
    );
}

#[test]
fn rejects_duplicate_or_empty_option_id() {
    let mut duplicate = key();
    duplicate.questions[2].option_ids = vec!["T".into(), "T".into()];
    duplicate.questions[2].correct = vec!["T".into()];
    assert_eq!(
        validate_answers(&duplicate, &answers(&[])),
        Err(content("questions[q3].optionIds", "duplicate-option-id"))
    );

    let mut empty = key();
    empty.questions[2].option_ids = vec!["T".into(), String::new()];
    assert_eq!(
        validate_answers(&empty, &answers(&[])),
        Err(content("questions[q3].optionIds", "empty-option-id"))
    );
}

#[test]
fn rejects_unknown_question_id() {
    assert_eq!(
        score(&key(), &answers(&[("q9", &["A"])])),
        Err(answer("answers[q9]", "unknown-question"))
    );
}

#[test]
fn rejects_unknown_option_id() {
    assert_eq!(
        score(&key(), &answers(&[("q1", &["B"]), ("q3", &["A"])])),
        Err(answer("answers[q3].A", "unknown-option"))
    );
}

#[test]
fn rejects_duplicate_option() {
    assert_eq!(
        score(&key(), &answers(&[("q2", &["A", "A", "C"])])),
        Err(answer("answers[q2].A", "duplicate-option"))
    );
}

#[test]
fn rejects_too_many_selections_on_single_choice() {
    assert_eq!(
        score(&key(), &answers(&[("q1", &["A", "B"])])),
        Err(answer("answers[q1]", "too-many-selections"))
    );
    assert_eq!(
        score(&key(), &answers(&[("q3", &["T", "F"])])),
        Err(answer("answers[q3]", "too-many-selections"))
    );
}

#[test]
fn canonical_digest_is_stable_across_order() {
    let a = canonical_answers(&answers(&[("q2", &["C", "A"]), ("q1", &["B"])]));
    let b = canonical_answers(&answers(&[("q1", &["B"]), ("q2", &["A", "C"])]));
    assert_eq!(a, b);
    assert_eq!(a, r#"{"q1":["B"],"q2":["A","C"]}"#);

    let different = canonical_answers(&answers(&[("q1", &["A"]), ("q2", &["A", "C"])]));
    assert_ne!(a, different);
}

#[test]
fn canonical_digest_drops_empty_answers() {
    let with_empty = canonical_answers(&answers(&[("q1", &["B"]), ("q2", &[])]));
    let without = canonical_answers(&answers(&[("q1", &["B"])]));
    assert_eq!(with_empty, without);
    assert_eq!(canonical_answers(&answers(&[])), "{}");
}
