//! 解压 `.pkg.tar.zst`：zstd 流式解码 → tar 逐条目落盘，剥离 `ucrt64/` 前缀。
//!
//! 安全策略：拒绝路径穿越（`..`、绝对路径、盘符）；不创建符号链接/硬链接 —— MSYS2 包里
//! `gcc.exe`、`ld.exe` 这类入口其实是包内链接，Windows 上既无特权也不该建链接，
//! 因此第二遍把链接**复制**为目标文件（目标必须已在包内解出，且不得逃出包根）。

use std::fs;
use std::io::{BufReader, Write};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result};

use crate::util::safe_relative_path;

/// 解压统计。
#[derive(Debug, Default, Clone)]
pub struct ExtractStats {
    pub files: u64,
    pub bytes: u64,
    /// 已复制成普通文件的包内链接数。
    pub links_materialized: u64,
    /// 无法解析的链接（目标不在包内或缺失）。
    pub skipped_links: Vec<String>,
    /// 不带 `strip_prefix` 的条目（如 `.BUILDINFO`、`.MTREE`、`.PKGINFO`）。
    pub skipped_top_level: Vec<String>,
}

/// 把 `pkg` 解压到 `dest`，剥离 `strip_prefix`。
pub fn extract_pkg_zst(pkg: &Path, strip_prefix: &str, dest: &Path) -> Result<ExtractStats> {
    let file = fs::File::open(pkg).with_context(|| format!("打开包文件失败: {}", pkg.display()))?;
    let decoder = zstd::stream::Decoder::new(BufReader::with_capacity(1 << 20, file))
        .context("创建 zstd 解码器失败")?;
    let mut archive = tar::Archive::new(decoder);
    let mut stats = ExtractStats::default();
    // 第一遍只落普通文件；链接记下来第二遍处理（目标可能排在链接之后）。
    let mut links: Vec<(String, String)> = Vec::new();

    for entry in archive.entries().context("遍历 tar 条目失败")? {
        let mut entry = entry.context("读取 tar 条目失败")?;
        let raw_path = entry.path()?.to_string_lossy().replace('\\', "/");
        let ty = entry.header().entry_type();
        if ty.is_dir() {
            continue;
        }
        let Some(rel) = raw_path.strip_prefix(strip_prefix) else {
            if !ty.is_file() {
                continue;
            }
            stats.skipped_top_level.push(raw_path);
            continue;
        };
        if rel.is_empty() {
            continue;
        }
        if ty.is_file() {
            safe_relative_path(rel)?;
            let target = dest.join(rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("创建目录失败: {}", parent.display()))?;
            }
            let mut out = fs::File::create(&target)
                .with_context(|| format!("创建文件失败: {}", target.display()))?;
            let bytes = std::io::copy(&mut entry, &mut out)
                .with_context(|| format!("写入文件失败: {}", target.display()))?;
            out.flush().context("刷新文件失败")?;
            stats.files += 1;
            stats.bytes += bytes;
        } else if ty.is_symlink() || ty.is_hard_link() {
            let link_target = entry
                .link_name()?
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            links.push((rel.to_string(), link_target));
        }
    }

    for (rel, link_target) in links {
        match resolve_link_target(&rel, &link_target, strip_prefix) {
            Some(target_rel) => {
                let link_source = dest.join(&target_rel);
                let link_dest = dest.join(&rel);
                if link_source.is_file() {
                    if let Some(parent) = link_dest.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    fs::copy(&link_source, &link_dest)
                        .with_context(|| format!("复制链接目标失败: {}", link_dest.display()))?;
                    stats.links_materialized += 1;
                } else {
                    stats
                        .skipped_links
                        .push(format!("{rel} -> {link_target} (目标不是普通文件)"));
                }
            }
            None => stats
                .skipped_links
                .push(format!("{rel} -> {link_target} (目标不在包内)")),
        }
    }
    Ok(stats)
}

/// 解析包内链接目标：相对链接所在目录，允许 `..`，但规范化后必须仍在包根内
/// （`link_rel` 已剥掉 `strip_prefix`，返回值同样是不含前缀的包内相对路径）。
fn resolve_link_target(link_rel: &str, target: &str, strip_prefix: &str) -> Option<String> {
    // MSYS2 风格绝对路径 `/ucrt64/bin/x.exe` → 去掉前导 `/`，再按带前缀处理。
    let target = target.strip_prefix('/').unwrap_or(target);
    if target.is_empty() {
        return None;
    }
    let joined = if let Some(inner) = target.strip_prefix(strip_prefix) {
        PathBuf::from(inner)
    } else {
        Path::new(link_rel).parent()?.join(target)
    };
    let mut normalized = PathBuf::new();
    for comp in joined.components() {
        match comp {
            Component::ParentDir => {
                if !normalized.pop() {
                    return None;
                }
            }
            Component::CurDir => {}
            Component::Normal(seg) => normalized.push(seg),
            _ => return None,
        }
    }
    let rel = normalized.to_string_lossy().replace('\\', "/");
    if rel.is_empty() || safe_relative_path(&rel).is_err() {
        return None;
    }
    Some(rel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_and_prefixed_targets() {
        assert_eq!(
            resolve_link_target("bin/gcc.exe", "x86_64-w64-mingw32-gcc-16.exe", "ucrt64/")
                .as_deref(),
            Some("bin/x86_64-w64-mingw32-gcc-16.exe")
        );
        assert_eq!(
            resolve_link_target(
                "x86_64-w64-mingw32/bin/ld.exe",
                "../../bin/ld.bfd.exe",
                "ucrt64/"
            )
            .as_deref(),
            Some("bin/ld.bfd.exe")
        );
        assert_eq!(
            resolve_link_target(
                "bin/gcc.exe",
                "/ucrt64/bin/x86_64-w64-mingw32-gcc-16.exe",
                "ucrt64/"
            )
            .as_deref(),
            Some("bin/x86_64-w64-mingw32-gcc-16.exe")
        );
    }

    #[test]
    fn rejects_escaping_targets() {
        assert!(
            resolve_link_target(
                "bin/gcc.exe",
                "../../../Windows/system32/cmd.exe",
                "ucrt64/"
            )
            .is_none()
        );
        assert!(resolve_link_target("bin/gcc.exe", "C:/evil.exe", "ucrt64/").is_none());
        assert!(resolve_link_target("bin/gcc.exe", "", "ucrt64/").is_none());
    }
}
