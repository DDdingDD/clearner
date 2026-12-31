//! 应用层（架构 §9）：用例编排、`(userId, problemId)` 临界区、应用级协调区与会话轮换、Task Manager、
//! 工具链定位与三段自检（INS-003）、学习路径派生、教程阅读进度、每用户设置、测验、
//! 切换用户 / 清空进度 / 重命名 / 删除档案与第三方许可。
//!
//! 本 crate 不依赖 Tauri：桌面层通过 [`judge::Spawner`] 注入运行时、通过 [`boot::AppServices`]
//! 取得服务。判题决策全部在 `judge-core`、判分全部在 `quiz-core`，这里只做状态机与文件/数据库编排。
//! 判题服务的派发用 `tokio` 定时器与 `spawn`，测试用 `#[tokio::test]` 直接驱动。

pub mod account;
pub mod boot;
mod clock;
pub mod code;
pub mod content_source;
pub mod judge;
pub mod learning;
pub mod notices;
pub mod paths;
pub mod problems;
pub mod quiz;
pub mod session;
pub mod settings;
pub mod shutdown;
pub mod toolchain;
pub mod tutorials;
pub mod user;

pub use account::{clear_progress, delete_user, rename_user, switch_user};
pub use boot::{
    AppServices, BootContext, PROGRESS_INTERVAL, StartupReport, boot_context, bootstrap,
    check_toolchain, check_toolchain_with, verify_toolchain, verify_toolchain_with,
};
pub use code::{CodeService, CodeSnapshot, ResetCodeResult, SaveCodeRequest, UserContext};
pub use content_source::{
    CONTENT_DIR_ENV, ContentTemplates, load_content, load_default_content, locate_content_dir,
    repo_content_dir,
};
pub use judge::{
    ActiveTask, CancelOutcome, CurrentJudge, JudgeManager, JudgeResult, ServiceFactory, Spawner,
    StartJudgeRequest, StartJudgeResult, TaskFuture, TaskPhase, ToolchainProgress, ToolchainState,
    ToolchainStatus, limits, tokio_spawner,
};
pub use learning::{
    LearningFacts, LearningPath, LearningService, LessonNode, LessonStatus, QuizNode, QuizOutcome,
    QuizStatus, RecommendedItem, TutorialRef, UnitNode, UnitStatus, derive_learning_path,
};
pub use notices::{
    LICENSES_FILE, LicenseText, NoticeEntry, NoticeGroup, ThirdPartyNotices, license_text,
    third_party_notices,
};
pub use paths::{APP_DIR_NAME, DATA_DIR_ENV, LOG_DIR_NAME, data_root, log_dir};
pub use problems::{
    CompletionFilter, ProblemDetail, ProblemFilter, ProblemListItem, ProblemService, Solution,
};
pub use quiz::{
    CLIENT_ATTEMPT_ID_MAX_CHARS, QuizAttemptDetail, QuizAttemptSummary, QuizDraft, QuizOptionView,
    QuizQuestionOutcome, QuizQuestionView, QuizService, QuizView, SubmitQuizRequest,
};
pub use session::{Coordination, SessionRing, new_coordination};
pub use settings::{
    FONT_SIZE_DEFAULT, FONT_SIZE_MAX, FONT_SIZE_MIN, SettingsPatch, SettingsService, UserSettings,
};
pub use shutdown::{CANCEL_GRACE, ShutdownGate, ShutdownReport, begin_shutdown, mark_shutdown};
pub use storage::CodeRow;
pub use toolchain::{
    FileSizeMismatch, FullVerify, INTEGRITY_DETAIL_LIMIT, IntegrityRecord, ToolchainFileEntry,
    ToolchainFiles, ToolchainIntegrityDetail,
};
pub use tutorials::{
    HeadingDto, TutorialDetail, TutorialProgressResult, TutorialProgressUpdate, TutorialService,
};
pub use user::{DISPLAY_NAME_MAX_CHARS, UserService, UserSummary};
