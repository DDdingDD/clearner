//! 工具链定位与 `JudgeService` 构造。
//!
//! 顺序：显式目录 → `CLEARNER_TOOLCHAIN_DIR` → 从当前目录向上查找 `.toolchain/ucrt64`。
//! 无论哪种来源，最终都只认绝对路径（ADR-017：不读 PATH 上的 gcc）。

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use judge_core::service::{JudgeService, ToolchainConfig};

/// 学生程序 / 编译器共用的最小环境（编译期 PATH 由 `ToolchainConfig::compile_env` 加上）。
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

/// 解析工具链目录：显式参数 → 环境变量 → 从 `start` 逐级向上找 `.toolchain/ucrt64`。
pub fn locate(explicit: Option<&Path>, start: &Path) -> anyhow::Result<PathBuf> {
    locate_with_env(explicit, start, std::env::var_os("CLEARNER_TOOLCHAIN_DIR"))
}

/// 环境值由调用方注入，便于在不修改进程全局环境的情况下测试。
fn locate_with_env(
    explicit: Option<&Path>,
    start: &Path,
    env_dir: Option<OsString>,
) -> anyhow::Result<PathBuf> {
    if let Some(dir) = explicit {
        let dir = resolve_from_start(dir, start)?;
        if !looks_like_toolchain(&dir) {
            bail!(
                "目录不是 ucrt64 工具链（缺 bin/gcc.exe）: {}",
                dir.display()
            );
        }
        return Ok(dir);
    }
    if let Some(dir) = env_dir {
        let dir = resolve_from_start(Path::new(&dir), start)?;
        if !looks_like_toolchain(&dir) {
            bail!(
                "CLEARNER_TOOLCHAIN_DIR 指向的目录不是 ucrt64 工具链: {}",
                dir.display()
            );
        }
        return Ok(dir);
    }
    let start = plain_path(
        &start
            .canonicalize()
            .with_context(|| format!("无法解析当前目录: {}", start.display()))?,
    );
    let mut dir = Some(start.as_path());
    while let Some(current) = dir {
        let candidate = current.join(".toolchain").join("ucrt64");
        if looks_like_toolchain(&candidate) {
            return Ok(candidate);
        }
        dir = current.parent();
    }
    bail!(
        "未找到工具链：请用 --toolchain <ucrt64 目录> 或 CLEARNER_TOOLCHAIN_DIR 指定（或先运行 cargo run -p fetch-toolchain -- fetch）"
    )
}

/// 显式参数与环境变量中的相对路径都相对于本次调用的 `start` 解析。
fn resolve_from_start(dir: &Path, start: &Path) -> anyhow::Result<PathBuf> {
    std::path::absolute(start.join(dir))
        .map(|path| plain_path(&path))
        .with_context(|| format!("无法解析工具链目录: {}", dir.display()))
}

/// 用工具链目录建判题服务。`memory_limit` 对应 `WindowsExecutor::with_memory_limit`（TBD-03：默认开启）。
pub fn build_service(
    toolchain_dir: &Path,
    flags: &[String],
    temp_root: &Path,
    memory_limit: bool,
) -> anyhow::Result<JudgeService> {
    let gcc = toolchain_dir.join("bin").join("gcc.exe");
    let toolchain = if flags.is_empty() {
        ToolchainConfig::with_default_flags(gcc, base_env())
    } else {
        ToolchainConfig::new(gcc, flags.to_vec(), base_env())
    };
    Ok(JudgeService::new(
        executor(memory_limit)?,
        toolchain,
        temp_root.to_path_buf(),
    ))
}

/// 当前仓库根（含 `.toolchain`、`tests/fixtures`）：从 `start` 向上找 `Cargo.toml` 且含 `crates` 目录。
pub fn find_repo_root(start: &Path) -> Option<PathBuf> {
    let start = start.canonicalize().ok()?;
    let mut dir = Some(start.as_path());
    while let Some(current) = dir {
        if current.join("Cargo.toml").is_file() && current.join("crates").is_dir() {
            return Some(plain_path(current));
        }
        dir = current.parent();
    }
    None
}

#[cfg(windows)]
// 返回类型要与非 Windows 版本一致（那里返回 Err），所以这里保留 Result。
#[allow(clippy::unnecessary_wraps)]
fn executor(memory_limit: bool) -> anyhow::Result<std::sync::Arc<dyn judge_core::ProcessExecutor>> {
    use std::sync::Arc;
    Ok(Arc::new(
        judge_windows::WindowsExecutor::new().with_memory_limit(memory_limit),
    ))
}

#[cfg(not(windows))]
fn executor(
    _memory_limit: bool,
) -> anyhow::Result<std::sync::Arc<dyn judge_core::ProcessExecutor>> {
    bail!("阶段 0 样机的判题执行器只在 Windows 上实现（架构 §18.2）")
}

#[cfg(test)]
mod tests {
    use super::locate_with_env;
    use std::ffi::OsString;
    use std::path::Path;

    #[test]
    fn explicit_and_env_relative_paths_resolve_from_start() {
        let temp = tempfile::tempdir().expect("创建临时目录");
        let work = temp.path().join("work");
        let toolchain = work.join("tc");
        let bin = toolchain.join("bin");
        std::fs::create_dir_all(&bin).expect("创建工具链 bin 目录");
        std::fs::write(bin.join("gcc.exe"), b"").expect("创建模拟 gcc");

        let explicit = locate_with_env(Some(Path::new("tc")), &work, None)
            .expect("显式相对路径应相对于 start 解析");
        let environment = locate_with_env(None, &work, Some(OsString::from("tc")))
            .expect("环境变量相对路径应相对于 start 解析");

        for resolved in [explicit, environment] {
            assert!(resolved.is_absolute());
            assert_eq!(resolved, toolchain);
        }
    }
}
