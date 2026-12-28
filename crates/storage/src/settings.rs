//! 应用级设置（架构 §12.2 `app_settings`）：白名单键 + 文本值。
//!
//! 阶段 0(b) 只用两个键：`current_user_id`（最近活动档案）与 `shutdown_clean`（上次是否正常退出）。

use crate::error::StorageError;
use crate::sqlite::Storage;

pub const SETTING_CURRENT_USER: &str = "current_user_id";
pub const SETTING_SHUTDOWN_CLEAN: &str = "shutdown_clean";

impl Storage {
    async fn get_setting(&self, key: &str) -> Result<Option<String>, StorageError> {
        sqlx::query_scalar::<_, String>("SELECT value FROM app_settings WHERE key = ?")
            .bind(key)
            .fetch_optional(self.pool())
            .await
            .map_err(Into::into)
    }

    async fn set_setting(&self, key: &str, value: &str) -> Result<(), StorageError> {
        sqlx::query("INSERT INTO app_settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
            .bind(key)
            .bind(value)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// 最近活动档案；首次启动为 `None`（`get_boot_context` 据此返回 `needsProfile`）。
    pub async fn current_user_id(&self) -> Result<Option<String>, StorageError> {
        self.get_setting(SETTING_CURRENT_USER).await
    }

    pub async fn set_current_user(&self, user_id: &str) -> Result<(), StorageError> {
        self.set_setting(SETTING_CURRENT_USER, user_id).await
    }

    /// 写入关闭标记：`clean=false` 表示异常退出，下次启动要提示并做清扫（架构 §9.2）。
    pub async fn set_shutdown_marker(&self, clean: bool) -> Result<(), StorageError> {
        self.set_setting(SETTING_SHUTDOWN_CLEAN, if clean { "true" } else { "false" })
            .await
    }

    /// 读取并清除关闭标记；`None` 表示从未写入（首次启动或升级前）。
    pub async fn take_shutdown_marker(&self) -> Result<Option<bool>, StorageError> {
        let value = self.get_setting(SETTING_SHUTDOWN_CLEAN).await?;
        if value.is_some() {
            sqlx::query("DELETE FROM app_settings WHERE key = ?")
                .bind(SETTING_SHUTDOWN_CLEAN)
                .execute(self.pool())
                .await?;
        }
        Ok(value.map(|v| v == "true"))
    }
}
