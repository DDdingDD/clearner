//! 操作错误（SRS 7.9）与判题系统错误子码（SRS 7.9 说明 1，架构 8.3）。
//!
//! 两套错误**正交**：`OperationError` 描述「这次请求为什么没能成立」（可重试、面向用户），
//! 只在进入 `JudgeService` **之前**或基础设施故障时出现；判题结论（WA/TLE/RE…）走
//! `JudgeReport.status`，绝不用 `OperationError` 表达（SRS 7.9）。

use std::fmt;

use serde::{Deserialize, Serialize};

/// SRS 7.9 表中全部 21 个错误码；`retryable` 直接取自该表「可重试」列。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OperationErrorCode {
    SaveFailed,
    SourceTooLarge,
    SourceJudgeLimit,
    StaleRevision,
    StaleGeneration,
    SessionExpired,
    TaskInProgress,
    UserSwitchBlocked,
    UserDeleteBlocked,
    ContentNotFound,
    ContentCorrupt,
    ToolchainUnavailable,
    ToolchainIntegrityFailed,
    QuizContentInvalid,
    QuizAttemptConflict,
    QuizStorageFailed,
    DbMigrationFailed,
    DbCorrupt,
    DiskFull,
    PathPermissionDenied,
    InternalError,
}

impl OperationErrorCode {
    pub const ALL: [OperationErrorCode; 21] = [
        OperationErrorCode::SaveFailed,
        OperationErrorCode::SourceTooLarge,
        OperationErrorCode::SourceJudgeLimit,
        OperationErrorCode::StaleRevision,
        OperationErrorCode::StaleGeneration,
        OperationErrorCode::SessionExpired,
        OperationErrorCode::TaskInProgress,
        OperationErrorCode::UserSwitchBlocked,
        OperationErrorCode::UserDeleteBlocked,
        OperationErrorCode::ContentNotFound,
        OperationErrorCode::ContentCorrupt,
        OperationErrorCode::ToolchainUnavailable,
        OperationErrorCode::ToolchainIntegrityFailed,
        OperationErrorCode::QuizContentInvalid,
        OperationErrorCode::QuizAttemptConflict,
        OperationErrorCode::QuizStorageFailed,
        OperationErrorCode::DbMigrationFailed,
        OperationErrorCode::DbCorrupt,
        OperationErrorCode::DiskFull,
        OperationErrorCode::PathPermissionDenied,
        OperationErrorCode::InternalError,
    ];

    /// SRS 7.9 表中「可重试」为「是」的六个错误码。
    pub fn retryable(self) -> bool {
        matches!(
            self,
            OperationErrorCode::SaveFailed
                | OperationErrorCode::TaskInProgress
                | OperationErrorCode::UserSwitchBlocked
                | OperationErrorCode::QuizStorageFailed
                | OperationErrorCode::DiskFull
                | OperationErrorCode::InternalError
        )
    }

    /// 默认中文文案（取 SRS 7.9「触发条件」列的语义）。
    pub fn default_message(self) -> &'static str {
        match self {
            OperationErrorCode::SaveFailed => "代码保存失败",
            OperationErrorCode::SourceTooLarge => "源码超过保存上限（2 MB），无法保存",
            OperationErrorCode::SourceJudgeLimit => "源码超过 64 KiB 判题上限，请精简后再运行",
            OperationErrorCode::StaleRevision => "内容已在别处更新，请刷新编辑器",
            OperationErrorCode::StaleGeneration => "内容已被重置，请重新加载代码",
            OperationErrorCode::SessionExpired => "会话已失效，请重新进入",
            OperationErrorCode::TaskInProgress => "已有判题任务正在进行，请等待或取消",
            OperationErrorCode::UserSwitchBlocked => "请先完成或取消当前任务，再切换用户",
            OperationErrorCode::UserDeleteBlocked => "无法删除当前用户或最后一个档案",
            OperationErrorCode::ContentNotFound => "内容不存在",
            OperationErrorCode::ContentCorrupt => "题目内容损坏",
            OperationErrorCode::ToolchainUnavailable => "判题工具链不可用",
            OperationErrorCode::ToolchainIntegrityFailed => "判题工具链校验失败",
            OperationErrorCode::QuizContentInvalid => "测验内容无效",
            OperationErrorCode::QuizAttemptConflict => "测验提交冲突",
            OperationErrorCode::QuizStorageFailed => "成绩写入失败",
            OperationErrorCode::DbMigrationFailed => "数据库迁移失败",
            OperationErrorCode::DbCorrupt => "数据库无法打开或校验失败",
            OperationErrorCode::DiskFull => "磁盘空间不足",
            OperationErrorCode::PathPermissionDenied => "数据目录或临时目录无权限",
            OperationErrorCode::InternalError => "内部错误",
        }
    }
}

impl fmt::Display for OperationErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            &serde_json::to_value(self)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default(),
        )
    }
}

/// 用户操作错误；`message` 面向用户（中文），`detail` 供诊断，不进 UI（SRS 7.9）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationError {
    pub code: OperationErrorCode,
    pub message: String,
    pub retryable: bool,
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub detail: serde_json::Value,
}

impl OperationError {
    pub fn new(code: OperationErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            retryable: code.retryable(),
            detail: serde_json::Value::Null,
        }
    }

    /// 使用 SRS 7.9 的默认文案。
    pub fn from_code(code: OperationErrorCode) -> Self {
        Self::new(code, code.default_message())
    }

    #[must_use]
    pub fn with_detail(mut self, detail: serde_json::Value) -> Self {
        self.detail = detail;
        self
    }

    /// 源码超过判题上限（SRS 7.7 / 7.9 `SOURCE_JUDGE_LIMIT`）。
    pub fn source_judge_limit(actual_bytes: usize, limit_bytes: u64) -> Self {
        Self::from_code(OperationErrorCode::SourceJudgeLimit).with_detail(serde_json::json!({
            "actualBytes": actual_bytes,
            "limitBytes": limit_bytes,
        }))
    }
}

impl fmt::Display for OperationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for OperationError {}

/// `JudgeReport.systemErrorCode` 的取值（SRS 7.9 说明 1）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SystemErrorCode {
    ToolchainUnavailable,
    ToolchainIntegrityFailed,
    ContentCorrupt,
    CleanupTimeout,
    TaskDeadlineExceeded,
    DiskFull,
    InternalError,
}

impl SystemErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            SystemErrorCode::ToolchainUnavailable => "TOOLCHAIN_UNAVAILABLE",
            SystemErrorCode::ToolchainIntegrityFailed => "TOOLCHAIN_INTEGRITY_FAILED",
            SystemErrorCode::ContentCorrupt => "CONTENT_CORRUPT",
            SystemErrorCode::CleanupTimeout => "CLEANUP_TIMEOUT",
            SystemErrorCode::TaskDeadlineExceeded => "TASK_DEADLINE_EXCEEDED",
            SystemErrorCode::DiskFull => "DISK_FULL",
            SystemErrorCode::InternalError => "INTERNAL_ERROR",
        }
    }

    /// 可展示给用户的中文说明（SRS 7.8：系统错误对用户表现为可重试的错误，不算作学生失败）。
    pub fn display_message(self) -> &'static str {
        match self {
            SystemErrorCode::ToolchainUnavailable => {
                "判题工具链不可用，请重试；若反复出现请修复安装"
            }
            SystemErrorCode::ToolchainIntegrityFailed => "判题工具链校验失败，请修复安装",
            SystemErrorCode::ContentCorrupt => "题目内容损坏，请重新导入题目",
            SystemErrorCode::CleanupTimeout => "临时文件清理超时，请稍后重试",
            SystemErrorCode::TaskDeadlineExceeded => "判题超过总时长上限，请重试",
            SystemErrorCode::DiskFull => "磁盘空间不足，请清理后重试",
            SystemErrorCode::InternalError => "判题服务内部错误，请重试",
        }
    }
}

impl fmt::Display for SystemErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SRS 7.9：全部 21 个错误码逐行对照表（字面量 + 可重试），且都有默认文案。
    #[test]
    fn all_codes_match_srs_table() {
        let table: [(OperationErrorCode, &str, bool); 21] = [
            (OperationErrorCode::SaveFailed, "SAVE_FAILED", true),
            (
                OperationErrorCode::SourceTooLarge,
                "SOURCE_TOO_LARGE",
                false,
            ),
            (
                OperationErrorCode::SourceJudgeLimit,
                "SOURCE_JUDGE_LIMIT",
                false,
            ),
            (OperationErrorCode::StaleRevision, "STALE_REVISION", false),
            (
                OperationErrorCode::StaleGeneration,
                "STALE_GENERATION",
                false,
            ),
            (OperationErrorCode::SessionExpired, "SESSION_EXPIRED", false),
            (OperationErrorCode::TaskInProgress, "TASK_IN_PROGRESS", true),
            (
                OperationErrorCode::UserSwitchBlocked,
                "USER_SWITCH_BLOCKED",
                true,
            ),
            (
                OperationErrorCode::UserDeleteBlocked,
                "USER_DELETE_BLOCKED",
                false,
            ),
            (
                OperationErrorCode::ContentNotFound,
                "CONTENT_NOT_FOUND",
                false,
            ),
            (OperationErrorCode::ContentCorrupt, "CONTENT_CORRUPT", false),
            (
                OperationErrorCode::ToolchainUnavailable,
                "TOOLCHAIN_UNAVAILABLE",
                false,
            ),
            (
                OperationErrorCode::ToolchainIntegrityFailed,
                "TOOLCHAIN_INTEGRITY_FAILED",
                false,
            ),
            (
                OperationErrorCode::QuizContentInvalid,
                "QUIZ_CONTENT_INVALID",
                false,
            ),
            (
                OperationErrorCode::QuizAttemptConflict,
                "QUIZ_ATTEMPT_CONFLICT",
                false,
            ),
            (
                OperationErrorCode::QuizStorageFailed,
                "QUIZ_STORAGE_FAILED",
                true,
            ),
            (
                OperationErrorCode::DbMigrationFailed,
                "DB_MIGRATION_FAILED",
                false,
            ),
            (OperationErrorCode::DbCorrupt, "DB_CORRUPT", false),
            (OperationErrorCode::DiskFull, "DISK_FULL", true),
            (
                OperationErrorCode::PathPermissionDenied,
                "PATH_PERMISSION_DENIED",
                false,
            ),
            (OperationErrorCode::InternalError, "INTERNAL_ERROR", true),
        ];
        for (code, literal, retryable) in table {
            assert_eq!(serde_json::to_value(code).unwrap(), literal, "{code:?}");
            assert_eq!(code.retryable(), retryable, "{code:?}");
            assert_eq!(code.to_string(), literal);
            assert!(!code.default_message().is_empty());
            assert_eq!(OperationError::from_code(code).retryable, retryable);
        }
        // 枚举顺序即 SRS 表顺序，避免增删时漏改测试。
        for (idx, code) in OperationErrorCode::ALL.iter().enumerate() {
            assert_eq!(*code, table[idx].0);
        }
    }

    /// SRS 7.9 说明 1：操作错误与判题状态正交 —— 这里不会出现任何判题状态字面量。
    #[test]
    fn operation_errors_never_carry_judge_status() {
        let err = OperationError::source_judge_limit(70_000, 65_536);
        assert_eq!(err.code, OperationErrorCode::SourceJudgeLimit);
        assert!(!err.retryable);
        let json = serde_json::to_value(&err).unwrap();
        assert_eq!(json["code"], "SOURCE_JUDGE_LIMIT");
        assert_eq!(json["retryable"], false);
        assert_eq!(json["detail"]["actualBytes"], 70_000);
        assert_eq!(json["detail"]["limitBytes"], 65_536);
        assert!(!json.to_string().contains("CE\""));
        // 无 detail 时不输出该字段。
        let plain = serde_json::to_value(OperationError::from_code(
            OperationErrorCode::TaskInProgress,
        ))
        .unwrap();
        assert!(plain.get("detail").is_none());
        assert_eq!(plain["retryable"], true);
    }

    #[test]
    fn system_error_codes_use_protocol_literals() {
        let json = serde_json::to_value(SystemErrorCode::TaskDeadlineExceeded).unwrap();
        assert_eq!(json, "TASK_DEADLINE_EXCEEDED");
        assert_eq!(
            SystemErrorCode::CleanupTimeout.to_string(),
            "CLEANUP_TIMEOUT"
        );
    }
}
