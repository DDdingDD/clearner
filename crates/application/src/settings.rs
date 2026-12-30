//! 每用户设置（SRS EDT-003、DAT-001/008；架构 §8.1 `getSettings` / `setSettings`）。
//!
//! 阶段 1(b) 只有编辑器字号一个可写键：白名单由 [`SettingsPatch`] 的字段决定，其它键既不接收也不落库。
//! 值以 JSON 整数文本存 `user_settings`。21 码闭集里没有「参数非法」码：越界归 `INTERNAL_ERROR`
//! 并在 `detail` 说明（与 `user.rs` 的建档校验一致）。

use std::sync::Arc;

use judge_core::{OperationError, OperationErrorCode};
use serde::Serialize;
use storage::{Storage, USER_SETTING_FONT_SIZE};

use crate::code::UserContext;
use crate::session::Coordination;
use crate::user::UserService;

/// 字号取值范围（px）；默认值与 `CodeEditor` 的初始字号一致。
pub const FONT_SIZE_MIN: u32 = 12;
pub const FONT_SIZE_MAX: u32 = 28;
pub const FONT_SIZE_DEFAULT: u32 = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserSettings {
    pub font_size: u32,
}

/// `None` 表示该项不改。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SettingsPatch {
    pub font_size: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct SettingsService {
    storage: Arc<Storage>,
    users: Arc<UserService>,
    coordination: Coordination,
}

impl SettingsService {
    pub fn new(storage: Arc<Storage>, users: Arc<UserService>, coordination: Coordination) -> Self {
        Self {
            storage,
            users,
            coordination,
        }
    }

    pub async fn get(&self, ctx: &UserContext) -> Result<UserSettings, OperationError> {
        self.users.check_session(ctx).await?;
        Ok(UserSettings {
            font_size: self.font_size(&ctx.user_id).await?,
        })
    }

    /// 只改 `patch` 里 `Some` 的项；越界不写入。写前取协调区读锁（与切换用户互斥）。
    pub async fn update(
        &self,
        ctx: &UserContext,
        patch: &SettingsPatch,
    ) -> Result<UserSettings, OperationError> {
        let _coordination = self.coordination.read().await;
        self.users.check_session(ctx).await?;
        if let Some(size) = patch.font_size {
            if !(FONT_SIZE_MIN..=FONT_SIZE_MAX).contains(&size) {
                return Err(OperationError::from_code(OperationErrorCode::InternalError)
                    .with_detail(serde_json::json!({
                        "reason": "invalid-font-size",
                        "value": size,
                        "min": FONT_SIZE_MIN,
                        "max": FONT_SIZE_MAX,
                    })));
            }
            self.storage
                .set_user_setting(&ctx.user_id, USER_SETTING_FONT_SIZE, &size.to_string())
                .await?;
        }
        Ok(UserSettings {
            font_size: self.font_size(&ctx.user_id).await?,
        })
    }

    /// 缺行 → 默认值；库里的值非法（手工改库）→ 记警告并按默认值，不让一个设置项拖垮设置页。
    async fn font_size(&self, user_id: &str) -> Result<u32, OperationError> {
        let Some(text) = self
            .storage
            .get_user_setting(user_id, USER_SETTING_FONT_SIZE)
            .await?
        else {
            return Ok(FONT_SIZE_DEFAULT);
        };
        match text.parse::<u32>() {
            Ok(size) if (FONT_SIZE_MIN..=FONT_SIZE_MAX).contains(&size) => Ok(size),
            _ => {
                tracing::warn!(value = %text, "字号设置非法，按默认值处理");
                Ok(FONT_SIZE_DEFAULT)
            }
        }
    }
}
