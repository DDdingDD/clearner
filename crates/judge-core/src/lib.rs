//! `judge-core`：平台无关的判题协议、输出规范化、结果优先级与判题流程（ADR-004/005/017）。
//!
//! 本 crate **不得**依赖 `tauri`、`windows`、`windows-sys` 或任何平台专用 crate（架构 §4.4）；
//! Windows 进程/管道细节全部藏在 [`executor::ProcessExecutor`] 之后，由 `judge-windows` 实现。
//! 它也**不读取内容仓库**：题目用例由 Application Service 注入到 [`protocol::JudgeRequest`]。
//!
//! 模块一览：
//! - [`protocol`]：请求 / 报告 / 事件 DTO，任务级与用例级两套状态枚举（SRS 7.6）；
//! - [`error`]：操作错误码（SRS 7.9）与系统错误子码；
//! - [`limits`]：资源上限默认值（SRS 7.7）；
//! - [`normalize`]：stdout 规范化与比较（SRS 7.5）；
//! - [`diagnostics`]：GCC 诊断结构化（SRS 7.8）与 `CE` / `SYSTEM_ERROR` 分类依据；
//! - [`priority`]：两级判定优先级纯函数（SRS 7.6）；
//! - [`feedback`]：面向初学者的中文提示（SRS 7.8）；
//! - [`executor`]：进程执行器 trait；
//! - [`service`]：`JudgeService` —— 编译 → 运行 → 清理 → `JudgeReport`。

pub mod diagnostics;
pub mod error;
pub mod executor;
pub mod feedback;
pub mod limits;
pub mod normalize;
pub mod priority;
pub mod protocol;
pub mod service;

pub use error::{OperationError, OperationErrorCode, SystemErrorCode};
pub use executor::{
    ExitOutcome, ProcessExecutor, ProcessSpec, SpawnError, SpawnedProcess, StdinMode,
};
pub use limits::ResourceLimits;
pub use priority::{CaseObservation, LimitEvent};
pub use protocol::{
    CaseResult, CaseStatus, CompileDiagnostic, JudgeEvent, JudgeMode, JudgeReport, JudgeRequest,
    JudgeStage, LimitKind, OutputChannel, PROTOCOL_VERSION, TaskStatus, TestCase,
};
pub use service::{
    DEFAULT_COMPILE_FLAGS, EventCollector, EventSink, JudgeService, NoopSink, ToolchainConfig,
};
