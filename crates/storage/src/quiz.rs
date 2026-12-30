//! 测验成绩 `quiz_attempts` 与作答草稿 `quiz_drafts`（架构 §12.2；SRS QUIZ-007～011），
//! 以及「清空学习进度」事务（DAT-003/004；架构 §12.3 #7）。
//!
//! 成绩只追加：这里没有更新 / 删除单条成绩的接口，唯一的 `DELETE FROM quiz_attempts` 在
//! [`Storage::clear_user_progress`] 事务内。`result_json` 的形状由应用层定义，这里只当文本存取。

use std::collections::BTreeMap;

use sqlx::FromRow;
use sqlx::sqlite::SqliteConnection;

use crate::error::StorageError;
use crate::sqlite::{Storage, now_rfc3339};

/// 待写入的一条成绩；`submitted_at` 由存储层盖章。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewQuizAttempt {
    pub user_id: String,
    pub attempt_id: String,
    /// 前端为「一次提交动作」生成的幂等键（QUIZ-009）。
    pub client_attempt_id: String,
    pub quiz_id: String,
    pub content_version: String,
    pub score: u32,
    pub total_score: u32,
    pub passed: bool,
    /// 规范化答案的指纹（`quiz_core::canonical_answers`）。
    pub answer_digest: String,
    pub result_json: String,
}

/// 插入结果：`Duplicate` 带回已有行，由应用层比较 `quiz_id` / `answer_digest` 决定幂等返回还是冲突（QUIZ-009）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsertAttempt {
    Inserted(QuizAttemptRow),
    Duplicate(QuizAttemptRow),
}

/// 一条成绩（不含 `user_id`：查询总是按用户过滤，DTO 也不需要它）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuizAttemptRow {
    pub attempt_id: String,
    pub client_attempt_id: String,
    pub quiz_id: String,
    pub content_version: String,
    pub score: u32,
    pub total_score: u32,
    pub passed: bool,
    pub answer_digest: String,
    pub result_json: String,
    pub submitted_at: String,
}

/// 学习路径用的每测验成绩事实（D11）：`passed` 任一版本通过即为真；`last_score` 取最新一条；
/// `best_score_current` 只在当前内容版本内取最高分。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuizOutcomeRow {
    pub quiz_id: String,
    pub ever_passed: bool,
    pub last_score: u32,
    pub best_score_current: Option<u32>,
}

/// 一份草稿。
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct DraftRow {
    pub quiz_id: String,
    pub answers_json: String,
    pub content_version: String,
    pub updated_at: String,
}

/// `clear_user_progress` 事务的计数，供日志与测试断言。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClearProgressReport {
    pub problems_reset: u32,
    pub summaries_removed: u32,
    pub tutorials_removed: u32,
    pub attempts_removed: u32,
    pub drafts_removed: u32,
}

/// 磁盘行；整数列按 `i64` 读出再收窄。
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
struct AttemptRow {
    attempt_id: String,
    client_attempt_id: String,
    quiz_id: String,
    content_version: String,
    score: i64,
    total_score: i64,
    passed: bool,
    answer_digest: String,
    result_json: String,
    submitted_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
struct OutcomeFact {
    quiz_id: String,
    passed: bool,
    score: i64,
    content_version: String,
}

impl TryFrom<AttemptRow> for QuizAttemptRow {
    type Error = StorageError;

    fn try_from(row: AttemptRow) -> Result<Self, Self::Error> {
        let score = u32::try_from(row.score).map_err(|_| {
            StorageError::Internal(format!(
                "quiz_attempts.score 越界 {}（attempt {}）",
                row.score, row.attempt_id
            ))
        })?;
        let total_score = u32::try_from(row.total_score).map_err(|_| {
            StorageError::Internal(format!(
                "quiz_attempts.total_score 越界 {}（attempt {}）",
                row.total_score, row.attempt_id
            ))
        })?;
        Ok(Self {
            attempt_id: row.attempt_id,
            client_attempt_id: row.client_attempt_id,
            quiz_id: row.quiz_id,
            content_version: row.content_version,
            score,
            total_score,
            passed: row.passed,
            answer_digest: row.answer_digest,
            result_json: row.result_json,
            submitted_at: row.submitted_at,
        })
    }
}

const SELECT_ATTEMPT: &str = "SELECT attempt_id, client_attempt_id, quiz_id, content_version, score, \
     total_score, passed, answer_digest, result_json, submitted_at FROM quiz_attempts";

impl Storage {
    /// 追加一条成绩，并在**同一事务**内消费该测验的草稿（提交即作答结束，QUIZ-011）。
    ///
    /// `(user_id, client_attempt_id)` 已存在时不报错、不覆盖：返回 [`InsertAttempt::Duplicate`] 与已有行，
    /// 由应用层判断是幂等重放还是冲突；此时草稿不动。
    pub async fn insert_quiz_attempt(
        &self,
        attempt: &NewQuizAttempt,
    ) -> Result<InsertAttempt, StorageError> {
        let submitted_at = now_rfc3339();
        let mut tx = self.pool().begin().await?;

        let result = sqlx::query(
            "INSERT OR IGNORE INTO quiz_attempts \
                 (attempt_id, user_id, client_attempt_id, quiz_id, content_version, score, total_score, \
                  passed, answer_digest, result_json, submitted_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&attempt.attempt_id)
        .bind(&attempt.user_id)
        .bind(&attempt.client_attempt_id)
        .bind(&attempt.quiz_id)
        .bind(&attempt.content_version)
        .bind(i64::from(attempt.score))
        .bind(i64::from(attempt.total_score))
        .bind(attempt.passed)
        .bind(&attempt.answer_digest)
        .bind(&attempt.result_json)
        .bind(&submitted_at)
        .execute(&mut *tx)
        .await?;

        if result.rows_affected() == 0 {
            // 同事务回读已有行；读不到说明撞的是主键（uuid）或 CHECK 约束被忽略，按内部错误处理。
            let existing: Option<AttemptRow> = sqlx::query_as(&format!(
                "{SELECT_ATTEMPT} WHERE user_id = ? AND client_attempt_id = ?"
            ))
            .bind(&attempt.user_id)
            .bind(&attempt.client_attempt_id)
            .fetch_optional(&mut *tx)
            .await?;
            let Some(existing) = existing else {
                return Err(StorageError::Internal(format!(
                    "quiz_attempts 插入被忽略但没有对应行: user={} client_attempt_id={}",
                    attempt.user_id, attempt.client_attempt_id
                )));
            };
            tx.commit().await?;
            return Ok(InsertAttempt::Duplicate(existing.try_into()?));
        }

        sqlx::query("DELETE FROM quiz_drafts WHERE user_id = ? AND quiz_id = ?")
            .bind(&attempt.user_id)
            .bind(&attempt.quiz_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;

        Ok(InsertAttempt::Inserted(QuizAttemptRow {
            attempt_id: attempt.attempt_id.clone(),
            client_attempt_id: attempt.client_attempt_id.clone(),
            quiz_id: attempt.quiz_id.clone(),
            content_version: attempt.content_version.clone(),
            score: attempt.score,
            total_score: attempt.total_score,
            passed: attempt.passed,
            answer_digest: attempt.answer_digest.clone(),
            result_json: attempt.result_json.clone(),
            submitted_at,
        }))
    }

    /// 某条成绩；`attempt_id` 不存在或不属于该用户 → `None`（不借用错误码，与 `get_judge_result` 一致）。
    pub async fn quiz_attempt(
        &self,
        user_id: &str,
        attempt_id: &str,
    ) -> Result<Option<QuizAttemptRow>, StorageError> {
        let row: Option<AttemptRow> = sqlx::query_as(&format!(
            "{SELECT_ATTEMPT} WHERE user_id = ? AND attempt_id = ?"
        ))
        .bind(user_id)
        .bind(attempt_id)
        .fetch_optional(self.pool())
        .await?;
        row.map(QuizAttemptRow::try_from).transpose()
    }

    /// 某测验的全部成绩（跨内容版本），最新在前（QUIZ-008）。
    pub async fn quiz_attempt_rows(
        &self,
        user_id: &str,
        quiz_id: &str,
    ) -> Result<Vec<QuizAttemptRow>, StorageError> {
        let rows: Vec<AttemptRow> = sqlx::query_as(&format!(
            "{SELECT_ATTEMPT} WHERE user_id = ? AND quiz_id = ? ORDER BY submitted_at DESC, rowid DESC"
        ))
        .bind(user_id)
        .bind(quiz_id)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter().map(QuizAttemptRow::try_from).collect()
    }

    /// 某用户全部测验的成绩事实，一次取回后在内存里折叠（NFR-PERF-004：学习路径固定 3 条查询之一）。
    pub async fn quiz_outcome_rows(
        &self,
        user_id: &str,
        content_version: &str,
    ) -> Result<Vec<QuizOutcomeRow>, StorageError> {
        let facts: Vec<OutcomeFact> = sqlx::query_as(
            "SELECT quiz_id, passed, score, content_version FROM quiz_attempts \
             WHERE user_id = ? ORDER BY rowid",
        )
        .bind(user_id)
        .fetch_all(self.pool())
        .await?;
        Ok(fold_outcomes(facts, content_version))
    }

    /// 写 / 覆盖一份草稿；返回落库后的行。
    pub async fn upsert_quiz_draft(
        &self,
        user_id: &str,
        quiz_id: &str,
        answers_json: &str,
        content_version: &str,
    ) -> Result<DraftRow, StorageError> {
        let updated_at = now_rfc3339();
        sqlx::query(
            "INSERT INTO quiz_drafts (user_id, quiz_id, answers_json, content_version, updated_at) \
             VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT(user_id, quiz_id) DO UPDATE SET \
                 answers_json = excluded.answers_json, \
                 content_version = excluded.content_version, \
                 updated_at = excluded.updated_at",
        )
        .bind(user_id)
        .bind(quiz_id)
        .bind(answers_json)
        .bind(content_version)
        .bind(&updated_at)
        .execute(self.pool())
        .await?;
        Ok(DraftRow {
            quiz_id: quiz_id.to_string(),
            answers_json: answers_json.to_string(),
            content_version: content_version.to_string(),
            updated_at,
        })
    }

    pub async fn quiz_draft(
        &self,
        user_id: &str,
        quiz_id: &str,
    ) -> Result<Option<DraftRow>, StorageError> {
        sqlx::query_as::<_, DraftRow>(
            "SELECT quiz_id, answers_json, content_version, updated_at FROM quiz_drafts \
             WHERE user_id = ? AND quiz_id = ?",
        )
        .bind(user_id)
        .bind(quiz_id)
        .fetch_optional(self.pool())
        .await
        .map_err(Into::into)
    }

    /// 清空某用户的学习进度（DAT-003/004；架构 §12.3 #7），单事务：
    ///
    /// - `problem_progress` 不删行：`generation` / `revision` 各 +1（去重基准只增不减，清空前已排队的保存
    ///   会因版本不匹配被拒），`completed_at` / `completed_content_version` / `last_task_id` 清空；代码文件保留；
    /// - 删除 `submission_summaries` / `tutorial_progress` / `quiz_attempts` / `quiz_drafts`；
    /// - 不动 `user_settings`，不动其他用户。
    pub async fn clear_user_progress(
        &self,
        user_id: &str,
    ) -> Result<ClearProgressReport, StorageError> {
        let now = now_rfc3339();
        let mut tx = self.pool().begin().await?;
        let reset = sqlx::query(
            "UPDATE problem_progress \
             SET generation = generation + 1, revision = revision + 1, \
                 completed_at = NULL, completed_content_version = NULL, last_task_id = NULL, \
                 updated_at = ? \
             WHERE user_id = ?",
        )
        .bind(&now)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
        let report = ClearProgressReport {
            problems_reset: affected(&reset),
            summaries_removed: removed(&mut tx, "submission_summaries", user_id).await?,
            tutorials_removed: removed(&mut tx, "tutorial_progress", user_id).await?,
            attempts_removed: removed(&mut tx, "quiz_attempts", user_id).await?,
            drafts_removed: removed(&mut tx, "quiz_drafts", user_id).await?,
        };
        tx.commit().await?;
        Ok(report)
    }
}

/// 按插入顺序折叠：最后一行决定 `last_score`，最高分只在当前版本内统计；结果按 `quiz_id` 排序。
fn fold_outcomes(facts: Vec<OutcomeFact>, content_version: &str) -> Vec<QuizOutcomeRow> {
    let mut by_quiz: BTreeMap<String, QuizOutcomeRow> = BTreeMap::new();
    for fact in facts {
        let score = u32::try_from(fact.score).unwrap_or(0);
        let outcome = by_quiz
            .entry(fact.quiz_id.clone())
            .or_insert_with(|| QuizOutcomeRow {
                quiz_id: fact.quiz_id.clone(),
                ever_passed: false,
                last_score: 0,
                best_score_current: None,
            });
        outcome.ever_passed |= fact.passed;
        outcome.last_score = score;
        if fact.content_version == content_version {
            outcome.best_score_current = Some(
                outcome
                    .best_score_current
                    .map_or(score, |best| best.max(score)),
            );
        }
    }
    by_quiz.into_values().collect()
}

async fn removed(
    tx: &mut SqliteConnection,
    table: &str,
    user_id: &str,
) -> Result<u32, StorageError> {
    // 表名来自本模块的固定字面量，不是外部输入。
    let result = sqlx::query(&format!("DELETE FROM {table} WHERE user_id = ?"))
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    Ok(affected(&result))
}

fn affected(result: &sqlx::sqlite::SqliteQueryResult) -> u32 {
    u32::try_from(result.rows_affected()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(quiz_id: &str, passed: bool, score: i64, version: &str) -> OutcomeFact {
        OutcomeFact {
            quiz_id: quiz_id.to_string(),
            passed,
            score,
            content_version: version.to_string(),
        }
    }

    #[test]
    fn fold_takes_last_score_any_version_and_best_only_in_current() {
        let facts = vec![
            fact("q", false, 40, "v1"),
            fact("q", true, 80, "v1"),
            fact("q", false, 60, "v2"),
            fact("other", true, 100, "v2"),
        ];
        let outcomes = fold_outcomes(facts, "v2");
        assert_eq!(outcomes.len(), 2);
        // 结果按 quiz_id 排序，与插入顺序无关。
        assert_eq!(
            outcomes[0],
            QuizOutcomeRow {
                quiz_id: "other".to_string(),
                ever_passed: true,
                last_score: 100,
                best_score_current: Some(100),
            }
        );
        assert_eq!(
            outcomes[1],
            QuizOutcomeRow {
                quiz_id: "q".to_string(),
                ever_passed: true,
                last_score: 60,
                best_score_current: Some(60),
            }
        );
    }

    #[test]
    fn fold_without_current_version_attempts_has_no_best() {
        let outcomes = fold_outcomes(vec![fact("q", false, 40, "v1")], "v2");
        assert_eq!(outcomes[0].best_score_current, None);
        assert_eq!(outcomes[0].last_score, 40);
    }
}
