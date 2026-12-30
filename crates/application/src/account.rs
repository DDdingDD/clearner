//! 档案级操作：切换用户、清空学习进度（阶段 1(c)）、重命名与删除档案（阶段 2(a)）
//! （SRS USR-004/005/006、DAT-003/004；架构 §8.1、§9.3、§12.3 #7）。
//!
//! 切换 / 清空都返回完整的 [`BootContext`]（新 `sessionId` 在内）：前端与 `SESSION_EXPIRED` 重引导共用
//! 一条 `applyBootContext` 路径。以自由函数提供、与 [`boot_context`] 同构，避免服务之间出现 `Arc` 循环。
//!
//! 顺序：关闸 → 协调区**写锁** → 会话 → 判题空闲（否则 `USER_SWITCH_BLOCKED`：当前上下文照常可用、
//! 不写任何数据）→ 写库 → 轮换会话 → 组装 `BootContext`。取消判题后须等任务终态落库（`Idle`）才能切换。
//! 轮换与组装在同一把写锁内完成：返回的 `sessionId` 一定是当前值。
//!
//! 重命名 / 删除（USR-006）**不轮换会话**：当前用户与 `sessionId` 都不变，前端只按返回值更新列表。

use judge_core::{OperationError, OperationErrorCode};
use serde_json::json;

use crate::boot::{AppServices, BootContext, boot_context};
use crate::code::UserContext;
use crate::problems::not_found;
use crate::user::UserSummary;

/// 切换当前用户（USR-005）。目标用户不存在 → `CONTENT_NOT_FOUND{userId}`，当前用户与会话都不变。
pub async fn switch_user(
    services: &AppServices,
    ctx: &UserContext,
    user_id: &str,
    app_version: &str,
) -> Result<BootContext, OperationError> {
    services.gate.check()?;
    let _coordination = services.coordination.write().await;
    services.users.check_session(ctx).await?;
    ensure_judge_idle(services).await?;
    if !services.users.exists(user_id).await? {
        return Err(not_found("userId", user_id));
    }
    services.users.set_current(user_id).await?;
    services.session.rotate();
    tracing::info!(from = %ctx.user_id, to = %user_id, "切换用户");
    boot_context(services, app_version).await
}

/// 清空当前用户的学习进度（DAT-003/004；架构 §12.3 #7）：事务内重置 `problem_progress` 的完成事实并
/// 推进 generation / revision、删除摘要 / 教程进度 / 测验成绩与草稿；代码文件与每用户设置保留；
/// 内存里的上一份判题报告同时丢弃（否则 `get_judge_result` 仍能查到清空前的结果）。
/// 成功后会话轮换：清空前排队的保存先因旧会话被拒，即使带着新会话也会因 generation 不匹配被拒。
pub async fn clear_progress(
    services: &AppServices,
    ctx: &UserContext,
    app_version: &str,
) -> Result<BootContext, OperationError> {
    services.gate.check()?;
    let _coordination = services.coordination.write().await;
    services.users.check_session(ctx).await?;
    ensure_judge_idle(services).await?;
    let report = services.storage.clear_user_progress(&ctx.user_id).await?;
    // 摘要已删，内存里那份上一报告也不能再被当作「本进程最近一次结果」查到。
    services.judges.forget_last_report().await;
    tracing::info!(
        user_id = %ctx.user_id,
        problems_reset = report.problems_reset,
        summaries_removed = report.summaries_removed,
        tutorials_removed = report.tutorials_removed,
        attempts_removed = report.attempts_removed,
        drafts_removed = report.drafts_removed,
        "已清空学习进度"
    );
    services.session.rotate();
    boot_context(services, app_version).await
}

/// 判题进行中（`Active` / `Cancelling`）一律拒绝：不能让判题任务的收尾写进另一个用户名下。
async fn ensure_judge_idle(services: &AppServices) -> Result<(), OperationError> {
    if services.judges.is_idle().await {
        return Ok(());
    }
    Err(
        OperationError::from_code(OperationErrorCode::UserSwitchBlocked)
            .with_detail(json!({ "reason": "judge-active" })),
    )
}

/// 重命名档案（USR-006，架构 §8.1）：不改变 `userId` 与数据归属，当前用户改名后 `sessionId` 不变。
/// 顺序：`gate.check` → 协调区**读锁** → `check_session` → 名称校验 → 落库；目标不存在 → `CONTENT_NOT_FOUND{userId}`。
pub async fn rename_user(
    services: &AppServices,
    ctx: &UserContext,
    user_id: &str,
    display_name: &str,
) -> Result<UserSummary, OperationError> {
    services.gate.check()?;
    let _coordination = services.coordination.read().await;
    services.users.check_session(ctx).await?;
    let summary = services.users.rename(user_id, display_name).await?;
    tracing::info!(user_id, display_name = %summary.display_name, "重命名档案");
    Ok(summary)
}

/// 删除档案（USR-006，架构 §8.1）：只能删**非当前**档案，至少保留一个，判题进行中拒绝。
///
/// 顺序：`gate.check` → 协调区**写锁**（与切换的 `exists → set_current` 互斥，且让 `ensure_judge_idle`
/// 与 `start_judge` 的读锁原子）→ `check_session` → 判题空闲 → 当前用户 / 最后一个档案 → 存在性
/// → `storage.delete_user`（单事务 + 尽力清目录）→ 返回剩余档案。
/// 当前用户与 `sessionId` 不变；`USER_DELETE_BLOCKED` 只用于两条不可重试的限制，
/// 「判题进行中」复用 `USER_SWITCH_BLOCKED{reason: judge-active}`（取消后可重试）。
pub async fn delete_user(
    services: &AppServices,
    ctx: &UserContext,
    user_id: &str,
) -> Result<Vec<UserSummary>, OperationError> {
    services.gate.check()?;
    let _coordination = services.coordination.write().await;
    services.users.check_session(ctx).await?;
    ensure_judge_idle(services).await?;
    if user_id == ctx.user_id {
        return Err(delete_blocked("current-user"));
    }
    let remaining = services.storage.list_users().await?;
    if remaining.len() <= 1 {
        return Err(delete_blocked("last-profile"));
    }
    if !services.users.exists(user_id).await? {
        return Err(not_found("userId", user_id));
    }
    let report = services.storage.delete_user(user_id).await?;
    tracing::info!(
        user_id,
        progress_removed = report.progress_removed,
        summaries_removed = report.summaries_removed,
        tutorials_removed = report.tutorials_removed,
        settings_removed = report.settings_removed,
        attempts_removed = report.attempts_removed,
        drafts_removed = report.drafts_removed,
        code_dir_removed = report.code_dir_removed,
        tmp_dir_removed = report.tmp_dir_removed,
        "已删除档案"
    );
    Ok(services
        .storage
        .list_users()
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

fn delete_blocked(reason: &str) -> OperationError {
    OperationError::from_code(OperationErrorCode::UserDeleteBlocked)
        .with_detail(json!({ "reason": reason }))
}
