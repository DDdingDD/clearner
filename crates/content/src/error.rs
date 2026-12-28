//! 内容包错误及其到 `OperationError` 的映射。
//!
//! 不新增错误码：缺失 → `CONTENT_NOT_FOUND`，损坏与读取失败 → `CONTENT_CORRUPT`（SRS 7.9 闭集）。
//! `detail` 带路径与原因，只进日志，不进 UI。

use std::path::{Path, PathBuf};

use judge_core::{OperationError, OperationErrorCode};

#[derive(Debug, thiserror::Error)]
pub enum ContentError {
    /// 请求的内容 ID 不存在，或必需文件缺失。
    #[error("内容不存在：{what}")]
    NotFound { what: String },

    /// 文件存在但内容不合法（JSON 结构、ID 语法、关联断链、锚点重复……）。
    #[error("内容包损坏（{path}）：{reason}")]
    Corrupt { path: PathBuf, reason: String },

    #[error("内容读取失败（{path}）：{source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl ContentError {
    pub fn not_found(what: impl Into<String>) -> Self {
        Self::NotFound { what: what.into() }
    }

    pub fn corrupt(path: impl Into<PathBuf>, reason: impl Into<String>) -> Self {
        Self::Corrupt {
            path: path.into(),
            reason: reason.into(),
        }
    }

    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    /// 映射为面向用户的 `OperationError`。
    pub fn to_operation(&self) -> OperationError {
        match self {
            ContentError::NotFound { what } => {
                OperationError::new(OperationErrorCode::ContentNotFound, "内容不存在或尚未导入")
                    .with_detail(serde_json::json!({ "what": what }))
            }
            ContentError::Corrupt { path, reason } => OperationError::new(
                OperationErrorCode::ContentCorrupt,
                "内容包损坏，请重新安装或修复内容",
            )
            .with_detail(serde_json::json!({
                "path": path.to_string_lossy(),
                "reason": reason,
            })),
            ContentError::Io { path, source } => {
                OperationError::new(OperationErrorCode::ContentCorrupt, "内容包无法读取")
                    .with_detail(serde_json::json!({
                        "path": path.to_string_lossy(),
                        "ioError": source.to_string(),
                    }))
            }
        }
    }

    /// 问题所在路径（日志用）。
    pub fn path(&self) -> Option<&Path> {
        match self {
            ContentError::NotFound { .. } => None,
            ContentError::Corrupt { path, .. } | ContentError::Io { path, .. } => Some(path),
        }
    }
}

impl From<ContentError> for OperationError {
    fn from(value: ContentError) -> Self {
        value.to_operation()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_to_closed_error_codes() {
        let not_found = ContentError::not_found("problem/nope");
        assert_eq!(
            not_found.to_operation().code,
            OperationErrorCode::ContentNotFound
        );

        let corrupt = ContentError::corrupt("content/units/x/unit.json", "缺字段");
        let operation = corrupt.to_operation();
        assert_eq!(operation.code, OperationErrorCode::ContentCorrupt);
        assert!(!operation.retryable);

        let io = ContentError::io("content/x", std::io::Error::other("denied"));
        assert_eq!(io.to_operation().code, OperationErrorCode::ContentCorrupt);
    }
}
