//! 客观题纯评分（SRS QUIZ-004/005/009；架构 ADR-012、§4.3）。
//!
//! 本 crate 不读内容包、不碰存储、不依赖 Tauri：题目键（[`QuizKey`]）与答案（[`Answers`]）全部由调用方注入，
//! 与 `judge-core`「调用方注入 `JudgeRequest`」是同一思路。输出 [`ScoreResult`] 与幂等指纹
//! [`canonical_answers`]；错误只有 [`QuizCoreError::ContentInvalid`]（题目键自相矛盾）与
//! [`QuizCoreError::AnswerInvalid`]（答案引用了当前内容里不存在的题 / 选项）两类，由调用方映射到错误码。

pub mod error;
pub mod scoring;

pub use error::QuizCoreError;
pub use scoring::{
    Answers, QuestionKey, QuestionKind, QuestionOutcome, QuizKey, ScoreResult, canonical_answers,
    score, validate_answers, validate_key,
};
