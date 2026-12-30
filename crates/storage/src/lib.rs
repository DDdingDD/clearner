//! `storage`：桌面端的 `SQLite` 持久化、代码文件原子写与启动期恢复（架构 §12）。
//!
//! 这是 workspace 里**唯一**写 SQL 的地方；应用层（`application`）只通过这里的类型访问数据。
//! 存储故障统一映射为 `judge_core::OperationError`，不新增错误码（SRS 7.9 闭集）。
//!
//! 模块一览：
//! - [`sqlite`]：连接、`PRAGMA`（WAL / NORMAL / 外键 / `busy_timeout`）与 `sqlx::migrate!`；
//! - [`users`] / [`settings`]：用户档案（含阶段 2(a) 的重命名 / 删除）、应用级白名单设置与每用户设置（`app_settings` / `user_settings`）；
//! - [`code_files`]：`problem_progress` 行 + `users/<uid>/code/<pid>/main.c` 的原子保存与模板恢复（§12.3）；
//! - [`submissions`]：任务级判题摘要（每题保留 20 条）与 SUBMIT + AC 完成事实；
//! - [`tutorial_progress`]：教程已读状态与最近阅读锚点（`tutorial_progress`，阶段 1(b)）；
//! - [`quiz`]：测验成绩 `quiz_attempts`（只追加）与草稿 `quiz_drafts`，以及 `clear_user_progress` 事务（阶段 1(c)）；
//! - [`recovery`]：启动期清扫 `tmp/`、消费 `pending_cleanup`、按三条崩溃规则修复代码目录；
//! - [`error`]：`StorageError` 及其到 `OperationError` 的映射。

pub mod code_files;
pub mod error;
pub mod quiz;
pub mod recovery;
pub mod settings;
pub mod sqlite;
pub mod submissions;
pub mod tutorial_progress;
pub mod users;

pub use code_files::{CODE_FILE_NAME, CodeRow, ProgressRow, StoredCode};
pub use error::StorageError;
pub use quiz::{
    ClearProgressReport, DraftRow, InsertAttempt, NewQuizAttempt, QuizAttemptRow, QuizOutcomeRow,
};
pub use recovery::{PendingCleanupRow, ProblemTemplates, RecoveryReport, UNKNOWN_CONTENT_VERSION};
pub use settings::USER_SETTING_FONT_SIZE;
pub use sqlite::{OpenOptions, Storage};
pub use submissions::{Completion, NewSubmission, SUBMISSIONS_KEEP, SubmissionSummary};
pub use tutorial_progress::{NewTutorialProgress, TutorialProgressRow};
pub use users::{DeleteUserReport, UserRow};
