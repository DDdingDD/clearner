//! 事件名与转发（架构 §8.4、§9.2）。

use std::sync::Arc;

use judge_core::protocol::JudgeEvent;
use judge_core::service::EventSink;
use tauri::{AppHandle, Emitter};

use crate::dto::CloseRequestedPayload;

/// 判题事件：载荷是 `JudgeEvent` 原样序列化（`type` 为 `PascalCase` 判别字段）。
pub const JUDGE_EVENT: &str = "judge-event";
/// 关闭握手第一步：载荷 `{ attemptId }`。
pub const CLOSE_REQUESTED: &str = "close-requested";
/// 工具链自检结果：载荷是 `application::ToolchainStatus`。
pub const TOOLCHAIN_STATUS: &str = "toolchain-status";

/// 把 `judge-core` 事件转发到前端的 sink；每次判题一个新的闭包即可。
pub fn judge_sink(app: &AppHandle) -> Arc<dyn EventSink> {
    let app = app.clone();
    Arc::new(move |event: &JudgeEvent| {
        // 隐藏用例的 I/O 字段在 judge-core 序列化时已省略（CLAUDE.md「不可破坏的判题契约」），这里不改载荷。
        if let Err(err) = app.emit(JUDGE_EVENT, event) {
            tracing::warn!(error = %err, "转发判题事件失败");
        }
    })
}

pub fn emit_close_requested(app: &AppHandle, attempt_id: &str) {
    if let Err(err) = app.emit(
        CLOSE_REQUESTED,
        CloseRequestedPayload {
            attempt_id: attempt_id.to_string(),
        },
    ) {
        tracing::error!(error = %err, "转发关闭请求失败");
    }
}

pub fn emit_toolchain_status(app: &AppHandle, status: &application::ToolchainStatus) {
    if let Err(err) = app.emit(TOOLCHAIN_STATUS, status) {
        tracing::warn!(error = %err, "转发工具链状态失败");
    }
}
