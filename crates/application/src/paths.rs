//! 数据根目录（架构 §12.1）：`%LOCALAPPDATA%\com.clearner.desktop`，可用 `CLEARNER_DATA_DIR` 覆盖。
//!
//! 目录名必须与 `tauri.conf.json` 的 `identifier`（= Tauri `app_local_data_dir()` = NSIS 卸载器的
//! `${BUNDLEID}`）相同：WebView2 的用户数据目录 `EBWebView\` 由 Tauri 放在同一目录下，卸载器
//! 「删除应用数据」勾选框删的也是它（SRS DAT-006）。桌面壳的 `tests/data_dir.rs` 钉死这层相等。
//! 阶段 2(b) 起不再用 `Clearner`：NSIS `currentUser` 模式的安装目录默认就是 `%LOCALAPPDATA%\Clearner`，
//! 用户数据与程序目录必须分离（SRS DAT-001）；没有已发布用户，不做迁移。
//!
//! 覆盖变量只用于开发与测试隔离；正式运行不设置时回落到系统目录。

use std::ffi::OsString;
use std::path::PathBuf;

use judge_core::{OperationError, OperationErrorCode};

pub const DATA_DIR_ENV: &str = "CLEARNER_DATA_DIR";
pub const APP_DIR_NAME: &str = "com.clearner.desktop";
pub const LOG_DIR_NAME: &str = "logs";

/// 数据根目录：环境变量（必须是绝对路径）→ `dirs::data_local_dir()/com.clearner.desktop`。
pub fn data_root() -> Result<PathBuf, OperationError> {
    data_root_from(std::env::var_os(DATA_DIR_ENV))
}

/// [`data_root`] 的纯函数形式：`override_dir` 是已经读出的环境变量值，测试不碰进程环境。
fn data_root_from(override_dir: Option<OsString>) -> Result<PathBuf, OperationError> {
    if let Some(dir) = override_dir {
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

    fn reason_of(error: &OperationError) -> String {
        error
            .detail
            .get("reason")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    #[test]
    fn log_dir_is_under_root() {
        assert_eq!(
            log_dir(std::path::Path::new(r"C:\data")),
            PathBuf::from(r"C:\data\logs")
        );
    }

    #[test]
    fn override_must_be_absolute() {
        let error = data_root_from(Some(OsString::from("relative\\data"))).unwrap_err();
        assert_eq!(error.code, OperationErrorCode::InternalError);
        assert_eq!(reason_of(&error), "data-dir-not-absolute");
        assert_eq!(
            error.detail.get("dir"),
            Some(&serde_json::json!("relative\\data"))
        );
        assert_eq!(
            error.detail.get("env"),
            Some(&serde_json::json!(DATA_DIR_ENV))
        );
    }

    #[test]
    fn absolute_override_is_returned_verbatim() {
        assert_eq!(
            data_root_from(Some(OsString::from(r"C:\clearner-test"))).unwrap(),
            PathBuf::from(r"C:\clearner-test")
        );
        assert_eq!(
            data_root_from(Some(OsString::from(r"\\server\share\data"))).unwrap(),
            PathBuf::from(r"\\server\share\data")
        );
    }

    #[test]
    fn default_dir_name_is_the_bundle_identifier() {
        // 只钉常量；与 tauri.conf.json identifier / NSIS ${BUNDLEID} 的相等由桌面壳 tests/data_dir.rs 钉死。
        assert_eq!(APP_DIR_NAME, "com.clearner.desktop");
    }
}
