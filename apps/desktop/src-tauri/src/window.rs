//! 关闭握手（架构 §9.2、SRS 5.3；TBD-22 的结论）：关闭决定权唯一在 Rust 侧。
//!
//! `CloseRequested` → `prevent_close` → `close-requested{attemptId}` → 前端 `flushAll`
//! → `confirm_close`（退出）/ `cancel_close`（窗口保留）；前端 8 s 未响应则按未正常关闭退出。
//! 不要再在前端接 `onCloseRequested`，否则会出现两个决策者。

use std::time::Duration;

use judge_core::{OperationError, OperationErrorCode};
use tauri::{AppHandle, Manager};

use crate::events;
use crate::state::AppState;
use application::{begin_shutdown, mark_shutdown};

/// 前端未响应 `close-requested` 时的兜底预算（架构 §9.2）。
pub const CLOSE_BUDGET: Duration = Duration::from_secs(8);

/// 第二实例启动：聚焦主窗口（INS-007）。单实例插件保证此时不会有第二个进程打开数据库。
pub fn focus_main(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        tracing::warn!("未找到 main 窗口，无法聚焦");
        return;
    };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

/// 窗口 `CloseRequested`：拦下关闭，等前端刷新保存队列；同一时刻只有一个 attempt。
pub fn begin_close(app: &AppHandle) {
    let attempt = app.state::<AppState>().begin_close();
    tracing::info!(attempt_id = %attempt.id, "请求关闭：等待前端刷新保存队列");
    events::emit_close_requested(app, &attempt.id);

    let handle = app.clone();
    let attempt_id = attempt.id;
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(CLOSE_BUDGET).await;
        if !handle.state::<AppState>().is_close_pending(&attempt_id) {
            return;
        }
        tracing::warn!(attempt_id = %attempt_id, "关闭握手超时：前端未响应，按未正常关闭退出");
        finish(&handle, false).await;
    });
}

/// 前端确认：关闸 → 取消运行中任务（≤ `CANCEL_GRACE`）→ 写 clean 标记 → 刷日志 → 退出。
pub async fn confirm_close(app: &AppHandle, attempt_id: &str) -> Result<(), OperationError> {
    if !app.state::<AppState>().take_close(attempt_id) {
        return Err(no_attempt());
    }
    tracing::info!(attempt_id, "前端确认关闭");
    finish(app, true).await;
    Ok(())
}

/// 前端报告保存失败等：中止关闭，窗口与内容保留。
pub fn cancel_close(app: &AppHandle, attempt_id: &str, reason: &str) -> Result<(), OperationError> {
    if !app.state::<AppState>().take_close(attempt_id) {
        return Err(no_attempt());
    }
    tracing::info!(attempt_id, reason, "关闭已中止");
    Ok(())
}

fn no_attempt() -> OperationError {
    OperationError::from_code(OperationErrorCode::InternalError)
        .with_detail(serde_json::json!({ "reason": "no-close-attempt" }))
}

/// 真正退出。调用后进程即结束，不会再回到事件循环。
async fn finish(app: &AppHandle, clean: bool) {
    let services = app.state::<AppState>().services.clone();
    let report = begin_shutdown(&services).await;
    if let Err(err) = mark_shutdown(&services.storage, clean).await {
        tracing::error!(code = %err.code, "写关闭标记失败");
    }
    tracing::info!(
        clean,
        cancelled_task_id = ?report.cancelled_task_id,
        timed_out = report.timed_out,
        "关闭完成，退出"
    );
    app.state::<AppState>().flush_logs();
    app.exit(0);
}
