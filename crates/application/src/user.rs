//! 用户档案（架构 §9.3、§12.2 `users`）：建档、重命名、档案列表、「当前用户」与请求身份校验。

use std::sync::Arc;

use judge_core::{OperationError, OperationErrorCode};
use serde::Serialize;
use storage::{Storage, UserRow};

use crate::code::UserContext;
use crate::session::{Coordination, SessionRing};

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

/// 显示名称规则（建档与重命名共用）：去首尾空白后非空且 ≤ [`DISPLAY_NAME_MAX_CHARS`]，返回规范化后的名称。
/// 21 码闭集里没有「参数非法」码，校验失败归入 `INTERNAL_ERROR` 并在 `detail` 说明。
pub(crate) fn validate_display_name(display_name: &str) -> Result<String, OperationError> {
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
    Ok(name.to_string())
}

#[derive(Debug, Clone)]
pub struct UserService {
    storage: Arc<Storage>,
    session: SessionRing,
    coordination: Coordination,
}

impl UserService {
    pub fn new(storage: Arc<Storage>, session: SessionRing, coordination: Coordination) -> Self {
        Self {
            storage,
            session,
            coordination,
        }
    }

    /// 建档：显示名称经 [`validate_display_name`] 规范化。
    /// 建档即切为当前用户，所以在协调区读锁内进行（与切换用户互斥）。
    pub async fn create(&self, display_name: &str) -> Result<UserSummary, OperationError> {
        let name = validate_display_name(display_name)?;
        let _coordination = self.coordination.read().await;
        let row = self.storage.create_user(&name).await?;
        self.set_current(&row.user_id).await?;
        Ok(row.into())
    }

    /// 重命名（USR-006 / 架构 §8.1）：不改 `user_id`、不动数据归属、不改当前用户。
    /// 目标不存在 → `CONTENT_NOT_FOUND{userId}`。锁由调用方（`account::rename_user`）持有。
    pub async fn rename(
        &self,
        user_id: &str,
        display_name: &str,
    ) -> Result<UserSummary, OperationError> {
        let name = validate_display_name(display_name)?;
        let row = self
            .storage
            .rename_user(user_id, &name)
            .await?
            .ok_or_else(|| crate::problems::not_found("userId", user_id))?;
        Ok(row.into())
    }

    /// 全部档案，按建档时间排序（USR-005 的切换列表）。
    pub async fn list(&self, ctx: &UserContext) -> Result<Vec<UserSummary>, OperationError> {
        self.check_session(ctx).await?;
        Ok(self
            .storage
            .list_users()
            .await?
            .into_iter()
            .map(Into::into)
            .collect())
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

    /// 请求身份校验（架构 §7.3）：`sessionId` 必须是本进程**当前**的，`userId` 必须是真实档案。
    /// 所有带 `userContext` 的服务共用这一处实现；两种失效都归 `SESSION_EXPIRED`。
    pub async fn check_session(&self, ctx: &UserContext) -> Result<(), OperationError> {
        if !self.session.is_current(&ctx.session_id) {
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
