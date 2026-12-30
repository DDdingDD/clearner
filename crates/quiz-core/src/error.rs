//! 判分错误（SRS QUIZ-010：两类错误都不得产生成绩记录）。

/// `field` 指出矛盾所在（如 `questions[q1].correct`），`reason` 是稳定的机器可读原因，供调用方放进 `detail`。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QuizCoreError {
    /// 题目键自相矛盾（总分 ≠ Σ 分值、单选多个正确项等）；调用方映射到 `QUIZ_CONTENT_INVALID{stage: "key"}`。
    #[error("测验内容不一致（{field}）：{reason}")]
    ContentInvalid { field: String, reason: String },

    /// 答案引用了当前内容里不存在的题 / 选项，或单选选了多项；调用方映射到 `QUIZ_CONTENT_INVALID{stage: "answers"}`。
    #[error("答案与当前内容不一致（{field}）：{reason}")]
    AnswerInvalid { field: String, reason: String },
}
