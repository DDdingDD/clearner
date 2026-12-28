//! 用户档案（架构 §12.2 `users`）。显示名称可重复；代码目录只用不可变的 `user_id`。

use serde::Serialize;
use sqlx::FromRow;

use crate::error::StorageError;
use crate::sqlite::{Storage, now_rfc3339};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct UserRow {
    pub user_id: String,
    pub display_name: String,
    pub created_at: String,
    pub updated_at: String,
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
}
