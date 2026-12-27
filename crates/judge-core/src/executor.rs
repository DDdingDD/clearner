//! 进程执行器抽象（架构 §10/§11，ADR-005/016）。
//!
//! `judge-core` 只描述「要以什么程序、参数、工作目录、环境、stdin 启动什么」，不认识 Job Object、
//! 命名管道或任何 Win32 概念；`judge-windows` 负责实现。这样 `judge-core` 可以在 Linux 上
//! `cargo check`，并在单测里用 `MockExecutor` 跑完整判题流程。

use std::path::PathBuf;

use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::priority::LimitEvent;

/// 子进程 stdin 的来源。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StdinMode {
    /// 立即 EOF（子进程读到 `read == 0`）。
    Closed,
    /// 写入固定内容后关闭。
    Bytes(Vec<u8>),
}

/// 启动规格。全部为绝对路径；环境块**从零构造**，不继承父进程任何变量。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// 已按执行器要求排序的 `(KEY, VALUE)` 列表。
    pub env: Vec<(String, String)>,
    pub stdin: StdinMode,
    /// `Some` 时执行器应施加进程内存限制并上报 MLE（TBD-03）。
    pub memory_limit_bytes: Option<u64>,
    /// 用于执行器内部命名（管道名等）：`<taskId>-<阶段>[-<用例号>]`。
    pub label: String,
}

/// 执行器能力声明：未启用可靠内存限制的平台**不得**产生 MLE（SRS 7.7）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExecutorCapabilities {
    pub memory_limit: bool,
}

/// 进程结束事实。`exit_code` 在进程被执行器终止时不可信（SRS 7.6 判定要求 4）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExitOutcome {
    pub exit_code: Option<i32>,
    /// 执行器记录的限制事件（MLE、执行器侧超时等），`at_ms` 相对进程启动时刻。
    pub limit_events: Vec<LimitEvent>,
}

/// 已启动的子进程：三路管道 + 控制句柄分开发出，便于 `select!` 同时读 stdout/stderr 并等待退出。
pub struct SpawnedProcess {
    pub stdin: Box<dyn AsyncWrite + Unpin + Send>,
    pub stdout: Box<dyn AsyncRead + Unpin + Send>,
    pub stderr: Box<dyn AsyncRead + Unpin + Send>,
    pub handle: Box<dyn ProcessHandle>,
}

impl std::fmt::Debug for SpawnedProcess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpawnedProcess").finish_non_exhaustive()
    }
}

/// 进程控制句柄。
#[async_trait]
pub trait ProcessHandle: Send {
    /// 等待进程树结束并返回结果。必须**可取消且可重复调用**：被 `select!` 丢弃后再次调用
    /// 仍能返回最终结果（内部缓存），不得丢失退出码。
    async fn wait(&mut self) -> ExitOutcome;
    /// 终止整个进程树（含子子孙进程），幂等；之后 `wait()` 必须能在短时间内返回。
    async fn terminate_tree(&mut self);
    /// 平台若能给出峰值内存则返回（Job Object `PeakProcessMemoryUsed`）。
    fn peak_memory_bytes(&self) -> Option<u64>;
}

/// 进程执行器。
#[async_trait]
pub trait ProcessExecutor: Send + Sync {
    fn capabilities(&self) -> ExecutorCapabilities;
    /// 启动子进程。失败只报告「程序不存在」或「启动失败」两类，不区分判题语义。
    async fn spawn(&self, spec: &ProcessSpec) -> Result<SpawnedProcess, SpawnError>;
}

/// 启动失败原因。
#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    #[error("程序不存在: {0}")]
    ProgramMissing(PathBuf),
    #[error("启动进程失败: {0}")]
    SpawnFailed(String),
}
