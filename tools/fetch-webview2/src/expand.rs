//! 解压 `.cab` 并安装运行时目录：用 Windows 自带的 `expand.exe -F:*`，不引入第三方解压工具；
//! cab 内目录层级不保证（实测为 `Microsoft.WebView2.FixedVersionRuntime.<版本>.x64\` 一层），
//! 所以解压后按标记文件 `msedgewebview2.exe` 递归定位运行时目录，再整体改名到目标位置。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

/// 广度优先查找含 `marker_exe` 的目录，取**最浅**的一个（运行时内部还有嵌套的 `EBWebView\x64\` 等子目录，
/// 不能误选）。找不到报错。
pub fn locate_runtime_dir(root: &Path, marker_exe: &str) -> Result<PathBuf> {
    let mut queue: Vec<PathBuf> = vec![root.to_path_buf()];
    let mut next_depth: Vec<PathBuf> = Vec::new();
    while let Some(dir) = queue.pop() {
        let entries =
            fs::read_dir(&dir).with_context(|| format!("读取目录失败: {}", dir.display()))?;
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                next_depth.push(path);
            } else if entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(marker_exe)
            {
                return Ok(dir);
            }
        }
        if queue.is_empty() {
            queue = std::mem::take(&mut next_depth);
        }
    }
    bail!("解压结果里找不到 {marker_exe}（已搜索 {}）", root.display())
}

/// 运行 `expand.exe -F:* <cab> <dest>\`；`dest` 必须已存在。
pub fn extract_cab(cab: &Path, dest: &Path) -> Result<()> {
    let expand = expand_exe()?;
    let output = Command::new(&expand)
        .arg("-F:*")
        .arg(cab)
        .arg(format!("{}\\", dest.display()))
        .output()
        .with_context(|| format!("运行 expand.exe 失败: {}", expand.display()))?;
    if !output.status.success() {
        bail!(
            "expand.exe 退出码 {:?}:\n{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stdout)
        );
    }
    Ok(())
}

/// `%SystemRoot%\System32\expand.exe`（Windows Vista 起自带）。
pub fn expand_exe() -> Result<PathBuf> {
    let systemroot = std::env::var("SYSTEMROOT").unwrap_or_else(|_| r"C:\Windows".to_string());
    let path = Path::new(&systemroot).join("System32").join("expand.exe");
    if !path.is_file() {
        bail!("找不到 expand.exe: {}（只支持 Windows）", path.display());
    }
    Ok(path)
}

/// 安装结果（打印用）。
#[derive(Debug, Clone)]
pub struct InstallReport {
    pub runtime_dir: PathBuf,
    pub file_count: u64,
    pub total_bytes: u64,
}

/// 把 `staging` 里定位到的运行时目录改名到 `target`（先删旧树；若旧树删不掉则报错而不是混目录）。
/// 成功后删除 `staging` 其余内容。
pub fn move_into_place(staging: &Path, marker_exe: &str, target: &Path) -> Result<InstallReport> {
    let source = locate_runtime_dir(staging, marker_exe)?;
    if target.exists() {
        fs::remove_dir_all(target)
            .with_context(|| format!("删除旧运行时目录失败: {}", target.display()))?;
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("创建目录失败: {}", parent.display()))?;
    }
    // 同一卷上 rename 是原子的；staging 与 target 都在 --dest 下。
    fs::rename(&source, target).with_context(|| {
        format!(
            "移动运行时目录失败: {} -> {}",
            source.display(),
            target.display()
        )
    })?;
    let _ = fs::remove_dir_all(staging);
    let (total_bytes, file_count) = crate::util::dir_stats(target)?;
    Ok(InstallReport {
        runtime_dir: target.to_path_buf(),
        file_count,
        total_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_tree(root: &Path, layout: &[&str]) -> PathBuf {
        for rel in layout {
            let p = root.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"x").unwrap();
        }
        root.to_path_buf()
    }

    #[test]
    fn locate_finds_marker_at_root_and_prefers_shallowest() {
        let dir = tempfile::tempdir().unwrap();
        // 实测形态：一层目录下是 msedgewebview2.exe，内部还有 EBWebView\x64 等子目录
        let runtime = dir
            .path()
            .join("Microsoft.WebView2.FixedVersionRuntime.1.0.0.0.x64");
        make_tree(
            &runtime,
            &[
                "msedgewebview2.exe",
                "EBWebView/x64/msedgewebview2.exe",
                "Locales/zh-CN.pak",
            ],
        );
        assert_eq!(
            locate_runtime_dir(dir.path(), "msedgewebview2.exe").unwrap(),
            runtime
        );
        assert_eq!(
            locate_runtime_dir(&runtime, "MSEDGEWEBVIEW2.EXE").unwrap(),
            runtime
        );
    }

    #[test]
    fn locate_reports_missing_marker() {
        let dir = tempfile::tempdir().unwrap();
        make_tree(dir.path(), &["a/b/c.txt"]);
        let err = locate_runtime_dir(dir.path(), "msedgewebview2.exe")
            .unwrap_err()
            .to_string();
        assert!(err.contains("找不到 msedgewebview2.exe"), "{err}");
    }

    #[test]
    fn move_into_place_replaces_old_tree_and_reports_stats() {
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("staging");
        let nested = staging.join("Microsoft.WebView2.FixedVersionRuntime.1.0.0.0.x64");
        make_tree(
            &nested,
            &["msedgewebview2.exe", "msedge_elf.dll", "Locales/zh-CN.pak"],
        );
        let target = dir.path().join("EBWebView");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("stale.txt"), b"old").unwrap();

        let report = move_into_place(&staging, "msedgewebview2.exe", &target).unwrap();
        assert_eq!(report.runtime_dir, target);
        assert_eq!(report.file_count, 3);
        assert_eq!(report.total_bytes, 3);
        assert!(target.join("msedgewebview2.exe").is_file());
        assert!(!target.join("stale.txt").exists());
        assert!(!staging.exists());
    }
}
