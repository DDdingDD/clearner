//! Tauri 命令（架构 §9.1 末）：只做参数转换 → 调 application → 返回 DTO，不含判题分类逻辑。
//! 参数按 Tauri 约定自动 camelCase ↔ `snake_case`；错误原样返回 `OperationError`，
//! 前端只按 `code` 分支、不解析 `message`（§8.5）。

use application::{
    BootContext, CancelOutcome, CodeRow, CodeSnapshot, CurrentJudge, SaveCodeRequest,
    StartJudgeResult, UserContext, UserSummary, boot_context,
};
use judge_core::{OperationError, protocol::JudgeMode};
use tauri::{AppHandle, State};

use crate::dto::StartupMetrics;
use crate::state::AppState;
use crate::{events, window};

#[tauri::command]
pub async fn get_boot_context(state: State<'_, AppState>) -> Result<BootContext, OperationError> {
    let context = boot_context(&state.services, env!("CARGO_PKG_VERSION")).await?;
    // 冷启动分段：main 入口 → setup（含 DB 迁移）→ 首个 IPC 返回（NFR-PERF-002）。
    tracing::info!(
        elapsed_ms = state.app_started.elapsed().as_millis(),
        "boot_context 已返回"
    );
    Ok(context)
}

#[tauri::command]
pub async fn create_user(
    state: State<'_, AppState>,
    display_name: String,
) -> Result<UserSummary, OperationError> {
    let user = state.services.users.create(&display_name).await?;
    tracing::info!(user_id = %user.user_id, "用户已建档");
    Ok(user)
}

#[tauri::command]
pub async fn load_code(
    state: State<'_, AppState>,
    user_context: UserContext,
    problem_id: String,
) -> Result<CodeSnapshot, OperationError> {
    state.services.code.load(&user_context, &problem_id).await
}

#[tauri::command]
pub async fn save_code(
    state: State<'_, AppState>,
    user_context: UserContext,
    problem_id: String,
    source: String,
    generation: i64,
    revision: i64,
) -> Result<CodeRow, OperationError> {
    state
        .services
        .code
        .save(
            &user_context,
            &SaveCodeRequest {
                problem_id,
                source,
                generation,
                revision,
            },
        )
        .await
}

/// 参数保持平铺：Tauri 把 invoke 载荷的每个顶层键映射到一个命令参数（§8.3 的扁平形状），
/// 因此这里的参数个数由线上形状决定，不另行打包。
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn start_judge(
    app: AppHandle,
    state: State<'_, AppState>,
    user_context: UserContext,
    problem_id: String,
    mode: JudgeMode,
    source: String,
    generation: i64,
    revision: i64,
) -> Result<StartJudgeResult, OperationError> {
    let request = application::StartJudgeRequest {
        problem_id,
        mode,
        source,
        generation,
        revision,
    };
    let result = state
        .services
        .judges
        .start(&user_context, request, events::judge_sink(&app))
        .await?;
    tracing::info!(task_id = %result.task_id, mode = ?result.mode, "判题任务已受理");
    Ok(result)
}

#[tauri::command]
pub async fn cancel_judge(
    state: State<'_, AppState>,
    user_context: UserContext,
    task_id: String,
) -> Result<CancelOutcome, OperationError> {
    state.services.judges.cancel(&user_context, &task_id).await
}

#[tauri::command]
pub async fn get_current_judge(
    state: State<'_, AppState>,
    user_context: UserContext,
) -> Result<CurrentJudge, OperationError> {
    state.services.judges.current(&user_context).await
}

#[tauri::command]
pub async fn confirm_close(app: AppHandle, attempt_id: String) -> Result<(), OperationError> {
    window::confirm_close(&app, &attempt_id).await
}

#[tauri::command]
pub async fn cancel_close(
    app: AppHandle,
    attempt_id: String,
    reason: String,
) -> Result<(), OperationError> {
    window::cancel_close(&app, &attempt_id, &reason)
}

/// 前端启动打点只进日志（NFR-PERF-002 度量），不回传数据。
#[tauri::command]
pub fn report_startup(metrics: StartupMetrics) {
    let StartupMetrics {
        phase,
        elapsed_ms,
        detail,
    } = metrics;
    tracing::info!(
        phase = %phase,
        elapsed_ms,
        detail = ?detail,
        "前端启动打点"
    );
}
