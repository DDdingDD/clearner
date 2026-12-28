//! 判题摘要 `submission_summaries` 与练习完成事实（架构 §12.2；SRS 12.2、JDG-009）。
//!
//! 摘要是任务级的：只有状态、失败用例号、限制事件时刻与耗时，**绝不含用例输入 / 期望 / 实际输出**。
//! 每用户每题只保留最近 [`SUBMISSIONS_KEEP`] 条；完成事实写在 `problem_progress.completed_at`，
//! 不受保留窗口影响，学习路径派生只看这一列。

use judge_core::{JudgeMode, TaskStatus};
use serde::Serialize;
use sqlx::FromRow;
use sqlx::sqlite::SqliteConnection;

use crate::error::StorageError;
use crate::sqlite::{Storage, now_rfc3339};

/// 每用户每题保留的摘要条数（SRS 12.2）。
pub const SUBMISSIONS_KEEP: u32 = 20;

/// 一条任务级摘要；与前端 DTO 同形（camelCase）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmissionSummary {
    pub task_id: String,
    pub problem_id: String,
    pub content_version: String,
    pub mode: JudgeMode,
    pub status: TaskStatus,
    pub failed_case_number: Option<u32>,
    pub limit_event_at_ms: Option<u64>,
    pub duration_ms: u64,
    pub created_at: String,
}

/// 待写入的摘要；`created_at` 由存储层生成。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSubmission {
    pub task_id: String,
    pub problem_id: String,
    pub content_version: String,
    pub mode: JudgeMode,
    pub status: TaskStatus,
    pub failed_case_number: Option<u32>,
    pub limit_event_at_ms: Option<u64>,
    pub duration_ms: u64,
}

/// SUBMIT + AC 的完成事实（JDG-009）：`completed_at` 与当时的内容版本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    pub completed_at: String,
    pub content_version: String,
}

/// 磁盘行：枚举列以文本存储，读出时解析；非法文本意味着库被外部改写，按内部错误处理。
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
struct SummaryRow {
    task_id: String,
    problem_id: String,
    content_version: String,
    mode: String,
    status: String,
    failed_case_number: Option<i64>,
    limit_event_at_ms: Option<i64>,
    duration_ms: i64,
    created_at: String,
}

const SELECT_SUMMARY: &str = "SELECT task_id, problem_id, content_version, mode, status, failed_case_number, \
     limit_event_at_ms, duration_ms, created_at FROM submission_summaries";

impl TryFrom<SummaryRow> for SubmissionSummary {
    type Error = StorageError;

    fn try_from(row: SummaryRow) -> Result<Self, Self::Error> {
        let mode = match row.mode.as_str() {
            "RUN" => JudgeMode::Run,
            "SUBMIT" => JudgeMode::Submit,
            other => {
                return Err(StorageError::Internal(format!(
                    "submission_summaries.mode 非法取值 {other:?}（task {}）",
                    row.task_id
                )));
            }
        };
        let status = row.status.parse::<TaskStatus>().map_err(|e| {
            StorageError::Internal(format!(
                "submission_summaries.status 非法取值（task {}）: {e}",
                row.task_id
            ))
        })?;
        Ok(Self {
            task_id: row.task_id,
            problem_id: row.problem_id,
            content_version: row.content_version,
            mode,
            status,
            failed_case_number: row.failed_case_number.and_then(|v| u32::try_from(v).ok()),
            limit_event_at_ms: row.limit_event_at_ms.and_then(|v| u64::try_from(v).ok()),
            duration_ms: u64::try_from(row.duration_ms).unwrap_or(0),
            created_at: row.created_at,
        })
    }
}

impl Storage {
    /// 写摘要 + 推进 `last_task_id` +（可选）完成事实 + 裁剪旧摘要，四步在同一事务内（架构 §12.2）。
    ///
    /// `task_id` 重复时视为幂等重放：不报错、不覆盖已有行。进度行不存在时完成事实无处可写，
    /// 静默跳过（应用层保证提交前已保存代码）。
    pub async fn record_submission(
        &self,
        user_id: &str,
        submission: &NewSubmission,
        completion: Option<&Completion>,
    ) -> Result<SubmissionSummary, StorageError> {
        let created_at = now_rfc3339();
        let mut tx = self.pool().begin().await?;

        sqlx::query(
            "INSERT OR IGNORE INTO submission_summaries \
                 (task_id, user_id, problem_id, mode, status, failed_case_number, limit_event_at_ms, \
                  duration_ms, content_version, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&submission.task_id)
        .bind(user_id)
        .bind(&submission.problem_id)
        .bind(submission.mode.as_str())
        .bind(submission.status.as_str())
        .bind(submission.failed_case_number.map(i64::from))
        .bind(i64::try_from(submission.limit_event_at_ms.unwrap_or(0)).unwrap_or(i64::MAX))
        .bind(i64::try_from(submission.duration_ms).unwrap_or(i64::MAX))
        .bind(&submission.content_version)
        .bind(&created_at)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "UPDATE problem_progress SET last_task_id = ?, updated_at = ? \
             WHERE user_id = ? AND problem_id = ?",
        )
        .bind(&submission.task_id)
        .bind(&created_at)
        .bind(user_id)
        .bind(&submission.problem_id)
        .execute(&mut *tx)
        .await?;

        if let Some(completion) = completion {
            // 完成事实只在首次完成或内容版本变化时改写，重复 AC 不刷新 completed_at。
            sqlx::query(
                "UPDATE problem_progress \
                 SET completed_at = ?, completed_content_version = ?, updated_at = ? \
                 WHERE user_id = ? AND problem_id = ? \
                   AND (completed_at IS NULL OR completed_content_version IS NOT ?)",
            )
            .bind(&completion.completed_at)
            .bind(&completion.content_version)
            .bind(&completion.completed_at)
            .bind(user_id)
            .bind(&submission.problem_id)
            .bind(&completion.content_version)
            .execute(&mut *tx)
            .await?;
        }

        prune(&mut tx, user_id, &submission.problem_id, SUBMISSIONS_KEEP).await?;
        tx.commit().await?;

        Ok(SubmissionSummary {
            task_id: submission.task_id.clone(),
            problem_id: submission.problem_id.clone(),
            content_version: submission.content_version.clone(),
            mode: submission.mode,
            status: submission.status,
            failed_case_number: submission.failed_case_number,
            limit_event_at_ms: submission.limit_event_at_ms,
            duration_ms: submission.duration_ms,
            created_at,
        })
    }

    /// 只保留最近 `keep` 条（按写入顺序），返回删除的条数。
    pub async fn prune_submissions(
        &self,
        user_id: &str,
        problem_id: &str,
        keep: u32,
    ) -> Result<u32, StorageError> {
        let mut tx = self.pool().begin().await?;
        let removed = prune(&mut tx, user_id, problem_id, keep).await?;
        tx.commit().await?;
        Ok(removed)
    }

    pub async fn get_submission(
        &self,
        user_id: &str,
        task_id: &str,
    ) -> Result<Option<SubmissionSummary>, StorageError> {
        let row: Option<SummaryRow> = sqlx::query_as(&format!(
            "{SELECT_SUMMARY} WHERE user_id = ? AND task_id = ?"
        ))
        .bind(user_id)
        .bind(task_id)
        .fetch_optional(self.pool())
        .await?;
        row.map(SubmissionSummary::try_from).transpose()
    }

    /// 某题全部摘要，最新在前（同一时间戳内按写入顺序）。
    pub async fn list_submissions(
        &self,
        user_id: &str,
        problem_id: &str,
    ) -> Result<Vec<SubmissionSummary>, StorageError> {
        let rows: Vec<SummaryRow> = sqlx::query_as(&format!(
            "{SELECT_SUMMARY} WHERE user_id = ? AND problem_id = ? ORDER BY created_at DESC, rowid DESC"
        ))
        .bind(user_id)
        .bind(problem_id)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter().map(SubmissionSummary::try_from).collect()
    }
}

/// `rowid` 即写入顺序；`LIMIT -1 OFFSET keep` = 第 keep 条之后的全部。
async fn prune(
    tx: &mut SqliteConnection,
    user_id: &str,
    problem_id: &str,
    keep: u32,
) -> Result<u32, StorageError> {
    let result = sqlx::query(
        "DELETE FROM submission_summaries WHERE user_id = ? AND problem_id = ? AND task_id IN ( \
            SELECT task_id FROM submission_summaries \
            WHERE user_id = ? AND problem_id = ? ORDER BY rowid DESC LIMIT -1 OFFSET ?)",
    )
    .bind(user_id)
    .bind(problem_id)
    .bind(user_id)
    .bind(problem_id)
    .bind(i64::from(keep))
    .execute(&mut *tx)
    .await?;
    Ok(u32::try_from(result.rows_affected()).unwrap_or(u32::MAX))
}
