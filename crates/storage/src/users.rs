//! 用户档案（架构 §12.2 `users`）。显示名称可重复；代码目录只用不可变的 `user_id`。
//! 阶段 2(a) 补重命名 / 删除（USR-006）：重命名只改显示名称；删除是整用户事务 + 尽力清理目录。

use std::io;
use std::path::Path;

use serde::Serialize;
use sqlx::FromRow;

use crate::error::StorageError;
use crate::sqlite::{Storage, delete_where_user, now_rfc3339};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct UserRow {
    pub user_id: String,
    pub display_name: String,
    pub created_at: String,
    pub updated_at: String,
}

/// `delete_user` 的计数，供日志与测试断言。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DeleteUserReport {
    pub progress_removed: u32,
    pub summaries_removed: u32,
    pub tutorials_removed: u32,
    pub settings_removed: u32,
    pub attempts_removed: u32,
    pub drafts_removed: u32,
    /// 代码目录是否已不存在（本来就没有也算）；删除失败为 `false`，只记警告不回滚。
    pub code_dir_removed: bool,
    pub tmp_dir_removed: bool,
}

impl Storage {
    /// 新建档案。显示名称的校验（非空、长度）由应用层完成。
    pub async fn create_user(&self, display_name: &str) -> Result<UserRow, StorageError> {
        let now = now_rfc3339();
        let user_id = uuid::Uuid::new_v4().simple().to_string();
        sqlx::query(
            "INSERT INTO users (user_id, display_name, created_at, updated_at) VALUES (?, ?, ?, ?)",
        )
        .bind(&user_id)
        .bind(display_name)
        .bind(&now)
        .bind(&now)
        .execute(self.pool())
        .await?;
        Ok(UserRow {
            user_id,
            display_name: display_name.to_string(),
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub async fn get_user(&self, user_id: &str) -> Result<Option<UserRow>, StorageError> {
        sqlx::query_as::<_, UserRow>(
            "SELECT user_id, display_name, created_at, updated_at FROM users WHERE user_id = ?",
        )
        .bind(user_id)
        .fetch_optional(self.pool())
        .await
        .map_err(Into::into)
    }

    pub async fn list_users(&self) -> Result<Vec<UserRow>, StorageError> {
        sqlx::query_as::<_, UserRow>(
            "SELECT user_id, display_name, created_at, updated_at FROM users ORDER BY created_at, user_id",
        )
        .fetch_all(self.pool())
        .await
        .map_err(Into::into)
    }

    /// 重命名（USR-006 / 架构 §8.1）：只改 `display_name` 与 `updated_at`，不改 `user_id`、不移动数据、
    /// 不改 `created_at`（列表顺序不变）。名称校验在应用层；`user_id` 不存在返回 `None`。
    pub async fn rename_user(
        &self,
        user_id: &str,
        display_name: &str,
    ) -> Result<Option<UserRow>, StorageError> {
        let row: Option<UserRow> = sqlx::query_as(
            "UPDATE users SET display_name = ?, updated_at = ? WHERE user_id = ? \
             RETURNING user_id, display_name, created_at, updated_at",
        )
        .bind(display_name)
        .bind(now_rfc3339())
        .bind(user_id)
        .fetch_optional(self.pool())
        .await?;
        Ok(row)
    }

    /// 删除档案（USR-006 / 架构 §8.1）：单事务逐表删除并计数、最后删 `users` 行（外键级联是兜底）；
    /// 提交后**尽力**删除 `users/<uid>/` 与 `tmp/<uid>/`，失败只体现在报告里、不回滚。
    /// 「只能删非当前用户」「至少保留一个」「活动任务中拒绝」由应用层在协调区内保证，这里不重复判断。
    pub async fn delete_user(&self, user_id: &str) -> Result<DeleteUserReport, StorageError> {
        let mut tx = self.pool().begin().await?;
        let mut report = DeleteUserReport {
            progress_removed: delete_where_user(&mut tx, "problem_progress", user_id).await?,
            summaries_removed: delete_where_user(&mut tx, "submission_summaries", user_id).await?,
            tutorials_removed: delete_where_user(&mut tx, "tutorial_progress", user_id).await?,
            settings_removed: delete_where_user(&mut tx, "user_settings", user_id).await?,
            attempts_removed: delete_where_user(&mut tx, "quiz_attempts", user_id).await?,
            drafts_removed: delete_where_user(&mut tx, "quiz_drafts", user_id).await?,
            ..DeleteUserReport::default()
        };
        sqlx::query("DELETE FROM users WHERE user_id = ?")
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;

        report.code_dir_removed = remove_dir_if_exists(&self.user_root(user_id));
        report.tmp_dir_removed = remove_dir_if_exists(&self.tmp_root(user_id));
        Ok(report)
    }
}

/// 尽力删除目录：不存在视为已删；其它失败记警告并返回 `false`（数据库行已删，不回滚）。
fn remove_dir_if_exists(dir: &Path) -> bool {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => true,
        Err(err) if err.kind() == io::ErrorKind::NotFound => true,
        Err(err) => {
            tracing::warn!(dir = %dir.display(), error = %err, "删除用户目录失败（数据库行已删除）");
            false
        }
    }
}
