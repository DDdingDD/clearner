//! 测验（SRS QUIZ-001～011；架构 §7.1 #6、§8.1 `getQuiz` / `submitQuiz` / `getQuizHistory` /
//! `getQuizResult` / `saveQuizDraft`、§9.3「测验服务与评分核心」「提交顺序与幂等」、§12.2）。
//!
//! 题目、正确答案与解析只读内容包；判分是 `quiz-core` 的纯函数，判分键由这里从 [`QuizMeta`] 映射
//! （ADR-012：quiz-core 不认识内容包）。成绩与草稿落 `quiz_attempts` / `quiz_drafts`。
//!
//! - 提交前返回的 [`QuizView`] 不含 `correct` / `explanation`（QUIZ-003）；提交后才有逐题答案与解析（QUIZ-006）。
//! - 任何校验失败都不建记录、不覆盖历史（QUIZ-010）：答案引用非法 → `QUIZ_CONTENT_INVALID{stage: "answers"}`，
//!   判分键自相矛盾 → `{stage: "key"}`，存储故障 → `QUIZ_STORAGE_FAILED`（数据库本身的连接 / 迁移 / 损坏保留原码）。
//! - 幂等（QUIZ-009）：`clientAttemptId` 由前端一次提交动作生成；同键同测验同答案摘要 → 原样返回已存成绩，
//!   否则 `QUIZ_ATTEMPT_CONFLICT`。插入与回读在存储层同一事务内完成。
//!
//! 顺序：关闸 → 协调区读锁 → 会话 → 校验 → 判分 → 落库（与 `code.rs` / `tutorials.rs` 一致，切换用户取写锁互斥）。

use std::sync::Arc;

use content::{ContentPack, QuestionKind, QuizMeta};
use judge_core::{OperationError, OperationErrorCode};
use quiz_core::{
    Answers, QuestionKey, QuizCoreError, QuizKey, ScoreResult, canonical_answers, score,
    validate_answers,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use storage::{InsertAttempt, NewQuizAttempt, QuizAttemptRow, Storage, StorageError};

use crate::code::UserContext;
use crate::problems::not_found;
use crate::session::Coordination;
use crate::shutdown::ShutdownGate;
use crate::user::UserService;

/// `clientAttemptId` 长度上限（按字符计；与迁移 0004 的 `CHECK(length BETWEEN 1 AND 64)` 一致）。
pub const CLIENT_ATTEMPT_ID_MAX_CHARS: usize = 64;

/// 选项（QUIZ-001）：只有 ID 与文本。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuizOptionView {
    pub id: String,
    pub text: String,
}

/// 提交前的一道题（QUIZ-003）：没有 `correct` 与 `explanation`，它们只在提交后的结果里出现。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuizQuestionView {
    pub question_id: String,
    pub kind: QuestionKind,
    pub text: String,
    pub options: Vec<QuizOptionView>,
    pub points: u32,
}

/// 未提交的作答草稿（QUIZ-011）；只在草稿与当前内容版本一致时随 [`QuizView`] 回传。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuizDraft {
    pub answers: Answers,
    pub content_version: String,
}

/// `get_quiz` 的返回：题面 + 说明 + 可用的草稿。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuizView {
    pub quiz_id: String,
    pub unit_id: String,
    pub title: String,
    pub instructions: String,
    pub content_version: String,
    pub total_score: u32,
    pub passing_score: u32,
    pub questions: Vec<QuizQuestionView>,
    pub draft: Option<QuizDraft>,
}

/// 一次提交（QUIZ-009）：`client_attempt_id` 是前端一次提交动作的幂等键，按钮重试复用同一值。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubmitQuizRequest {
    pub quiz_id: String,
    pub client_attempt_id: String,
    pub answers: Answers,
}

/// 成绩历史的一条（QUIZ-008）：跨内容版本全部列出，不带逐题结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuizAttemptSummary {
    pub attempt_id: String,
    pub quiz_id: String,
    pub content_version: String,
    pub score: u32,
    pub total_score: u32,
    pub passed: bool,
    pub submitted_at: String,
}

/// 提交后的一道题结果（QUIZ-006）：所选、正确答案与解析此时才可下发。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuizQuestionOutcome {
    pub question_id: String,
    pub kind: QuestionKind,
    pub points: u32,
    pub earned: u32,
    /// 规范化（排序去重）后的所选选项；未答为空。
    pub selected: Vec<String>,
    pub correct: Vec<String>,
    pub explanation: String,
}

/// 一条成绩的详情：摘要字段 + 逐题结果（QUIZ-006/008）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuizAttemptDetail {
    pub attempt_id: String,
    pub quiz_id: String,
    pub content_version: String,
    pub score: u32,
    pub total_score: u32,
    pub passing_score: u32,
    pub passed: bool,
    pub submitted_at: String,
    pub questions: Vec<QuizQuestionOutcome>,
}

/// `quiz_attempts.result_json` 的形状（架构 §12.2）：提交后可展示的快照，不含用户 / 会话 ID；
/// 摘要字段以行为准，这里只多存及格分与逐题结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResultSnapshot {
    score: u32,
    total_score: u32,
    passing_score: u32,
    passed: bool,
    questions: Vec<QuizQuestionOutcome>,
}

impl From<QuizAttemptRow> for QuizAttemptSummary {
    fn from(row: QuizAttemptRow) -> Self {
        Self {
            attempt_id: row.attempt_id,
            quiz_id: row.quiz_id,
            content_version: row.content_version,
            score: row.score,
            total_score: row.total_score,
            passed: row.passed,
            submitted_at: row.submitted_at,
        }
    }
}

#[derive(Debug, Clone)]
pub struct QuizService {
    storage: Arc<Storage>,
    users: Arc<UserService>,
    content: Arc<ContentPack>,
    gate: Arc<ShutdownGate>,
    coordination: Coordination,
}

impl QuizService {
    pub fn new(
        storage: Arc<Storage>,
        users: Arc<UserService>,
        content: Arc<ContentPack>,
        gate: Arc<ShutdownGate>,
        coordination: Coordination,
    ) -> Self {
        Self {
            storage,
            users,
            content,
            gate,
            coordination,
        }
    }

    /// 题面与可用的草稿（QUIZ-001/003/011）。`quizId` 不在内容包里 → `CONTENT_NOT_FOUND{quizId}`。
    pub async fn get(&self, ctx: &UserContext, quiz_id: &str) -> Result<QuizView, OperationError> {
        self.users.check_session(ctx).await?;
        let (meta, _) = quiz_key(&self.content, quiz_id)?;
        let version = self.content.content_version();
        let draft = self.draft(&ctx.user_id, quiz_id, version).await?;
        Ok(QuizView {
            quiz_id: meta.quiz_id.clone(),
            unit_id: meta.unit_id.clone(),
            title: meta.title.clone(),
            instructions: meta.instructions.clone(),
            content_version: version.to_string(),
            total_score: meta.total_score,
            passing_score: meta.passing_score,
            questions: meta
                .questions
                .iter()
                .map(|question| QuizQuestionView {
                    question_id: question.question_id.clone(),
                    kind: question.kind,
                    text: question.text.clone(),
                    options: question
                        .options
                        .iter()
                        .map(|option| QuizOptionView {
                            id: option.id.clone(),
                            text: option.text.clone(),
                        })
                        .collect(),
                    points: question.points,
                })
                .collect(),
            draft,
        })
    }

    /// 提交并判分（QUIZ-004～010）。成功时在同一事务内追加成绩并消费草稿；同一 `clientAttemptId`
    /// 重放返回已存成绩，键相同但测验 / 答案不同 → `QUIZ_ATTEMPT_CONFLICT`。
    pub async fn submit(
        &self,
        ctx: &UserContext,
        request: &SubmitQuizRequest,
    ) -> Result<QuizAttemptDetail, OperationError> {
        self.gate.check()?;
        let _coordination = self.coordination.read().await;
        self.users.check_session(ctx).await?;
        let count = request.client_attempt_id.chars().count();
        if count == 0 || count > CLIENT_ATTEMPT_ID_MAX_CHARS {
            // 21 码闭集里没有「参数非法」码：与建档的显示名称校验一致，归 `INTERNAL_ERROR` 并在 `detail` 说明。
            return Err(
                OperationError::from_code(OperationErrorCode::InternalError).with_detail(json!({
                    "reason": "invalid-client-attempt-id",
                    "charCount": count,
                    "maxChars": CLIENT_ATTEMPT_ID_MAX_CHARS,
                })),
            );
        }
        let (meta, key) = quiz_key(&self.content, &request.quiz_id)?;
        let result = score(&key, &request.answers).map_err(quiz_core_error)?;
        let snapshot = ResultSnapshot {
            score: result.score,
            total_score: result.total_score,
            passing_score: result.passing_score,
            passed: result.passed,
            questions: outcomes(meta, &result),
        };
        let digest = canonical_answers(&request.answers);
        let inserted = self
            .storage
            .insert_quiz_attempt(&NewQuizAttempt {
                user_id: ctx.user_id.clone(),
                attempt_id: uuid::Uuid::new_v4().simple().to_string(),
                client_attempt_id: request.client_attempt_id.clone(),
                quiz_id: request.quiz_id.clone(),
                content_version: self.content.content_version().to_string(),
                score: result.score,
                total_score: result.total_score,
                passed: result.passed,
                answer_digest: digest.clone(),
                result_json: serde_json::to_string(&snapshot)
                    .expect("成绩快照只含字符串与整数，序列化不会失败"),
            })
            .await
            .map_err(quiz_storage)?;
        match inserted {
            InsertAttempt::Inserted(row) => {
                tracing::info!(
                    user_id = %ctx.user_id,
                    quiz_id = %request.quiz_id,
                    attempt_id = %row.attempt_id,
                    score = row.score,
                    passed = row.passed,
                    "测验已提交"
                );
                detail_from_row(&row)
            }
            InsertAttempt::Duplicate(row) => {
                if row.quiz_id != request.quiz_id {
                    return Err(conflict(&request.client_attempt_id, "quiz-mismatch"));
                }
                if row.answer_digest != digest {
                    return Err(conflict(&request.client_attempt_id, "digest-mismatch"));
                }
                tracing::info!(
                    user_id = %ctx.user_id,
                    quiz_id = %request.quiz_id,
                    attempt_id = %row.attempt_id,
                    "重复提交：返回已存成绩"
                );
                detail_from_row(&row)
            }
        }
    }

    /// 某测验的全部成绩，跨内容版本、最新在前（QUIZ-008）。
    pub async fn history(
        &self,
        ctx: &UserContext,
        quiz_id: &str,
    ) -> Result<Vec<QuizAttemptSummary>, OperationError> {
        self.users.check_session(ctx).await?;
        if self.content.quiz(quiz_id).is_none() {
            return Err(not_found("quizId", quiz_id));
        }
        Ok(self
            .storage
            .quiz_attempt_rows(&ctx.user_id, quiz_id)
            .await
            .map_err(quiz_storage)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// 按成绩 ID 取详情（QUIZ-006/008）；不存在或不属于当前用户 → `None`，不借用错误码（与 `get_judge_result` 一致）。
    pub async fn result(
        &self,
        ctx: &UserContext,
        attempt_id: &str,
    ) -> Result<Option<QuizAttemptDetail>, OperationError> {
        self.users.check_session(ctx).await?;
        let Some(row) = self
            .storage
            .quiz_attempt(&ctx.user_id, attempt_id)
            .await
            .map_err(quiz_storage)?
        else {
            return Ok(None);
        };
        detail_from_row(&row).map(Some)
    }

    /// 写 / 覆盖作答草稿（QUIZ-011）：前端去抖调用；答案引用非法 → `QUIZ_CONTENT_INVALID` 且不写入。
    pub async fn save_draft(
        &self,
        ctx: &UserContext,
        quiz_id: &str,
        answers: &Answers,
    ) -> Result<(), OperationError> {
        self.gate.check()?;
        let _coordination = self.coordination.read().await;
        self.users.check_session(ctx).await?;
        let (_, key) = quiz_key(&self.content, quiz_id)?;
        validate_answers(&key, answers).map_err(quiz_core_error)?;
        let answers_json = serde_json::to_string(answers)
            .expect("答案是 BTreeMap<String, Vec<String>>，序列化不会失败");
        self.storage
            .upsert_quiz_draft(
                &ctx.user_id,
                quiz_id,
                &answers_json,
                self.content.content_version(),
            )
            .await
            .map_err(quiz_storage)?;
        Ok(())
    }

    /// 当前版本一致的草稿；旧版本草稿的题目集合可能已变，不回传（D5）。草稿 JSON 损坏只记警告并当作没有。
    async fn draft(
        &self,
        user_id: &str,
        quiz_id: &str,
        version: &str,
    ) -> Result<Option<QuizDraft>, OperationError> {
        let Some(row) = self
            .storage
            .quiz_draft(user_id, quiz_id)
            .await
            .map_err(quiz_storage)?
        else {
            return Ok(None);
        };
        if row.content_version != version {
            return Ok(None);
        }
        match serde_json::from_str::<Answers>(&row.answers_json) {
            Ok(answers) => Ok(Some(QuizDraft {
                answers,
                content_version: row.content_version,
            })),
            Err(err) => {
                tracing::warn!(quiz_id, error = %err, "草稿 JSON 无法解析，按无草稿处理");
                Ok(None)
            }
        }
    }
}

/// 内容包里的测验与其判分键；`quiz_id` 不存在 → `CONTENT_NOT_FOUND{quizId}`。
pub(crate) fn quiz_key<'a>(
    content: &'a ContentPack,
    quiz_id: &str,
) -> Result<(&'a QuizMeta, QuizKey), OperationError> {
    let Some(meta) = content.quiz(quiz_id) else {
        return Err(not_found("quizId", quiz_id));
    };
    let key = quiz_key_from_meta(meta)?;
    Ok((meta, key))
}

/// `QuizMeta` → [`QuizKey`]，并做 QUIZ-005 的防御性再查：内容包严格加载时已校验过，
/// 这里不信任它（运行期不做 Schema 校验，内容目录可能被替换）。
pub fn quiz_key_from_meta(meta: &QuizMeta) -> Result<QuizKey, OperationError> {
    let key = QuizKey {
        quiz_id: meta.quiz_id.clone(),
        total_score: meta.total_score,
        passing_score: meta.passing_score,
        questions: meta
            .questions
            .iter()
            .map(|question| QuestionKey {
                question_id: question.question_id.clone(),
                kind: core_kind(question.kind),
                points: question.points,
                option_ids: question.options.iter().map(|o| o.id.clone()).collect(),
                correct: question.correct.clone(),
            })
            .collect(),
    };
    quiz_core::validate_key(&key).map_err(quiz_core_error)?;
    Ok(key)
}

/// 存储错误 → 操作错误（QUIZ-010、SRS 7.9）：连接 / 迁移 / 损坏描述的是数据库本身，保留原码；
/// 其余（查询失败、磁盘满、权限、内部错误）统一归 `QUIZ_STORAGE_FAILED`，`detail` 带原始信息。
/// 绝不映射成判题的 `SYSTEM_ERROR`（两套枚举正交）。
pub fn quiz_storage(err: StorageError) -> OperationError {
    match err {
        StorageError::Connect(_) | StorageError::Migration(_) | StorageError::Corrupt(_) => {
            err.to_operation()
        }
        other => storage_failure("storage", &other.to_string()),
    }
}

/// `quiz-core` 错误 → `QUIZ_CONTENT_INVALID{stage, field, reason}`。
fn quiz_core_error(err: QuizCoreError) -> OperationError {
    let (stage, field, reason) = match err {
        QuizCoreError::ContentInvalid { field, reason } => ("key", field, reason),
        QuizCoreError::AnswerInvalid { field, reason } => ("answers", field, reason),
    };
    OperationError::from_code(OperationErrorCode::QuizContentInvalid)
        .with_detail(json!({ "stage": stage, "field": field, "reason": reason }))
}

fn storage_failure(reason: &str, message: &str) -> OperationError {
    OperationError::from_code(OperationErrorCode::QuizStorageFailed)
        .with_detail(json!({ "reason": reason, "message": message }))
}

fn conflict(client_attempt_id: &str, reason: &str) -> OperationError {
    OperationError::from_code(OperationErrorCode::QuizAttemptConflict)
        .with_detail(json!({ "clientAttemptId": client_attempt_id, "reason": reason }))
}

fn core_kind(kind: QuestionKind) -> quiz_core::QuestionKind {
    match kind {
        QuestionKind::SingleChoice => quiz_core::QuestionKind::SingleChoice,
        QuestionKind::MultipleChoice => quiz_core::QuestionKind::MultipleChoice,
        QuestionKind::TrueFalse => quiz_core::QuestionKind::TrueFalse,
    }
}

/// 判分键与 `meta.questions` 同序，所以逐题结果可以按下标对回题干与解析。
fn outcomes(meta: &QuizMeta, result: &ScoreResult) -> Vec<QuizQuestionOutcome> {
    meta.questions
        .iter()
        .zip(&result.outcomes)
        .map(|(question, outcome)| QuizQuestionOutcome {
            question_id: outcome.question_id.clone(),
            kind: question.kind,
            points: outcome.points,
            earned: outcome.earned,
            selected: outcome.selected.clone(),
            correct: outcome.correct.clone(),
            explanation: question.explanation.clone(),
        })
        .collect()
}

/// 行 + 快照 → 详情；快照与行的摘要字段不一致说明库被改写，按成绩读取失败处理。
fn detail_from_row(row: &QuizAttemptRow) -> Result<QuizAttemptDetail, OperationError> {
    let snapshot: ResultSnapshot = serde_json::from_str(&row.result_json)
        .map_err(|err| storage_failure("result-json-invalid", &err.to_string()))?;
    if snapshot.score != row.score
        || snapshot.total_score != row.total_score
        || snapshot.passed != row.passed
    {
        return Err(storage_failure(
            "result-mismatch",
            "result_json 与成绩行的分数 / 通过状态不一致",
        ));
    }
    Ok(QuizAttemptDetail {
        attempt_id: row.attempt_id.clone(),
        quiz_id: row.quiz_id.clone(),
        content_version: row.content_version.clone(),
        score: row.score,
        total_score: row.total_score,
        passing_score: snapshot.passing_score,
        passed: row.passed,
        submitted_at: row.submitted_at.clone(),
        questions: snapshot.questions,
    })
}
