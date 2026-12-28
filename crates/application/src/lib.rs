//! 应用层（架构 §9）：用例编排、`(userId, problemId)` 临界区、Task Manager、工具链定位。
//!
//! 本 crate 不依赖 Tauri：桌面层通过 [`judge::Spawner`] 注入运行时、通过 [`boot::AppServices`]
//! 取得服务。判题决策全部在 `judge-core`，这里只做状态机与文件/数据库编排。
//! 判题服务的派发用 `tokio` 定时器与 `spawn`，测试用 `#[tokio::test]` 直接驱动。

pub mod boot;
pub mod builtin_problem;
mod clock;
pub mod code;
pub mod judge;
pub mod paths;
pub mod shutdown;
pub mod toolchain;
pub mod user;

pub use boot::{AppServices, BootContext, StartupReport, boot_context, bootstrap, check_toolchain};
pub use builtin_problem::{BuiltinProblem, BuiltinProblems, ProblemSummary, PublicCase};
pub use code::{CodeService, CodeSnapshot, SaveCodeRequest, UserContext};
pub use judge::{
    ActiveTask, CancelOutcome, CurrentJudge, JudgeManager, ServiceFactory, Spawner,
    StartJudgeRequest, StartJudgeResult, TaskFuture, TaskPhase, ToolchainState, ToolchainStatus,
    limits, tokio_spawner,
};
pub use paths::{APP_DIR_NAME, DATA_DIR_ENV, LOG_DIR_NAME, data_root, log_dir};
pub use shutdown::{CANCEL_GRACE, ShutdownGate, ShutdownReport, begin_shutdown, mark_shutdown};
pub use storage::CodeRow;
pub use user::{DISPLAY_NAME_MAX_CHARS, UserService, UserSummary};
