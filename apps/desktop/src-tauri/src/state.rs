//! Tauri state：服务句柄、关闭握手状态与日志刷盘守卫。

use std::sync::{Arc, Mutex};
use std::time::Instant;

use application::AppServices;
use tracing_appender::non_blocking::WorkerGuard;

/// 一次关闭尝试；`id` 贯穿 `close-requested` → `confirm_close` / `cancel_close`。
#[derive(Debug, Clone)]
pub struct CloseAttempt {
    pub id: String,
    pub started_at: Instant,
}

pub struct AppState {
    pub services: Arc<AppServices>,
    /// `main()` 入口时刻（由 `run()` 传入），用于冷启动分段计时（NFR-PERF-002）。
    pub app_started: Instant,
    close: Mutex<Option<CloseAttempt>>,
    /// 非阻塞日志的刷盘线程句柄；drop 时等待缓冲写完。退出前必须显式 drop（`flush_logs`）。
    log_guard: Mutex<Option<WorkerGuard>>,
}

impl AppState {
    pub fn new(services: Arc<AppServices>, log_guard: WorkerGuard, app_started: Instant) -> Self {
        Self {
            services,
            app_started,
            close: Mutex::new(None),
            log_guard: Mutex::new(Some(log_guard)),
        }
    }

    /// 开始（或复用）本次关闭尝试：同一时刻只有一个 attempt。
    pub fn begin_close(&self) -> CloseAttempt {
        let mut current = self.close.lock().expect("close 锁被毒化");
        current
            .get_or_insert_with(|| CloseAttempt {
                id: uuid::Uuid::new_v4().simple().to_string(),
                started_at: Instant::now(),
            })
            .clone()
    }

    /// 结束与 `attempt_id` 匹配的关闭尝试；不匹配返回 `false`（重复 / 过期的确认）。
    pub fn take_close(&self, attempt_id: &str) -> bool {
        let mut current = self.close.lock().expect("close 锁被毒化");
        if current.as_ref().is_some_and(|a| a.id == attempt_id) {
            *current = None;
            true
        } else {
            false
        }
    }

    /// 该 attempt 是否仍在等待前端响应。
    pub fn is_close_pending(&self, attempt_id: &str) -> bool {
        self.close
            .lock()
            .expect("close 锁被毒化")
            .as_ref()
            .is_some_and(|a| a.id == attempt_id)
    }

    /// 退出前刷盘：drop `WorkerGuard` 会等待非阻塞 writer 把缓冲写完。
    pub fn flush_logs(&self) {
        if let Some(guard) = self.log_guard.lock().expect("log_guard 锁被毒化").take() {
            drop(guard);
        }
    }
}
