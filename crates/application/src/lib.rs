//! 应用层（架构 §9）：用例编排、`(userId, problemId)` 临界区、Task Manager、工具链定位、
//! 学习路径派生、教程阅读进度与每用户设置。
//!
//! 本 crate 不依赖 Tauri：桌面层通过 [`judge::Spawner`] 注入运行时、通过 [`boot::AppServices`]
//! 取得服务。判题决策全部在 `judge-core`，这里只做状态机与文件/数据库编排。
//! 判题服务的派发用 `tokio` 定时器与 `spawn`，测试用 `#[tokio::test]` 直接驱动。

pub mod boot;
mod clock;
pub mod code;
pub mod content_source;
pub mod judge;
pub mod learning;
pub mod paths;
pub mod problems;
pub mod settings;
pub mod shutdown;
pub mod toolchain;
pub mod tutorials;
pub mod user;

pub use boot::{AppServices, BootContext, StartupReport, boot_context, bootstrap, check_toolchain};
pub use code::{CodeService, CodeSnapshot, ResetCodeResult, SaveCodeRequest, UserContext};
pub use content_source::{
    CONTENT_DIR_ENV, ContentTemplates, load_content, load_default_content, locate_content_dir,
    repo_content_dir,
};
pub use judge::{
    ActiveTask, CancelOutcome, CurrentJudge, JudgeManager, JudgeResult, ServiceFactory, Spawner,
    StartJudgeRequest, StartJudgeResult, TaskFuture, TaskPhase, ToolchainState, ToolchainStatus,
    limits, tokio_spawner,
};
pub use learning::{
    LearningFacts, LearningPath, LearningService, LessonNode, LessonStatus, QuizNode, QuizOutcome,
    QuizStatus, RecommendedItem, TutorialRef, UnitNode, UnitStatus, derive_learning_path,
};
pub use paths::{APP_DIR_NAME, DATA_DIR_ENV, LOG_DIR_NAME, data_root, log_dir};
pub use problems::{
    CompletionFilter, ProblemDetail, ProblemFilter, ProblemListItem, ProblemService, Solution,
};
pub use settings::{
    FONT_SIZE_DEFAULT, FONT_SIZE_MAX, FONT_SIZE_MIN, SettingsPatch, SettingsService, UserSettings,
};
pub use shutdown::{CANCEL_GRACE, ShutdownGate, ShutdownReport, begin_shutdown, mark_shutdown};
pub use storage::CodeRow;
pub use tutorials::{
    HeadingDto, TutorialDetail, TutorialProgressResult, TutorialProgressUpdate, TutorialService,
};
pub use user::{DISPLAY_NAME_MAX_CHARS, UserService, UserSummary};
