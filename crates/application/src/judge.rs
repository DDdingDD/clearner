//! 判题任务管理器（架构 §9.2 Task Manager、§8.2 判题链路、§12.2 摘要落库）。
//!
//! 全局单任务：`Idle → Active → Idle`。取消进入 `Cancelling` 并起 `CANCEL_GRACE` 看门狗；
//! 超时则以 `SYSTEM_ERROR{CLEANUP_TIMEOUT}` 合成收尾、把任务目录登记到 `pending_cleanup`
//! （§9.2 规则 12）。任务总墙钟 60 s 由 `JudgeService::run` 内部保证，这里不重复实现。
//!
//! 判题前保存走 [`CodeService::save`]：同一题的保存与判题共用 `(userId, problemId)` 临界区。
//!
//! 两个终态收口（[`JudgeManager::finish`] / [`JudgeManager::force_finish`]）都先把任务级摘要
//! 写进 `submission_summaries`，再下发 `JudgeFinished`：`judge-core` 在 `run` 末尾自己发出的
//! `JudgeFinished` 被 [`TapSink`] 扣下，收口时按真实落库结果置 `persisted` 后用原序号转发
//! （架构 §8.3：`persisted=false` 时前端照常展示结果并提示「本次结果未能写入历史」）。

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use content::ContentPack;
use judge_core::protocol::{
    CaseResult, JudgeEvent, JudgeMode, JudgeReport, JudgeRequest, JudgeStage, PROTOCOL_VERSION,
    TaskStatus,
};
use judge_core::service::{EventSink, JudgeService};
use judge_core::{OperationError, OperationErrorCode, ResourceLimits, SystemErrorCode};
use serde::{Deserialize, Serialize};
use storage::{CodeRow, Completion, NewSubmission, Storage, SubmissionSummary};
use tokio_util::sync::CancellationToken;

use crate::clock::now_rfc3339;
use crate::code::{CodeService, SaveCodeRequest, UserContext};
use crate::content_source;
use crate::session::Coordination;
use crate::shutdown::{CANCEL_GRACE, ShutdownGate, ShutdownReport};
use crate::toolchain::{self, IntegrityRecord, ToolchainIntegrityDetail};

/// 桌面端注入的内存上限（SRS 7.7：256 MiB）。
pub const MEMORY_LIMIT_BYTES: u64 = 256 << 20;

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
    /// 上一任务的报告（仅 `Idle` 时可见）；完整报告只在内存，摘要已在收口时落库。
    pub last_report: Option<JudgeReport>,
}

/// `get_judge_result` 的返回（架构 §8.1）：本进程内最近一次任务给完整报告，
/// 较早任务只有持久化摘要；活动中的任务两者皆空（结果尚未产生）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JudgeResult {
    pub task_id: String,
    pub problem_id: String,
    pub report: Option<JudgeReport>,
    pub summary: Option<SubmissionSummary>,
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
    /// 已定位，(b) 级完整性校验尚未完成（首启 / 升级后 / 缓存失效）；此时判题返回 `TOOLCHAIN_UNAVAILABLE{state: verifying}`。
    Checking,
    /// 三段自检都通过。
    Ready,
    /// 没找到工具链目录。
    Missing,
    /// 清单缺失 / 损坏、关键文件不符，或 (b) 级发现哈希 / 大小不符（`detail` 带明细）。
    Corrupt,
}

/// (b) 级校验进度（字节）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolchainProgress {
    pub done: u64,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolchainStatus {
    pub state: ToolchainState,
    pub summary: String,
    pub dir: Option<String>,
    /// 仅校验进行中有值。
    pub progress: Option<ToolchainProgress>,
    /// 最近一次通过 (b) 级校验的记录；仅 `Ready` 且经真实校验时有值（测试注入的 mock 工具链为 `None`）。
    pub verified: Option<IntegrityRecord>,
    /// 仅 `Corrupt` 有值。
    pub detail: Option<ToolchainIntegrityDetail>,
}

/// `TOOLCHAIN_UNAVAILABLE`：`detail.state` 为 `missing` / `verifying`（SRS 7.9），前端据此禁用并提示。
fn toolchain_state_error(state: &str, summary: &str) -> OperationError {
    OperationError::new(OperationErrorCode::ToolchainUnavailable, summary)
        .with_detail(serde_json::json!({ "state": state }))
}

/// `TOOLCHAIN_INTEGRITY_FAILED`：`detail` 就是整份 [`ToolchainIntegrityDetail`]（与 `ToolchainStatus.detail` 同形）。
fn integrity_failed(detail: &ToolchainIntegrityDetail) -> OperationError {
    OperationError::new(
        OperationErrorCode::ToolchainIntegrityFailed,
        corrupt_summary(detail),
    )
    .with_detail(
        serde_json::to_value(detail)
            .unwrap_or_else(|_| serde_json::json!({ "stage": detail.stage })),
    )
}

/// 给用户看的一句摘要；明细在 `detail`。
fn corrupt_summary(detail: &ToolchainIntegrityDetail) -> String {
    match detail.stage.as_str() {
        "manifest" => format!(
            "GCC 工具链清单不可用（{}）：请重新获取或修复工具链",
            detail.reason.as_deref().unwrap_or("invalid")
        ),
        "manifest-changed" => "GCC 工具链清单已变化：请重新校验".to_string(),
        "key-files" | "full" => format!(
            "GCC 工具链完整性校验未通过：{} 处不符，请重新获取或修复工具链",
            detail.problem_count()
        ),
        _ => "GCC 工具链完整性校验失败".to_string(),
    }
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

/// 拦截事件维护 `phase` 与 `last_sequence`；`JudgeFinished` 扣下等收口转发，其余原样转发。
struct TapSink {
    inner: Arc<dyn EventSink>,
    phase: Arc<Mutex<TaskPhase>>,
    last_sequence: Arc<AtomicU64>,
    /// `judge-core` 发出的 `JudgeFinished`；由 `finish` 取走并以最终报告重新发出。
    finished: Arc<Mutex<Option<JudgeEvent>>>,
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
        if let JudgeEvent::JudgeFinished { final_report, .. } = event {
            tracing::debug!(
                task_id = %final_report.task_id,
                status = ?final_report.status,
                "JudgeFinished 已扣下，等待摘要落库后转发"
            );
            *self.finished.lock().expect("finished 锁被毒化") = Some(event.clone());
            return;
        }
        self.inner.emit(event);
    }
}

pub struct JudgeManager {
    storage: Arc<Storage>,
    code: Arc<CodeService>,
    content: Arc<ContentPack>,
    gate: Arc<ShutdownGate>,
    /// 应用级协调区：`start` 在读锁内完成「单任务检查 + 判题前保存 + 置 Active」，
    /// 切换用户 / 清空进度拿不到写锁就意味着没有判题正在启动。
    coordination: Coordination,
    spawner: Spawner,
    toolchain: Mutex<ToolchainStatus>,
    factory: Mutex<Option<ServiceFactory>>,
    /// 同一时刻只跑一次 (b) 级校验（启动期与手动触发可能撞车；后来者排队再跑一遍）。
    verify_lock: tokio::sync::Mutex<()>,
    state: tokio::sync::Mutex<State>,
}

impl JudgeManager {
    pub fn new(
        storage: Arc<Storage>,
        code: Arc<CodeService>,
        content: Arc<ContentPack>,
        gate: Arc<ShutdownGate>,
        coordination: Coordination,
        spawner: Spawner,
    ) -> Self {
        Self {
            storage,
            code,
            content,
            gate,
            coordination,
            spawner,
            toolchain: Mutex::new(ToolchainStatus {
                state: ToolchainState::Checking,
                summary: "正在检查 GCC 工具链".to_string(),
                dir: None,
                progress: None,
                verified: None,
                detail: None,
            }),
            factory: Mutex::new(None),
            verify_lock: tokio::sync::Mutex::new(()),
            state: tokio::sync::Mutex::new(State::Idle { last_report: None }),
        }
    }

    pub fn toolchain_status(&self) -> ToolchainStatus {
        self.toolchain.lock().expect("toolchain 锁被毒化").clone()
    }

    fn replace_toolchain_status(&self, status: ToolchainStatus) {
        *self.toolchain.lock().expect("toolchain 锁被毒化") = status;
    }

    /// (b) 级校验的互斥锁；[`crate::boot::verify_toolchain`] 持有它期间状态只会由它推进。
    pub fn verify_lock(&self) -> &tokio::sync::Mutex<()> {
        &self.verify_lock
    }

    /// 按工具链目录安装「按用户构造判题服务」的工厂（真正能判题的唯一入口）。
    fn install_dir_factory(&self, dir: &Path) {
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
    }

    /// 三段自检都通过：安装工厂并置 `Ready`，`record` 作为判题前置检查的比对基准。
    pub fn set_toolchain_ready(&self, dir: &Path, record: IntegrityRecord) {
        self.install_dir_factory(dir);
        let dir = toolchain::plain_path(dir);
        self.replace_toolchain_status(ToolchainStatus {
            state: ToolchainState::Ready,
            summary: format!(
                "GCC 工具链就绪：{}（{} 个文件已于 {} 校验）",
                dir.display(),
                record.file_count,
                record.verified_at
            ),
            dir: Some(dir.to_string_lossy().to_string()),
            progress: None,
            verified: Some(record),
            detail: None,
        });
    }

    /// (a) 级通过、(b) 级未做：记住目录等校验，工厂不装、判题不可用；进度由校验开始后再设置。
    pub fn set_toolchain_pending(&self, dir: &Path) {
        *self.factory.lock().expect("factory 锁被毒化") = None;
        let dir = toolchain::plain_path(dir);
        self.replace_toolchain_status(ToolchainStatus {
            state: ToolchainState::Checking,
            summary: format!("正在校验 GCC 工具链完整性：{}", dir.display()),
            dir: Some(dir.to_string_lossy().to_string()),
            progress: None,
            verified: None,
            detail: None,
        });
    }

    /// 清单 / 关键文件 / 全量哈希任一不符：卸掉工厂、禁用判题，明细供设置页展示。
    /// 保留目录：设置页展示路径，手动重新校验也不必再定位。
    pub fn set_toolchain_corrupt(&self, dir: &Path, detail: ToolchainIntegrityDetail) {
        *self.factory.lock().expect("factory 锁被毒化") = None;
        let mut status = self.toolchain_status();
        status.state = ToolchainState::Corrupt;
        status.summary = corrupt_summary(&detail);
        status.dir = Some(toolchain::plain_path(dir).to_string_lossy().to_string());
        status.progress = None;
        status.verified = None;
        status.detail = Some(detail);
        self.replace_toolchain_status(status);
    }

    /// (b) 级进度；只在 `Checking` 时更新。
    pub fn set_toolchain_progress(&self, done: u64, total: u64) {
        let mut status = self.toolchain.lock().expect("toolchain 锁被毒化");
        if status.state == ToolchainState::Checking {
            status.progress = Some(ToolchainProgress { done, total });
        }
    }

    pub fn set_toolchain_missing(&self, status: ToolchainStatus) {
        *self.factory.lock().expect("factory 锁被毒化") = None;
        self.replace_toolchain_status(status);
    }

    /// 供测试注入 mock 执行器；生产代码只通过 [`Self::set_toolchain_ready`] 安装真实工具链。
    /// 没有真实目录与校验记录，因此 `start` 不做判题前置检查。
    pub fn install_factory(&self, factory: ServiceFactory, summary: impl Into<String>) {
        *self.factory.lock().expect("factory 锁被毒化") = Some(factory);
        self.replace_toolchain_status(ToolchainStatus {
            state: ToolchainState::Ready,
            summary: summary.into(),
            dir: None,
            progress: None,
            verified: None,
            detail: None,
        });
    }

    /// 供测试只替换工厂、不动工具链状态与校验记录（夹具工具链就绪后用 mock 执行器走完门禁与启动）。
    pub fn swap_factory(&self, factory: ServiceFactory) {
        *self.factory.lock().expect("factory 锁被毒化") = Some(factory);
    }

    /// 工具链四态（架构 §11.4）：`Ready` 先过判题前置检查（清单指纹与缓存比对）；其余三态都不启动。
    /// 测试注入的 mock 工厂没有目录与校验记录（`verified = None`），跳过前置检查。
    fn ensure_toolchain_ready(&self) -> Result<(), OperationError> {
        let status = self.toolchain_status();
        match status.state {
            ToolchainState::Ready => {
                if let (Some(dir), Some(record)) = (status.dir.as_deref(), status.verified.as_ref())
                    && let Err(detail) = toolchain::precheck(Path::new(dir), record)
                {
                    self.set_toolchain_corrupt(Path::new(dir), detail.clone());
                    return Err(integrity_failed(&detail));
                }
            }
            ToolchainState::Corrupt => {
                return Err(integrity_failed(
                    status
                        .detail
                        .as_ref()
                        .unwrap_or(&ToolchainIntegrityDetail::default()),
                ));
            }
            ToolchainState::Checking => {
                return Err(toolchain_state_error("verifying", &status.summary));
            }
            ToolchainState::Missing => {
                return Err(toolchain_state_error("missing", &status.summary));
            }
        }
        if self.factory.lock().expect("factory 锁被毒化").is_none() {
            // Ready 却没有工厂只可能是装配顺序错误；按工具链不可用兜底，不 panic。
            return Err(toolchain_state_error("missing", "判题服务未装配"));
        }
        Ok(())
    }

    /// 启动判题（架构 §8.2、SRS JDG-016 / SAV-004）。
    ///
    /// 顺序：关闸 → 协调区读锁 → `sessionId` → 题目 → 工具链 → 单任务 → 64 KiB → 判题前保存
    /// （推进 revision）→ 构造 `JudgeRequest` → 置 `Active` → 释放两把锁 → 派发。
    /// 任何校验失败都不保存、不启动。读锁在派发前释放，不跨任务持有。
    pub async fn start(
        self: &Arc<Self>,
        ctx: &UserContext,
        req: StartJudgeRequest,
        sink: Arc<dyn EventSink>,
    ) -> Result<StartJudgeResult, OperationError> {
        self.gate.check()?;
        let coordination = self.coordination.read().await;
        self.code.check_session(ctx).await?;
        let StartJudgeRequest {
            problem_id,
            mode,
            source,
            generation,
            revision,
        } = req;
        let Some(problem) = self.content.problem(&problem_id) else {
            return Err(
                OperationError::from_code(OperationErrorCode::ContentNotFound)
                    .with_detail(serde_json::json!({ "problemId": problem_id })),
            );
        };
        self.ensure_toolchain_ready()?;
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
        // 已持有协调区读锁：走不再取锁的 save_locked。
        let saved = self
            .code
            .save_locked(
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
                content_version: self.content.content_version().to_string(),
                mode,
                source,
                test_cases: content_source::test_cases(problem),
                limits,
            },
            cancel: CancellationToken::new(),
            phase: Arc::new(Mutex::new(TaskPhase::Compiling)),
            last_sequence: Arc::new(AtomicU64::new(0)),
            sink,
        };
        *state = State::Active(record.clone());
        drop(state);
        drop(coordination);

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

    /// 查询某次判题的结果（架构 §8.1 `get_judge_result`）：`None` = 任务不存在或不属于当前用户。
    ///
    /// 活动中的任务 → 报告与摘要皆空；本进程最近一次 → 完整报告 + 摘要；
    /// 更早的任务（含重启前）→ 只有 `SQLite` 摘要。
    pub async fn result(
        &self,
        ctx: &UserContext,
        task_id: &str,
    ) -> Result<Option<JudgeResult>, OperationError> {
        self.code.check_session(ctx).await?;
        let state = self.state.lock().await;
        if let Some(record) = state
            .record()
            .filter(|record| record.task_id == task_id && record.user_id == ctx.user_id)
        {
            return Ok(Some(JudgeResult {
                task_id: task_id.to_string(),
                problem_id: record.request.problem_id.clone(),
                report: None,
                summary: None,
            }));
        }
        let recent = match &*state {
            State::Idle { last_report } => last_report
                .clone()
                .filter(|report| report.task_id == task_id && report.user_id == ctx.user_id),
            _ => None,
        };
        drop(state);

        let summary = self.storage.get_submission(&ctx.user_id, task_id).await?;
        let Some(problem_id) = recent
            .as_ref()
            .map(|report| report.problem_id.clone())
            .or_else(|| summary.as_ref().map(|s| s.problem_id.clone()))
        else {
            return Ok(None);
        };
        Ok(Some(JudgeResult {
            task_id: task_id.to_string(),
            problem_id,
            report: recent,
            summary,
        }))
    }

    /// 没有运行中 / 取消中的任务（阶段 1c `switch_user` 在协调区内检查）。
    pub async fn is_idle(&self) -> bool {
        self.state.lock().await.is_idle()
    }

    /// 丢弃内存里的上一份报告（`clear_progress` 在协调区写锁内、确认空闲后调用）：
    /// 摘要已从事务里删除，内存里那份不能再作为「本进程最近一次结果」被查到。
    pub async fn forget_last_report(&self) {
        let mut state = self.state.lock().await;
        if let State::Idle { .. } = &*state {
            *state = State::Idle { last_report: None };
        }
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
                self.finish(record, report, None, Some((code, message)))
                    .await;
                return;
            }
        };

        let tap = Arc::new(TapSink {
            inner: record.sink.clone(),
            phase: record.phase.clone(),
            last_sequence: record.last_sequence.clone(),
            finished: Arc::new(Mutex::new(None)),
        });
        let result = service
            .run(&record.request, record.cancel.clone(), tap.as_ref())
            .await;
        let held = tap.finished.lock().expect("finished 锁被毒化").take();
        let (report, failure) = match result {
            Ok(report) => (report, None),
            Err(err) => {
                tracing::error!(task_id = %record.task_id, code = %err.code, "进入判题前被拒绝");
                let code = SystemErrorCode::InternalError;
                let report = synthetic_report(&record, code, &err.message);
                (report, Some((code, err.message)))
            }
        };
        self.finish(record, report, held, failure).await;
    }

    /// 正常收口：摘要落库 → 写回状态 → 转发 / 补发终结事件。
    ///
    /// `held` 是 `judge-core` 发出并被扣下的 `JudgeFinished`（保留原序号）；`failure` 非 `None`
    /// 表示 `run` 没发过事件，这里补发 `JudgeFailed` + `JudgeFinished`。
    async fn finish(
        &self,
        record: TaskRecord,
        mut report: JudgeReport,
        held: Option<JudgeEvent>,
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
        // 落库与状态写回在同一把锁内：`current()` 看到的 last_report 与下发的事件必须是同一份。
        let persisted = self.persist_summary(&record, &report).await;
        report.persisted = persisted;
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
            persisted,
            "判题完成"
        );
        let last_sequence = record.last_sequence.load(Ordering::SeqCst);
        if let Some((code, message)) = failure {
            emit_synthetic(&record, last_sequence, code, &message, &report);
            return;
        }
        // run 一定发过 JudgeFinished；万一没有，也补上一条，保证前端终态有 finalReport。
        let sequence = held.map_or(last_sequence + 1, |event| event.sequence());
        record.sink.emit(&JudgeEvent::JudgeFinished {
            task_id: record.task_id.clone(),
            sequence,
            final_report: report,
        });
    }

    /// 写任务级摘要（SRS 12.2 / RST-009）与 SUBMIT + AC 的完成事实（JDG-009）。
    /// 失败只影响 `persisted` 标志，结果照常下发；返回是否落库成功。
    async fn persist_summary(&self, record: &TaskRecord, report: &JudgeReport) -> bool {
        let completion = (report.mode == JudgeMode::Submit && report.status == TaskStatus::Ac)
            .then(|| Completion {
                completed_at: report.finished_at.clone(),
                content_version: report.content_version.clone(),
            });
        let submission = NewSubmission {
            task_id: report.task_id.clone(),
            problem_id: report.problem_id.clone(),
            content_version: report.content_version.clone(),
            mode: report.mode,
            status: report.status,
            failed_case_number: report.failed_case_number,
            limit_event_at_ms: report.limit_event_at_ms,
            duration_ms: report.duration_ms,
        };
        match self
            .storage
            .record_submission(&record.user_id, &submission, completion.as_ref())
            .await
        {
            Ok(_) => true,
            Err(err) => {
                tracing::error!(
                    task_id = %record.task_id,
                    error = %err,
                    code = %err.to_operation().code,
                    "判题摘要写入失败（persisted=false）"
                );
                false
            }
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
        let mut report = synthetic_report(
            &record,
            SystemErrorCode::CleanupTimeout,
            CLEANUP_TIMEOUT_MESSAGE,
        );
        report.persisted = self.persist_summary(&record, &report).await;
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
