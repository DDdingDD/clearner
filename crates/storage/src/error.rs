//! 存储层错误及其到 `OperationError`（SRS 7.9）的映射。
//!
//! 不新增错误码：`judge-core` 的 21 个操作错误码是闭集，存储故障只能映射到其中已有的码。

use std::path::PathBuf;

use judge_core::{OperationError, OperationErrorCode};

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("数据库连接失败: {0}")]
    Connect(String),

    #[error("数据库迁移失败: {0}")]
    Migration(String),

    #[error("数据库无法打开或校验失败: {0}")]
    Corrupt(String),

    #[error("数据库操作失败: {0}")]
    Query(#[from] sqlx::Error),

    #[error("文件操作失败（{path}）: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("陈旧写：当前 generation={current}，请求 generation={requested}")]
    StaleGeneration { current: i64, requested: i64 },

    #[error("陈旧写：当前 revision={current}，请求 revision={requested}")]
    StaleRevision { current: i64, requested: i64 },

    #[error("内部错误: {0}")]
    Internal(String),
}

impl StorageError {
    /// 构造带路径上下文的文件错误。
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    /// 映射到面向用户的 `OperationError`（SRS 7.9）；`detail` 只供诊断，不进 UI。
    pub fn to_operation(&self) -> OperationError {
        match self {
            StorageError::Connect(message) => OperationError::from_code(
                OperationErrorCode::DbCorrupt,
            )
            .with_detail(serde_json::json!({ "stage": "connect", "message": message })),
            StorageError::Migration(message) => OperationError::from_code(
                OperationErrorCode::DbMigrationFailed,
            )
            .with_detail(serde_json::json!({ "message": message })),
            StorageError::Corrupt(message) => OperationError::from_code(
                OperationErrorCode::DbCorrupt,
            )
            .with_detail(serde_json::json!({ "message": message })),
            StorageError::StaleGeneration {
                current,
                requested,
            } => OperationError::from_code(OperationErrorCode::StaleGeneration).with_detail(
                serde_json::json!({ "currentGeneration": current, "requestedGeneration": requested }),
            ),
            StorageError::StaleRevision {
                current,
                requested,
            } => OperationError::from_code(OperationErrorCode::StaleRevision).with_detail(
                serde_json::json!({ "currentRevision": current, "requestedRevision": requested }),
            ),
            StorageError::Io { path, source } => {
                let code = match source.kind() {
                    std::io::ErrorKind::StorageFull => OperationErrorCode::DiskFull,
                    std::io::ErrorKind::PermissionDenied => {
                        OperationErrorCode::PathPermissionDenied
                    }
                    _ => OperationErrorCode::SaveFailed,
                };
                OperationError::from_code(code).with_detail(serde_json::json!({
                    "path": path.to_string_lossy(),
                    "ioError": source.to_string(),
                }))
            }
            StorageError::Query(_) | StorageError::Internal(_) => {
                OperationError::from_code(OperationErrorCode::InternalError).with_detail(
                    serde_json::json!({ "message": self.to_string() }),
                )
            }
        }
    }
}

impl From<StorageError> for OperationError {
    fn from(value: StorageError) -> Self {
        value.to_operation()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn io_errors_map_by_kind() {
        let full = StorageError::io(
            std::path::Path::new("x"),
            std::io::Error::new(std::io::ErrorKind::StorageFull, "disk full"),
        );
        assert_eq!(full.to_operation().code, OperationErrorCode::DiskFull);

        let denied = StorageError::io(
            std::path::Path::new("x"),
            std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied"),
        );
        assert_eq!(
            denied.to_operation().code,
            OperationErrorCode::PathPermissionDenied
        );

        let other = StorageError::io(std::path::Path::new("x"), std::io::Error::other("boom"));
        assert_eq!(other.to_operation().code, OperationErrorCode::SaveFailed);
    }

    #[test]
    fn stale_errors_keep_their_code_and_retryable_flag() {
        let stale = StorageError::StaleRevision {
            current: 3,
            requested: 2,
        };
        let operation = stale.to_operation();
        assert_eq!(operation.code, OperationErrorCode::StaleRevision);
        assert!(!operation.retryable);
    }
}
