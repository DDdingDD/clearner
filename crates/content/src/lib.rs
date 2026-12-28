//! `content`：内容包（`content/` 目录）的读取、索引与校验（架构 §13）。
//!
//! 内容包是只读的随包资源；本 crate 不判题、不读数据库、不依赖 Tauri：
//! - [`ids`]：ID 语法与 Windows 保留名；
//! - [`error`]：[`ContentError`] 及其到 `OperationError`（`CONTENT_NOT_FOUND` / `CONTENT_CORRUPT`）的映射；
//! - [`markdown`]：ATX 标题、`{#id}` 锚点与 ```` ```c runnable ```` 示例扫描（与前端锚点插件同一约定）；
//! - [`models`]：磁盘 JSON 的 `serde` 形状（`deny_unknown_fields`）；
//! - [`pack`]：[`ContentPack`] 加载器与按需读盘访问器；
//! - [`validate`]：关联完整性、用例编号、锚点与测验分值的语义校验。
//!
//! 运行期只做结构 + 语义校验；JSON Schema、编码与数量策略由 `tools/content-lint` 负责。

pub mod error;
pub mod ids;
pub mod markdown;
pub mod models;
pub mod pack;
pub mod validate;

pub use error::ContentError;
pub use ids::{ID_MAX_CHARS, ID_PATTERN, is_valid_id, is_windows_reserved};
pub use markdown::{
    Fence, Heading, RunnableExample, parse_headings, runnable_examples, scan_fences,
};
pub use models::{
    CaseSpec, Difficulty, LessonMeta, Manifest, ProblemMeta, ProblemRecord, ProblemType, Question,
    QuestionKind, QuizMeta, QuizOption, TutorialMeta, TutorialRecord, UnitMeta,
};
pub use pack::{ContentKind, ContentPack, MANIFEST_FILE, TUTORIAL_INDEX_FILE};
pub use validate::{Issue, IssueKind, validate};
