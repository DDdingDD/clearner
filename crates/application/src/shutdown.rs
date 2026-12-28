//! 关闭闸门与关闭流程（架构 §9.2、SRS 5.3；TBD-22）。
//!
//! 关闭决定权唯一在 Rust 侧：`begin_shutdown` 之后新的保存 / 判题请求一律拒绝；
//! `abort_shutdown` 重新放行。桌面层 0(b) 的关闭握手只在 `confirm_close` 里（即真正退出前）
//! 关闸，`cancel_close` 发生在关闸之前，因此不调用 `abort_shutdown`；它留给阶段 1 可能的
//! 「先关闸再等前端确认」流程，现由集成测试覆盖。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use judge_core::{OperationError, OperationErrorCode};
use storage::Storage;

use crate::boot::AppServices;

/// 关闭中拒绝新请求的原因码（21 码闭集里没有「关闭中」，归入 `INTERNAL_ERROR` 并在 `detail` 说明）。
pub const SHUTTING_DOWN_REASON: &str = "shutting-down";

/// 等待运行中任务响应取消的上限（架构 §9.2：5 s）。
pub const CANCEL_GRACE: Duration = Duration::from_secs(5);

/// 全局关闭闸门；`CodeService` 与 `JudgeManager` 共享同一个实例。
#[derive(Debug, Default)]
pub struct ShutdownGate {
    shutting_down: AtomicBool,
}

impl ShutdownGate {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::SeqCst)
    }

    fn set(&self, value: bool) {
        self.shutting_down.store(value, Ordering::SeqCst);
    }

    /// 关闭中返回 `INTERNAL_ERROR{reason:"shutting-down"}`。
    pub fn check(&self) -> Result<(), OperationError> {
        if self.is_shutting_down() {
            return Err(OperationError::from_code(OperationErrorCode::InternalError)
                .with_detail(serde_json::json!({ "reason": SHUTTING_DOWN_REASON })));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShutdownReport {
    /// 关闭时仍在运行、已被请求取消的任务。
    pub cancelled_task_id: Option<String>,
    /// 等待取消超过 `CANCEL_GRACE`：已登记 `pending_cleanup`。
    pub timed_out: bool,
}

/// 开始关闭：关闸 → 取消运行中任务 → 最多等 `CANCEL_GRACE`。
pub async fn begin_shutdown(services: &AppServices) -> ShutdownReport {
    services.gate.set(true);
    services.judges.begin_shutdown().await
}

/// 前端取消了关闭：重新放行。已被取消的任务不可恢复，会以 `CANCELLED` 结束。
pub fn abort_shutdown(services: &AppServices) {
    services.gate.set(false);
}

/// 写关闭标记（架构 §12.2 `shutdown_clean`）。
pub async fn mark_shutdown(storage: &Storage, clean: bool) -> Result<(), OperationError> {
    storage.set_shutdown_marker(clean).await?;
    Ok(())
}
