//! 判题任务管理器（架构 §9.2 Task Manager、§8.2 判题链路）。
//!
//! 全局单任务：`Idle → Active → Idle`。取消进入 `Cancelling` 并起 `CANCEL_GRACE` 看门狗；
//! 超时则以 `SYSTEM_ERROR{CLEANUP_TIMEOUT}` 合成收尾、把任务目录登记到 `pending_cleanup`
//! （§9.2 规则 12）。任务总墙钟 60 s 由 `JudgeService::run` 内部保证，这里不重复实现。
//!
//! 判题前保存走 [`CodeService::save`]：同一题的保存与判题共用 `(userId, problemId)` 临界区。

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use judge_core::protocol::{
    CaseResult, JudgeEvent, JudgeMode, JudgeReport, JudgeRequest, JudgeStage, PROTOCOL_VERSION,
    TaskStatus,
};
use judge_core::service::{EventSink, JudgeService};
use judge_core::{OperationError, OperationErrorCode, ResourceLimits, SystemErrorCode};
use serde::{Deserialize, Serialize};
use storage::{CodeRow, Storage};
use tokio_util::sync::CancellationToken;

use crate::builtin_problem::{BuiltinProblems, CONTENT_VERSION, MEMORY_LIMIT_BYTES};
use crate::clock::now_rfc3339;
use crate::code::{CodeService, SaveCodeRequest, UserContext};
use crate::shutdown::{CANCEL_GRACE, ShutdownGate, ShutdownReport};
use crate::toolchain;

/// 判题任务的异步体；由 [`Spawner`] 派发。桌面层注入 `tauri::async_runtime::spawn`。
pub type TaskFuture = Pin<Box<dyn Future<Output = ()> + Send>>;
pub type Spawner = Arc<dyn Fn(TaskFuture) + Send + Sync>;

/// 默认派发器：tokio（`#[tokio::test]` 使用）。
pub fn tokio_spawner() -> Spawner {
    Arc::new(|future: TaskFuture| {
        tokio::spawn(future);
    })
}

/// 按用户构造判题服务（每用户一个 `tmp/<userId>` 根，架构 §12.1）。
pub type ServiceFactory =
    Arc<dyn Fn(&str) -> Result<Arc<JudgeService>, OperationError> + Send + Sync>;

/// 桌面端注入的资源上限（SRS 7.7）：协议默认值 + 256 MiB 内存上限。
pub fn limits() -> ResourceLimits {
    ResourceLimits {
        memory_limit_bytes: Some(MEMORY_LIMIT_BYTES),
        ..ResourceLimits::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskPhase {
    Compiling,
    Running,
    Cancelling,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveTask {
    pub task_id: String,
    pub problem_id: String,
    pub mode: JudgeMode,
    pub started_at: String,
    pub phase: TaskPhase,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrentJudge {
    pub task: Option<ActiveTask>,
    /// 上一任务的报告（仅 `Idle` 时可见）；0(b) 只存内存，不落 `submission_summaries`。
    pub last_report: Option<JudgeReport>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartJudgeRequest {
    pub problem_id: String,
    pub mode: JudgeMode,
    /// 本次请求的编辑器文本；后端不读磁盘上的旧文件（ADR-017）。
    pub source: String,
    /// 与 [`SaveCodeRequest`](crate::SaveCodeRequest) 同义：前端看到的版本，判题前保存据此校验并推进 revision。
    pub generation: i64,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartJudgeResult {
    pub task_id: String,
    pub mode: JudgeMode,
    /// 判题前保存后的版本，前端据此推进本地 revision。
    pub code: CodeRow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CancelOutcome {
    Cancelled,
    NotRunning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolchainState {
    Checking,
    Ready,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolchainStatus {
    pub state: ToolchainState,
    pub summary: String,
    pub dir: Option<String>,
}

const CLEANUP_TIMEOUT_MESSAGE: &str = "取消超时：进程树可能仍在运行，任务目录已登记待清理";

/// 运行中任务的全部上下文；`Clone` 只复制句柄。
#[derive(Clone)]
struct TaskRecord {
    task_id: String,
    user_id: String,
    started_at: String,
    started: Instant,
    request: JudgeRequest,
    cancel: CancellationToken,
    phase: Arc<Mutex<TaskPhase>>,
    last_sequence: Arc<AtomicU64>,
    sink: Arc<dyn EventSink>,
}

impl TaskRecord {
    fn active_task(&self) -> ActiveTask {
        ActiveTask {
            task_id: self.task_id.clone(),
            problem_id: self.request.problem_id.clone(),
            mode: self.request.mode,
            started_at: self.started_at.clone(),
            phase: *self.phase.lock().expect("phase 锁被毒化"),
        }
    }
}

enum State {
    Idle { last_report: Option<JudgeReport> },
    Active(TaskRecord),
    Cancelling { record: TaskRecord, since: Instant },
}

impl State {
    fn record(&self) -> Option<&TaskRecord> {
        match self {
            State::Idle { .. } => None,
            State::Active(record) | State::Cancelling { record, .. } => Some(record),
        }
    }

    fn is_idle(&self) -> bool {
        matches!(self, State::Idle { .. })
    }
}

/// 拦截事件维护 `phase` 与 `last_sequence`，其余原样转发给上层 sink。
struct TapSink {
    inner: Arc<dyn EventSink>,
    phase: Arc<Mutex<TaskPhase>>,
    last_sequence: Arc<AtomicU64>,
}

impl EventSink for TapSink {
    fn emit(&self, event: &JudgeEvent) {
        let phase = match event {
            JudgeEvent::JudgeStageChanged {
                stage: JudgeStage::Saving | JudgeStage::Compiling,
                ..
            } => Some(TaskPhase::Compiling),
            JudgeEvent::JudgeStageChanged {
                stage: JudgeStage::Running,
                ..
            } => Some(TaskPhase::Running),
            _ => None,
        };
        if let Some(phase) = phase {
            *self.phase.lock().expect("phase 锁被毒化") = phase;
        }
        if let JudgeEvent::JudgeStageChanged { task_id, stage, .. } = event {
            tracing::debug!(task_id = %task_id, ?stage, "判题阶段");
        }
        self.last_sequence.store(event.sequence(), Ordering::SeqCst);
        self.inner.emit(event);
    }
}

pub struct JudgeManager {
    storage: Arc<Storage>,
    code: Arc<CodeService>,
    problems: Arc<BuiltinProblems>,
    gate: Arc<ShutdownGate>,
    spawner: Spawner,
    toolchain: Mutex<ToolchainStatus>,
    factory: Mutex<Option<ServiceFactory>>,
    state: tokio::sync::Mutex<State>,
}

impl JudgeManager {
    pub fn new(
        storage: Arc<Storage>,
        code: Arc<CodeService>,
        problems: Arc<BuiltinProblems>,
        gate: Arc<ShutdownGate>,
        spawner: Spawner,
    ) -> Self {
        Self {
            storage,
            code,
            problems,
            gate,
            spawner,
            toolchain: Mutex::new(ToolchainStatus {
                state: ToolchainState::Checking,
                summary: "正在检查 GCC 工具链".to_string(),
                dir: None,
            }),
            factory: Mutex::new(None),
            state: tokio::sync::Mutex::new(State::Idle { last_report: None }),
        }
    }

    pub fn toolchain_status(&self) -> ToolchainStatus {
        self.toolchain.lock().expect("toolchain 锁被毒化").clone()
    }

    /// 工具链已定位：安装按用户构造服务的工厂。
    pub fn set_toolchain(&self, dir: &Path) {
        let dir = toolchain::plain_path(dir);
        let storage = self.storage.clone();
        let factory_dir = dir.clone();
        *self.factory.lock().expect("factory 锁被毒化") = Some(Arc::new(
            move |user_id: &str| -> Result<Arc<JudgeService>, OperationError> {
                Ok(toolchain::build_service(
                    &factory_dir,
                    &storage.tmp_root(user_id),
                ))
            },
        ));
        *self.toolchain.lock().expect("toolchain 锁被毒化") = ToolchainStatus {
            state: ToolchainState::Ready,
            summary: format!("GCC 工具链就绪：{}", dir.display()),
            dir: Some(dir.to_string_lossy().to_string()),
        };
    }

    pub fn set_toolchain_missing(&self, status: ToolchainStatus) {
        *self.factory.lock().expect("factory 锁被毒化") = None;
        *self.toolchain.lock().expect("toolchain 锁被毒化") = status;
    }

    /// 供测试注入 mock 执行器；生产代码只通过 [`Self::set_toolchain`] 安装真实工具链。
    pub fn install_factory(&self, factory: ServiceFactory, summary: impl Into<String>) {
        *self.factory.lock().expect("factory 锁被毒化") = Some(factory);
        *self.toolchain.lock().expect("toolchain 锁被毒化") = ToolchainStatus {
            state: ToolchainState::Ready,
            summary: summary.into(),
            dir: None,
        };
    }

    /// 启动判题（架构 §8.2、SRS JDG-016 / SAV-004）。
    ///
    /// 顺序：关闸 → `sessionId` → 题目 → 工具链 → 单任务 → 64 KiB → 判题前保存（推进 revision）
    /// → 构造 `JudgeRequest` → 置 `Active` → 派发。任何校验失败都不保存、不启动。
    pub async fn start(
        self: &Arc<Self>,
        ctx: &UserContext,
        req: StartJudgeRequest,
        sink: Arc<dyn EventSink>,
    ) -> Result<StartJudgeResult, OperationError> {
        self.gate.check()?;
        self.code.check_session(ctx).await?;
        let StartJudgeRequest {
            problem_id,
            mode,
            source,
            generation,
            revision,
        } = req;
        let Some(problem) = self.problems.get(&problem_id) else {
            return Err(
                OperationError::from_code(OperationErrorCode::ContentNotFound)
                    .with_detail(serde_json::json!({ "problemId": problem_id })),
            );
        };
        if self.factory.lock().expect("factory 锁被毒化").is_none() {
            let status = self.toolchain_status();
            return Err(OperationError::new(
                OperationErrorCode::ToolchainUnavailable,
                status.summary,
            )
            .with_detail(serde_json::json!({ "state": "missing" })));
        }
        let limits = limits();

        // 单任务 + 判题前保存：检查、保存、置 Active 在同一临界区内，并发 start 不会双双通过。
        let mut state = self.state.lock().await;
        if !state.is_idle() {
            return Err(
                OperationError::from_code(OperationErrorCode::TaskInProgress).with_detail(
                    serde_json::json!({ "taskId": state.record().map(|r| r.task_id.as_str()) }),
                ),
            );
        }
        let bytes = source.len();
        if bytes as u64 > limits.source_judge_limit_bytes {
            return Err(OperationError::source_judge_limit(
                bytes,
                limits.source_judge_limit_bytes,
            ));
        }
        let saved = self
            .code
            .save(
                ctx,
                &SaveCodeRequest {
                    problem_id: problem_id.clone(),
                    source: source.clone(),
                    generation,
                    revision,
                },
            )
            .await?;

        let task_id = new_task_id();
        let record = TaskRecord {
            task_id: task_id.clone(),
            user_id: ctx.user_id.clone(),
            started_at: now_rfc3339(),
            started: Instant::now(),
            request: JudgeRequest {
                protocol_version: PROTOCOL_VERSION,
                task_id: task_id.clone(),
                user_id: ctx.user_id.clone(),
                problem_id: problem_id.clone(),
                content_version: CONTENT_VERSION.to_string(),
                mode,
                source,
                test_cases: problem.cases.clone(),
                limits,
            },
            cancel: CancellationToken::new(),
            phase: Arc::new(Mutex::new(TaskPhase::Compiling)),
            last_sequence: Arc::new(AtomicU64::new(0)),
            sink,
        };
        *state = State::Active(record.clone());
        drop(state);

        let manager = self.clone();
        (self.spawner)(Box::pin(async move { manager.run_task(record).await }));
        Ok(StartJudgeResult {
            task_id,
            mode,
            code: saved,
        })
    }

    /// 请求取消；对同一任务重复调用幂等，对不存在 / 已结束的任务返回 `NotRunning`。
    pub async fn cancel(
        self: &Arc<Self>,
        ctx: &UserContext,
        task_id: &str,
    ) -> Result<CancelOutcome, OperationError> {
        self.code.check_session(ctx).await?;
        let mut state = self.state.lock().await;
        let Some(record) = state
            .record()
            .filter(|record| record.task_id == task_id && record.user_id == ctx.user_id)
            .cloned()
        else {
            return Ok(CancelOutcome::NotRunning);
        };
        if let State::Active(_) = &*state {
            record.cancel.cancel();
            *record.phase.lock().expect("phase 锁被毒化") = TaskPhase::Cancelling;
            *state = State::Cancelling {
                record: record.clone(),
                since: Instant::now(),
            };
            drop(state);
            let manager = self.clone();
            let watched = task_id.to_string();
            (self.spawner)(Box::pin(
                async move { manager.cancel_watchdog(watched).await },
            ));
        }
        Ok(CancelOutcome::Cancelled)
    }

    /// 当前任务与上一份报告（前端重连 / 兜底恢复用）。
    pub async fn current(&self, ctx: &UserContext) -> Result<CurrentJudge, OperationError> {
        self.code.check_session(ctx).await?;
        let state = self.state.lock().await;
        let task = state
            .record()
            .filter(|record| record.user_id == ctx.user_id)
            .map(TaskRecord::active_task);
        let last_report = match &*state {
            State::Idle { last_report } => last_report
                .clone()
                .filter(|report| report.user_id == ctx.user_id),
            _ => None,
        };
        Ok(CurrentJudge { task, last_report })
    }

    /// 关闭流程：关闸已由调用方完成；这里取消运行中任务并最多等 `CANCEL_GRACE`
    ///（已处于 `Cancelling` 的任务只等剩余时间，不重新计时）。
    pub async fn begin_shutdown(&self) -> ShutdownReport {
        let mut state = self.state.lock().await;
        let (task_id, waited_since) = match &*state {
            State::Idle { .. } => {
                return ShutdownReport {
                    cancelled_task_id: None,
                    timed_out: false,
                };
            }
            State::Active(record) => {
                let task_id = record.task_id.clone();
                record.cancel.cancel();
                *record.phase.lock().expect("phase 锁被毒化") = TaskPhase::Cancelling;
                let since = Instant::now();
                *state = State::Cancelling {
                    record: record.clone(),
                    since,
                };
                (task_id, since)
            }
            State::Cancelling { record, since } => (record.task_id.clone(), *since),
        };
        drop(state);

        let deadline = waited_since + CANCEL_GRACE;
        loop {
            if self.state.lock().await.is_idle() {
                return ShutdownReport {
                    cancelled_task_id: Some(task_id),
                    timed_out: false,
                };
            }
            if Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        // 超时：直接强制收尾（看门狗可能来不及跑，进程马上退出）。
        self.force_finish(&task_id).await;
        ShutdownReport {
            cancelled_task_id: Some(task_id),
            timed_out: true,
        }
    }

    async fn run_task(self: Arc<Self>, record: TaskRecord) {
        let factory = self.factory.lock().expect("factory 锁被毒化").clone();
        let outcome: Result<Arc<JudgeService>, (SystemErrorCode, String)> = match factory {
            Some(factory) => factory(&record.user_id)
                .map_err(|err| (SystemErrorCode::ToolchainUnavailable, err.message)),
            None => Err((
                SystemErrorCode::ToolchainUnavailable,
                "工具链不可用".to_string(),
            )),
        };
        let service = match outcome {
            Ok(service) => service,
            Err((code, message)) => {
                tracing::error!(task_id = %record.task_id, ?code, "无法启动判题：{message}");
                let report = synthetic_report(&record, code, &message);
                self.finish(record, report, Some((code, message))).await;
                return;
            }
        };

        let tap = Arc::new(TapSink {
            inner: record.sink.clone(),
            phase: record.phase.clone(),
            last_sequence: record.last_sequence.clone(),
        });
        let result = service
            .run(&record.request, record.cancel.clone(), tap.as_ref())
            .await;
        let (report, failure) = match result {
            Ok(report) => (report, None),
            Err(err) => {
                tracing::error!(task_id = %record.task_id, code = %err.code, "进入判题前被拒绝");
                let code = SystemErrorCode::InternalError;
                let report = synthetic_report(&record, code, &err.message);
                (report, Some((code, err.message)))
            }
        };
        self.finish(record, report, failure).await;
    }

    /// 把报告写回状态。`failure` 非 `None` 表示 `run` 没发过事件，这里补发 `JudgeFailed` + `JudgeFinished`。
    async fn finish(
        &self,
        record: TaskRecord,
        report: JudgeReport,
        failure: Option<(SystemErrorCode, String)>,
    ) {
        let mut state = self.state.lock().await;
        let is_current = !state.is_idle()
            && state
                .record()
                .is_some_and(|current| current.task_id == record.task_id);
        if !is_current {
            tracing::warn!(task_id = %record.task_id, "迟到的判题结果被忽略（任务已被强制收尾）");
            return;
        }
        *state = State::Idle {
            last_report: Some(report.clone()),
        };
        drop(state);
        // 只记 ID、状态与耗时，不记任何用例内容（隐藏用例契约同样适用于日志）。
        tracing::info!(
            task_id = %record.task_id,
            mode = ?report.mode,
            status = ?report.status,
            failed_case_number = ?report.failed_case_number,
            system_error_code = ?report.system_error_code,
            duration_ms = report.duration_ms,
            "判题完成"
        );
        if let Some((code, message)) = failure {
            let sequence = record.last_sequence.load(Ordering::SeqCst);
            emit_synthetic(&record, sequence, code, &message, &report);
        }
    }

    async fn cancel_watchdog(self: Arc<Self>, task_id: String) {
        tokio::time::sleep(CANCEL_GRACE).await;
        if self.force_finish(&task_id).await {
            tracing::error!(task_id = %task_id, "取消超时：已合成 CLEANUP_TIMEOUT 并登记 pending_cleanup");
        }
    }

    /// 任务仍处于 `Cancelling` 时合成 `SYSTEM_ERROR{CLEANUP_TIMEOUT}` 收尾并登记清理目录。
    async fn force_finish(&self, task_id: &str) -> bool {
        let mut state = self.state.lock().await;
        let State::Cancelling { record, .. } = &*state else {
            return false;
        };
        if record.task_id != task_id {
            return false;
        }
        let record = record.clone();
        let report = synthetic_report(
            &record,
            SystemErrorCode::CleanupTimeout,
            CLEANUP_TIMEOUT_MESSAGE,
        );
        let sequence = record.last_sequence.load(Ordering::SeqCst);
        *state = State::Idle {
            last_report: Some(report.clone()),
        };
        drop(state);

        emit_synthetic(
            &record,
            sequence,
            SystemErrorCode::CleanupTimeout,
            CLEANUP_TIMEOUT_MESSAGE,
            &report,
        );
        // 先收尾再登记：登记失败只记日志，下次启动的 tmp 清扫仍会把目录删掉。
        let dir = self.storage.tmp_root(&record.user_id).join(&record.task_id);
        if let Err(err) = self.storage.add_pending_cleanup(&dir, None).await {
            tracing::error!(path = %dir.display(), error = %err, "登记 pending_cleanup 失败");
        }
        true
    }
}

fn new_task_id() -> String {
    // `judge-<uuid>`：满足 judge-core 的 ASCII 校验，目录天然等于 tmp/<userId>/judge-<taskId>（§12.1）。
    format!("judge-{}", uuid::Uuid::new_v4().simple())
}

fn synthetic_report(record: &TaskRecord, code: SystemErrorCode, message: &str) -> JudgeReport {
    let request = &record.request;
    JudgeReport {
        protocol_version: request.protocol_version,
        task_id: request.task_id.clone(),
        user_id: request.user_id.clone(),
        problem_id: request.problem_id.clone(),
        content_version: request.content_version.clone(),
        mode: request.mode,
        status: TaskStatus::SystemError,
        failed_case_number: None,
        limit_event_at_ms: None,
        compile_exit_code: None,
        compile_diagnostics: Vec::new(),
        compile_diagnostics_truncated: false,
        compile_diagnostics_original_bytes: 0,
        case_results: request.test_cases.iter().map(CaseResult::skipped).collect(),
        persisted: false,
        system_error_code: Some(code),
        system_error_message: Some(message.to_string()),
        started_at: record.started_at.clone(),
        finished_at: now_rfc3339(),
        duration_ms: u64::try_from(record.started.elapsed().as_millis()).unwrap_or(u64::MAX),
    }
}

fn emit_synthetic(
    record: &TaskRecord,
    last_sequence: u64,
    code: SystemErrorCode,
    message: &str,
    report: &JudgeReport,
) {
    // SYSTEM_ERROR 路径的契约：先 JudgeFailed，随后仍发 JudgeFinished（judge-core service.rs）。
    record.sink.emit(&JudgeEvent::JudgeFailed {
        task_id: record.task_id.clone(),
        sequence: last_sequence + 1,
        system_error_code: code,
        message: message.to_string(),
    });
    record.sink.emit(&JudgeEvent::JudgeFinished {
        task_id: record.task_id.clone(),
        sequence: last_sequence + 2,
        final_report: report.clone(),
    });
}
