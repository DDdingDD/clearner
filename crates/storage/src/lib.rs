//! `storage`：桌面端的 `SQLite` 持久化、代码文件原子写与启动期恢复（架构 §12）。
//!
//! 这是 workspace 里**唯一**写 SQL 的地方；应用层（`application`）只通过这里的类型访问数据。
//! 存储故障统一映射为 `judge_core::OperationError`，不新增错误码（SRS 7.9 闭集）。
//!
//! 模块一览：
//! - [`sqlite`]：连接、`PRAGMA`（WAL / NORMAL / 外键 / `busy_timeout`）与 `sqlx::migrate!`；
//! - [`users`] / [`settings`]：用户档案与应用级白名单设置；
//! - [`code_files`]：`problem_progress` 行 + `users/<uid>/code/<pid>/main.c` 的原子保存（§12.3）；
//! - [`recovery`]：启动期清扫 `tmp/`、消费 `pending_cleanup`、按三条崩溃规则修复代码目录；
//! - [`error`]：`StorageError` 及其到 `OperationError` 的映射。

pub mod code_files;
pub mod error;
pub mod recovery;
pub mod settings;
pub mod sqlite;
pub mod users;

pub use code_files::{CODE_FILE_NAME, CodeRow, ProgressRow, StoredCode};
pub use error::StorageError;
pub use recovery::{PendingCleanupRow, ProblemTemplates, RecoveryReport, UNKNOWN_CONTENT_VERSION};
pub use sqlite::{OpenOptions, Storage};
pub use users::UserRow;
