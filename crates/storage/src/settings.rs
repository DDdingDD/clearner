//! 设置表（架构 §12.2）：应用级 `app_settings` 与每用户 `user_settings`，都是白名单键 + 文本值。
//!
//! `app_settings` 只用三个键：`current_user_id`（最近活动档案）、`shutdown_clean`（上次是否正常退出）与
//! `toolchain_integrity`（最近一次通过 INS-003 (b) 级校验的记录，JSON 文本；结构由 application 定义）。
//! `user_settings` 按用户隔离（DAT-001/008），值统一存 JSON 文本；键的白名单与取值范围在 application 维护。

use crate::error::StorageError;
use crate::sqlite::{Storage, now_rfc3339};

pub const SETTING_CURRENT_USER: &str = "current_user_id";
pub const SETTING_SHUTDOWN_CLEAN: &str = "shutdown_clean";
/// 工具链完整性校验缓存（INS-003）：值为 application `IntegrityRecord` 的 JSON；不需要迁移。
pub const SETTING_TOOLCHAIN_INTEGRITY: &str = "toolchain_integrity";

/// 每用户设置键：编辑器字号（EDT-003），值为 JSON 整数文本，例如 `15`。
pub const USER_SETTING_FONT_SIZE: &str = "font_size";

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

    /// 最近一次通过工具链完整性校验的记录（JSON 文本，结构见 application `IntegrityRecord`）；
    /// 从未校验过为 `None`。应用版本 / 工具链变更后的失效判断在 application。
    pub async fn toolchain_integrity(&self) -> Result<Option<String>, StorageError> {
        self.get_setting(SETTING_TOOLCHAIN_INTEGRITY).await
    }

    pub async fn set_toolchain_integrity(&self, record_json: &str) -> Result<(), StorageError> {
        self.set_setting(SETTING_TOOLCHAIN_INTEGRITY, record_json)
            .await
    }

    /// 读某用户的一个设置键；无行为 `None`，由应用层补默认值。
    pub async fn get_user_setting(
        &self,
        user_id: &str,
        key: &str,
    ) -> Result<Option<String>, StorageError> {
        sqlx::query_scalar::<_, String>(
            "SELECT value FROM user_settings WHERE user_id = ? AND key = ?",
        )
        .bind(user_id)
        .bind(key)
        .fetch_optional(self.pool())
        .await
        .map_err(Into::into)
    }

    /// 写某用户的一个设置键（键名已由应用层按白名单校验）。
    pub async fn set_user_setting(
        &self,
        user_id: &str,
        key: &str,
        value: &str,
    ) -> Result<(), StorageError> {
        let now = now_rfc3339();
        sqlx::query(
            "INSERT INTO user_settings (user_id, key, value, updated_at) VALUES (?, ?, ?, ?) \
             ON CONFLICT(user_id, key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        )
        .bind(user_id)
        .bind(key)
        .bind(value)
        .bind(&now)
        .execute(self.pool())
        .await?;
        Ok(())
    }
}
