//! 用户档案（架构 §9.3、§12.2 `users`）：建档与「当前用户」。

use std::sync::Arc;

use judge_core::{OperationError, OperationErrorCode};
use serde::Serialize;
use storage::{Storage, UserRow};

use crate::code::UserContext;

/// 显示名称长度上限（按字符计）。
pub const DISPLAY_NAME_MAX_CHARS: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserSummary {
    pub user_id: String,
    pub display_name: String,
}

impl From<UserRow> for UserSummary {
    fn from(row: UserRow) -> Self {
        Self {
            user_id: row.user_id,
            display_name: row.display_name,
        }
    }
}

#[derive(Debug, Clone)]
pub struct UserService {
    storage: Arc<Storage>,
}

impl UserService {
    pub fn new(storage: Arc<Storage>) -> Self {
        Self { storage }
    }

    /// 建档：显示名称去首尾空白后不能为空且不超过 [`DISPLAY_NAME_MAX_CHARS`]。
    /// 21 码闭集里没有「参数非法」码，校验失败归入 `INTERNAL_ERROR` 并在 `detail` 说明。
    pub async fn create(&self, display_name: &str) -> Result<UserSummary, OperationError> {
        let name = display_name.trim();
        let count = name.chars().count();
        if count == 0 || count > DISPLAY_NAME_MAX_CHARS {
            return Err(
                OperationError::from_code(OperationErrorCode::InternalError).with_detail(
                    serde_json::json!({
                        "reason": "invalid-display-name",
                        "charCount": count,
                        "maxChars": DISPLAY_NAME_MAX_CHARS,
                    }),
                ),
            );
        }
        let row = self.storage.create_user(name).await?;
        self.set_current(&row.user_id).await?;
        Ok(row.into())
    }

    /// 当前用户；首次启动为 `None`（前端据此切到建档页）。
    pub async fn current(&self) -> Result<Option<UserSummary>, OperationError> {
        let Some(user_id) = self.storage.current_user_id().await? else {
            return Ok(None);
        };
        Ok(self.storage.get_user(&user_id).await?.map(Into::into))
    }

    pub async fn set_current(&self, user_id: &str) -> Result<(), OperationError> {
        self.storage.set_current_user(user_id).await?;
        Ok(())
    }

    /// 校验 `userId` 存在；不存在视为会话失效（档案被删除等）。
    pub async fn exists(&self, user_id: &str) -> Result<bool, OperationError> {
        Ok(self.storage.get_user(user_id).await?.is_some())
    }

    /// 请求身份校验（架构 §7.3）：`sessionId` 必须是本进程的，`userId` 必须是真实档案。
    /// 所有带 `userContext` 的服务共用这一处实现；两种失效都归 `SESSION_EXPIRED`。
    pub async fn check_session(
        &self,
        ctx: &UserContext,
        session_id: &str,
    ) -> Result<(), OperationError> {
        if ctx.session_id != session_id {
            return Err(OperationError::from_code(
                OperationErrorCode::SessionExpired,
            ));
        }
        if !self.exists(&ctx.user_id).await? {
            return Err(
                OperationError::from_code(OperationErrorCode::SessionExpired)
                    .with_detail(serde_json::json!({ "reason": "user-not-found" })),
            );
        }
        Ok(())
    }
}
