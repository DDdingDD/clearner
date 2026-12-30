//! 判分规则（SRS QUIZ-004 单选 / 判断唯一、多选精确集合无部分分；QUIZ-005 总分 = Σ 分值）。

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::error::QuizCoreError;

/// 题型（SRS 8.6）。与 `content::models::QuestionKind` 同形，但本 crate 不依赖 content。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum QuestionKind {
    SingleChoice,
    MultipleChoice,
    TrueFalse,
}

/// 一道题判分所需的全部信息：不含题干、选项文本与解析，那些由调用方从内容包取。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionKey {
    pub question_id: String,
    pub kind: QuestionKind,
    pub points: u32,
    pub option_ids: Vec<String>,
    /// 正确选项 ID；单选 / 判断恰好一个，多选至少两个。
    pub correct: Vec<String>,
}

/// 一份测验的判分键。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuizKey {
    pub quiz_id: String,
    pub total_score: u32,
    pub passing_score: u32,
    pub questions: Vec<QuestionKey>,
}

/// 用户答案：题目 ID → 所选选项 ID。缺席或空列表都表示未答。
pub type Answers = BTreeMap<String, Vec<String>>;

/// 单题判分结果；提交后才可下发（QUIZ-003 / QUIZ-006）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionOutcome {
    pub question_id: String,
    pub kind: QuestionKind,
    pub points: u32,
    pub earned: u32,
    /// 规范化（排序去重）后的所选选项；未答为空。
    pub selected: Vec<String>,
    /// 规范化后的正确选项。
    pub correct: Vec<String>,
}

/// 整份测验的判分结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoreResult {
    pub score: u32,
    pub total_score: u32,
    pub passing_score: u32,
    pub passed: bool,
    /// 顺序与 [`QuizKey::questions`] 一致。
    pub outcomes: Vec<QuestionOutcome>,
}

/// 校验题目键自相矛盾之处（QUIZ-005 的防御性再查，不信任内容包已经校验过）。
pub fn validate_key(key: &QuizKey) -> Result<(), QuizCoreError> {
    if key.passing_score == 0 {
        return Err(content_invalid("passingScore", "passing-score-zero"));
    }
    if key.passing_score > key.total_score {
        return Err(content_invalid("passingScore", "passing-score-above-total"));
    }
    let mut sum = 0u32;
    let mut seen_ids = BTreeSet::new();
    for question in &key.questions {
        if question.question_id.is_empty() {
            return Err(content_invalid(
                "questions[].questionId",
                "empty-question-id",
            ));
        }
        if !seen_ids.insert(question.question_id.as_str()) {
            return Err(content_invalid(
                field(question, "questionId"),
                "duplicate-question-id",
            ));
        }
        if question.points == 0 {
            return Err(content_invalid(field(question, "points"), "points-zero"));
        }
        sum = sum.saturating_add(question.points);

        let mut option_ids = BTreeSet::new();
        for id in &question.option_ids {
            if id.is_empty() {
                return Err(content_invalid(
                    field(question, "optionIds"),
                    "empty-option-id",
                ));
            }
            if !option_ids.insert(id.as_str()) {
                return Err(content_invalid(
                    field(question, "optionIds"),
                    "duplicate-option-id",
                ));
            }
        }

        if question.correct.is_empty() {
            return Err(content_invalid(field(question, "correct"), "correct-empty"));
        }
        match question.kind {
            QuestionKind::SingleChoice | QuestionKind::TrueFalse if question.correct.len() != 1 => {
                return Err(content_invalid(
                    field(question, "correct"),
                    "single-choice-requires-one-correct",
                ));
            }
            QuestionKind::MultipleChoice if question.correct.len() < 2 => {
                return Err(content_invalid(
                    field(question, "correct"),
                    "multiple-choice-requires-two-correct",
                ));
            }
            _ => {}
        }
        let mut correct_ids = BTreeSet::new();
        for id in &question.correct {
            if !option_ids.contains(id.as_str()) {
                return Err(content_invalid(
                    field(question, "correct"),
                    "correct-not-in-options",
                ));
            }
            if !correct_ids.insert(id.as_str()) {
                return Err(content_invalid(
                    field(question, "correct"),
                    "duplicate-correct",
                ));
            }
        }
    }
    if sum != key.total_score {
        return Err(content_invalid("totalScore", "total-score-mismatch"));
    }
    Ok(())
}

/// 校验答案只引用当前内容里存在的题与选项，且单选 / 判断至多选一项（QUIZ-010：失败不建记录）。
/// 会先校验题目键。
pub fn validate_answers(key: &QuizKey, answers: &Answers) -> Result<(), QuizCoreError> {
    validate_key(key)?;
    for (question_id, selected) in answers {
        let Some(question) = key.questions.iter().find(|q| q.question_id == *question_id) else {
            return Err(answer_invalid(
                format!("answers[{question_id}]"),
                "unknown-question",
            ));
        };
        // 空列表与缺席同义：未答。
        if selected.is_empty() {
            continue;
        }
        let mut seen = BTreeSet::new();
        for option_id in selected {
            if !question.option_ids.contains(option_id) {
                return Err(answer_invalid(
                    format!("answers[{question_id}].{option_id}"),
                    "unknown-option",
                ));
            }
            if !seen.insert(option_id.as_str()) {
                return Err(answer_invalid(
                    format!("answers[{question_id}].{option_id}"),
                    "duplicate-option",
                ));
            }
        }
        if matches!(
            question.kind,
            QuestionKind::SingleChoice | QuestionKind::TrueFalse
        ) && selected.len() > 1
        {
            return Err(answer_invalid(
                format!("answers[{question_id}]"),
                "too-many-selections",
            ));
        }
    }
    Ok(())
}

/// 判分：每题所选集合与正确集合完全相同得满分，否则 0 分；总分 ≥ 及格分即通过（QUIZ-004/005）。
pub fn score(key: &QuizKey, answers: &Answers) -> Result<ScoreResult, QuizCoreError> {
    validate_answers(key, answers)?;
    let mut total = 0u32;
    let outcomes = key
        .questions
        .iter()
        .map(|question| {
            let selected = answers
                .get(&question.question_id)
                .map(|ids| sorted(ids))
                .unwrap_or_default();
            let correct = sorted(&question.correct);
            let earned = if selected == correct {
                question.points
            } else {
                0
            };
            total += earned;
            QuestionOutcome {
                question_id: question.question_id.clone(),
                kind: question.kind,
                points: question.points,
                earned,
                selected,
                correct,
            }
        })
        .collect();
    Ok(ScoreResult {
        score: total,
        total_score: key.total_score,
        passing_score: key.passing_score,
        passed: total >= key.passing_score,
        outcomes,
    })
}

/// 幂等指纹（QUIZ-009）：题目按 ID 排序、每题选项排序去重、丢弃空答案后的紧凑 JSON。
/// 同一组答案不论前端以何顺序发出，指纹相同；不同答案指纹不同。
pub fn canonical_answers(answers: &Answers) -> String {
    let normalized: Answers = answers
        .iter()
        .filter(|(_, ids)| !ids.is_empty())
        .map(|(question_id, ids)| (question_id.clone(), sorted(ids)))
        .collect();
    serde_json::to_string(&normalized).expect("BTreeMap<String, Vec<String>> 序列化不会失败")
}

fn sorted(ids: &[String]) -> Vec<String> {
    let mut ids = ids.to_vec();
    ids.sort();
    ids.dedup();
    ids
}

fn field(question: &QuestionKey, name: &str) -> String {
    format!("questions[{}].{name}", question.question_id)
}

fn content_invalid(field: impl Into<String>, reason: &str) -> QuizCoreError {
    QuizCoreError::ContentInvalid {
        field: field.into(),
        reason: reason.to_string(),
    }
}

fn answer_invalid(field: impl Into<String>, reason: &str) -> QuizCoreError {
    QuizCoreError::AnswerInvalid {
        field: field.into(),
        reason: reason.to_string(),
    }
}
