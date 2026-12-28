//! 工具链定位与 `JudgeService` 构造（从 `judge-cli` 移植；ADR-017：只认绝对路径，不读 `PATH`）。
//!
//! 定位顺序：显式目录 → `CLEARNER_TOOLCHAIN_DIR` → 从可执行文件所在目录向上找 `.toolchain/ucrt64`
//! （开发态 `target/debug` 会一路找到仓库根）→ 从当前工作目录向上。
//! 阶段 2 按 INS-003 补安装目录布局。

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use judge_core::service::{JudgeService, ToolchainConfig};
use judge_core::{OperationError, OperationErrorCode};

pub const TOOLCHAIN_ENV: &str = "CLEARNER_TOOLCHAIN_DIR";

/// 学生程序 / 编译器共用的最小环境（编译期 `PATH` 由 `ToolchainConfig::compile_env` 加上）。
pub fn base_env() -> Vec<(String, String)> {
    let systemroot = std::env::var("SYSTEMROOT").unwrap_or_else(|_| r"C:\Windows".to_string());
    vec![
        ("SYSTEMROOT".to_string(), systemroot.clone()),
        ("WINDIR".to_string(), systemroot),
    ]
}

/// 去掉 `canonicalize` 带来的 `\\?\` 前缀（`CreateProcessW` 与 gcc 参数都用普通路径）。
pub fn plain_path(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    text.strip_prefix(r"\\?\")
        .map_or_else(|| path.to_path_buf(), PathBuf::from)
}

/// 候选根目录（含 `bin/gcc.exe`）是否是一套可用的工具链。
pub fn looks_like_toolchain(dir: &Path) -> bool {
    dir.join("bin").join("gcc.exe").is_file()
}

/// 按默认顺序定位工具链；桌面端没有命令行参数，所以没有「显式目录」来源。
pub fn locate() -> Result<PathBuf, OperationError> {
    let exe_start = exe_start();
    let cwd_start = cwd_start();
    locate_with(
        std::env::var_os(TOOLCHAIN_ENV),
        exe_start.as_deref(),
        cwd_start.as_deref(),
    )
}

/// 各来源由调用方注入，便于不改进程全局环境就能测试。
pub(crate) fn locate_with(
    env_dir: Option<OsString>,
    exe_start: Option<&Path>,
    cwd_start: Option<&Path>,
) -> Result<PathBuf, OperationError> {
    if let Some(dir) = env_dir {
        let dir = absolute(&PathBuf::from(dir))?;
        if !looks_like_toolchain(&dir) {
            return Err(unavailable(
                "CLEARNER_TOOLCHAIN_DIR 指向的目录不是 ucrt64 工具链（缺 bin/gcc.exe）",
                serde_json::json!({ "dir": dir.to_string_lossy(), "source": "env" }),
            ));
        }
        return Ok(dir);
    }
    if let Some(found) = exe_start.and_then(walk_up) {
        return Ok(found);
    }
    if let Some(found) = cwd_start.and_then(walk_up) {
        return Ok(found);
    }
    Err(unavailable(
        "未找到 GCC 工具链：请先运行 fetch-toolchain，或用 CLEARNER_TOOLCHAIN_DIR 指定 ucrt64 目录",
        serde_json::json!({ "source": "none", "env": TOOLCHAIN_ENV }),
    ))
}

fn exe_start() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(plain_path))
}

fn cwd_start() -> Option<PathBuf> {
    std::env::current_dir().ok().map(|dir| plain_path(&dir))
}

fn absolute(dir: &Path) -> Result<PathBuf, OperationError> {
    std::path::absolute(dir)
        .map(|path| plain_path(&path))
        .map_err(|e| {
            unavailable(
                "无法解析工具链目录",
                serde_json::json!({ "dir": dir.to_string_lossy(), "ioError": e.to_string() }),
            )
        })
}

/// 从 `start` 逐级向上找 `.toolchain/ucrt64`。
fn walk_up(start: &Path) -> Option<PathBuf> {
    let mut dir = Some(start);
    while let Some(current) = dir {
        let candidate = current.join(".toolchain").join("ucrt64");
        if looks_like_toolchain(&candidate) {
            return Some(plain_path(&candidate));
        }
        dir = current.parent();
    }
    None
}

pub(crate) fn unavailable(message: impl Into<String>, detail: serde_json::Value) -> OperationError {
    OperationError::new(OperationErrorCode::ToolchainUnavailable, message).with_detail(detail)
}

/// 用工具链目录建判题服务；内存上限映射到 Job Object（TBD-03 默认开启）。
#[cfg(windows)]
pub fn build_service(toolchain_dir: &Path, temp_root: &Path) -> Arc<JudgeService> {
    let gcc = toolchain_dir.join("bin").join("gcc.exe");
    Arc::new(JudgeService::new(
        Arc::new(judge_windows::WindowsExecutor::new().with_memory_limit(true)),
        ToolchainConfig::with_default_flags(gcc, base_env()),
        temp_root.to_path_buf(),
    ))
}

/// 非 Windows 平台没有判题执行器（架构 §18.2）。
#[cfg(not(windows))]
pub fn build_service(_toolchain_dir: &Path, _temp_root: &Path) -> Arc<JudgeService> {
    unreachable!("非 Windows 平台不构造判题服务")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_toolchain(root: &Path) -> PathBuf {
        let toolchain = root.join("tc");
        let bin = toolchain.join("bin");
        std::fs::create_dir_all(&bin).expect("创建工具链 bin 目录");
        std::fs::write(bin.join("gcc.exe"), b"").expect("创建模拟 gcc");
        toolchain
    }

    #[test]
    fn env_relative_path_resolves_to_absolute() {
        let temp = tempfile::tempdir().expect("临时目录");
        let toolchain = fake_toolchain(temp.path());
        let found = locate_with(Some(OsString::from(toolchain.clone())), None, None)
            .expect("环境变量路径应被解析");
        assert!(found.is_absolute());
        assert_eq!(found, toolchain);
    }

    #[test]
    fn walks_up_from_exe_then_cwd() {
        let temp = tempfile::tempdir().expect("临时目录");
        let work = temp.path().join("a").join("b");
        std::fs::create_dir_all(&work).expect("创建工作目录");
        let nested = work.join(".toolchain").join("ucrt64");
        std::fs::create_dir_all(nested.join("bin")).expect("创建嵌套工具链");
        std::fs::write(nested.join("bin").join("gcc.exe"), b"").expect("创建模拟 gcc");

        let exe_dir = work.join("target").join("debug");
        let found =
            locate_with(None, Some(&exe_dir), Some(temp.path())).expect("应从 exe 目录向上找到");
        assert_eq!(found, nested);
    }

    #[test]
    fn missing_toolchain_is_toolchain_unavailable() {
        let temp = tempfile::tempdir().expect("临时目录");
        let err = locate_with(None, Some(temp.path()), None).expect_err("应失败");
        assert_eq!(err.code, OperationErrorCode::ToolchainUnavailable);
        assert!(!err.retryable);
    }
}
