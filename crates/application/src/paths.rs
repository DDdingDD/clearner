//! 数据根目录（架构 §12.1）：`%LOCALAPPDATA%\Clearner`，可用 `CLEARNER_DATA_DIR` 覆盖。
//!
//! 覆盖变量只用于开发与测试隔离；正式运行不设置时回落到系统目录。

use std::path::PathBuf;

use judge_core::{OperationError, OperationErrorCode};

pub const DATA_DIR_ENV: &str = "CLEARNER_DATA_DIR";
pub const APP_DIR_NAME: &str = "Clearner";
pub const LOG_DIR_NAME: &str = "logs";

/// 数据根目录：环境变量（必须是绝对路径）→ `dirs::data_local_dir()/Clearner`。
pub fn data_root() -> Result<PathBuf, OperationError> {
    if let Some(dir) = std::env::var_os(DATA_DIR_ENV) {
        let dir = PathBuf::from(dir);
        if !dir.is_absolute() {
            return Err(
                OperationError::from_code(OperationErrorCode::InternalError).with_detail(
                    serde_json::json!({
                        "reason": "data-dir-not-absolute",
                        "env": DATA_DIR_ENV,
                        "dir": dir.to_string_lossy(),
                    }),
                ),
            );
        }
        return Ok(dir);
    }
    dirs::data_local_dir()
        .map(|base| base.join(APP_DIR_NAME))
        .ok_or_else(|| {
            OperationError::from_code(OperationErrorCode::InternalError)
                .with_detail(serde_json::json!({ "reason": "local-app-data-unavailable" }))
        })
}

/// 日志目录 `<root>\logs`（架构 §12.1）。
pub fn log_dir(root: &std::path::Path) -> PathBuf {
    root.join(LOG_DIR_NAME)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_dir_is_under_root() {
        assert_eq!(
            log_dir(std::path::Path::new(r"C:\data")),
            PathBuf::from(r"C:\data\logs")
        );
    }
}
