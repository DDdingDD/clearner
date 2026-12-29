//! 教程阅读进度 `tutorial_progress`（架构 §12.2；SRS LRN-004/010）。
//!
//! 每用户每篇教程一行：已读状态、最近阅读锚点与时间。锚点是否属于该教程由应用层对照内容包校验，
//! 这里只负责落库；写入采用「已读只升不降、无锚点不动位置」的合并语义，让「标记已读」与
//! 「离开时保存位置」两条并发写互不覆盖。

use sqlx::FromRow;

use crate::error::StorageError;
use crate::sqlite::{Storage, now_rfc3339};

/// 磁盘行；`read_state` 以 0/1 存储，读出为 bool。
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct TutorialProgressRow {
    pub user_id: String,
    pub tutorial_id: String,
    pub lesson_id: String,
    pub read_state: bool,
    pub last_anchor: Option<String>,
    pub last_read_at: String,
}

/// 待写入的进度；`last_read_at` 由存储层盖章。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTutorialProgress {
    pub tutorial_id: String,
    pub lesson_id: String,
    pub read_state: bool,
    /// `None` 表示这次不改变已有位置。
    pub last_anchor: Option<String>,
}

const SELECT_ROW: &str = "SELECT user_id, tutorial_id, lesson_id, read_state, last_anchor, last_read_at \
     FROM tutorial_progress";

impl Storage {
    /// 某用户全部教程进度，学习路径派生一次取全（NFR-PERF-004：查询次数不随内容条目数增长）。
    pub async fn tutorial_progress_rows(
        &self,
        user_id: &str,
    ) -> Result<Vec<TutorialProgressRow>, StorageError> {
        sqlx::query_as(&format!(
            "{SELECT_ROW} WHERE user_id = ? ORDER BY tutorial_id"
        ))
        .bind(user_id)
        .fetch_all(self.pool())
        .await
        .map_err(Into::into)
    }

    pub async fn tutorial_progress_row(
        &self,
        user_id: &str,
        tutorial_id: &str,
    ) -> Result<Option<TutorialProgressRow>, StorageError> {
        sqlx::query_as(&format!(
            "{SELECT_ROW} WHERE user_id = ? AND tutorial_id = ?"
        ))
        .bind(user_id)
        .bind(tutorial_id)
        .fetch_optional(self.pool())
        .await
        .map_err(Into::into)
    }

    /// 插入或合并一行：`read_state` 取旧新较大值，`last_anchor` 仅在传入 `Some` 时覆盖。
    pub async fn upsert_tutorial_progress(
        &self,
        user_id: &str,
        progress: &NewTutorialProgress,
    ) -> Result<TutorialProgressRow, StorageError> {
        let now = now_rfc3339();
        sqlx::query(
            "INSERT INTO tutorial_progress \
                 (user_id, tutorial_id, lesson_id, read_state, last_anchor, last_read_at) \
             VALUES (?, ?, ?, ?, ?, ?) \
             ON CONFLICT(user_id, tutorial_id) DO UPDATE SET \
                 lesson_id = excluded.lesson_id, \
                 read_state = MAX(tutorial_progress.read_state, excluded.read_state), \
                 last_anchor = COALESCE(excluded.last_anchor, tutorial_progress.last_anchor), \
                 last_read_at = excluded.last_read_at",
        )
        .bind(user_id)
        .bind(&progress.tutorial_id)
        .bind(&progress.lesson_id)
        .bind(progress.read_state)
        .bind(&progress.last_anchor)
        .bind(&now)
        .execute(self.pool())
        .await?;
        self.tutorial_progress_row(user_id, &progress.tutorial_id)
            .await?
            .ok_or_else(|| StorageError::Internal("upsert 后读不到教程进度行".to_string()))
    }
}
