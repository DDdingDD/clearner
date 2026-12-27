//! 裁剪：按 glob 规则删除解压后不需要的文件（C++/Fortran/ObjC/Go/D 编译器、文档、
//! man、locale、调试符号等），并清理因此变空的目录。
//!
//! glob 支持 `*`（段内任意字符）、`?`（单个字符）、`**`（任意多段）、`{a,b}`（备选）。
//! 规则只匹配文件，不匹配目录；目录在文件删光后按需移除。

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

/// 裁剪统计。
#[derive(Debug, Default, Clone)]
pub struct PruneStats {
    pub removed_files: u64,
    pub removed_bytes: u64,
    /// 命中每条规则的文件数，便于在报告里说明「这条规则值不值得留」。
    pub per_pattern: BTreeMap<String, u64>,
}

/// 把含 `{a,b}` 的规则展开成多条纯 glob。
pub fn expand_braces(pattern: &str) -> Vec<String> {
    let Some(open) = pattern.find('{') else {
        return vec![pattern.to_string()];
    };
    let Some(close) = pattern[open..].find('}').map(|i| open + i) else {
        return vec![pattern.to_string()];
    };
    let head = &pattern[..open];
    let tail = &pattern[close + 1..];
    let mut out = Vec::new();
    for alt in pattern[open + 1..close].split(',') {
        for expanded in expand_braces(&format!("{head}{alt}{tail}")) {
            out.push(expanded);
        }
    }
    out
}

/// 判断相对路径（`/` 分隔）是否匹配单条 glob（不含花括号）。
pub fn glob_match(pattern: &str, path: &str) -> bool {
    let pat: Vec<&str> = pattern.split('/').collect();
    let segs: Vec<&str> = path.split('/').collect();
    match_segments(&pat, &segs)
}

fn match_segments(pat: &[&str], segs: &[&str]) -> bool {
    match pat.split_first() {
        None => segs.is_empty(),
        Some((first, rest)) => {
            if *first == "**" {
                // `**` 匹配零或多段：先尝试不消耗，再尝试消耗一段。
                if match_segments(rest, segs) {
                    return true;
                }
                if !segs.is_empty() {
                    return match_segments(pat, &segs[1..]);
                }
                false
            } else if segs.is_empty() {
                false
            } else if match_one(first, segs[0]) {
                match_segments(rest, &segs[1..])
            } else {
                false
            }
        }
    }
}

/// 单段 glob 匹配（`*` 与 `?`，不跨 `/`）。
fn match_one(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut star_t) = (None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            star_t = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// 对 `root` 执行裁剪，返回统计。
pub fn prune_tree(root: &Path, patterns: &[String]) -> Result<PruneStats> {
    let rules: Vec<(String, Vec<String>)> = patterns
        .iter()
        .map(|p| (p.clone(), expand_braces(p)))
        .collect();
    let mut stats = PruneStats::default();
    let mut files = Vec::new();
    collect_files(root, &mut files)?;
    for path in files {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let hit = rules
            .iter()
            .find(|(_, alts)| alts.iter().any(|alt| glob_match(alt, &rel)));
        if let Some((rule, _)) = hit {
            let bytes = path.metadata().map(|m| m.len()).unwrap_or(0);
            fs::remove_file(&path).with_context(|| format!("删除文件失败: {}", path.display()))?;
            stats.removed_files += 1;
            stats.removed_bytes += bytes;
            *stats.per_pattern.entry(rule.clone()).or_insert(0) += 1;
        }
    }
    remove_empty_dirs(root)?;
    Ok(stats)
}

fn collect_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err).with_context(|| format!("读取目录失败: {}", dir.display())),
    };
    for entry in entries {
        let entry = entry.with_context(|| format!("读取目录项失败: {}", dir.display()))?;
        let ty = entry.file_type()?;
        let path = entry.path();
        if ty.is_dir() {
            collect_files(&path, out)?;
        } else if ty.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn remove_empty_dirs(root: &Path) -> Result<()> {
    let mut dirs = Vec::new();
    collect_dirs(root, &mut dirs)?;
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for dir in dirs {
        if dir == root {
            continue;
        }
        let is_empty = fs::read_dir(&dir)
            .map(|mut it| it.next().is_none())
            .unwrap_or(false);
        if is_empty {
            let _ = fs::remove_dir(&dir);
        }
    }
    Ok(())
}

fn collect_dirs(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err).with_context(|| format!("读取目录失败: {}", dir.display())),
    };
    for entry in entries {
        let entry = entry.with_context(|| format!("读取目录项失败: {}", dir.display()))?;
        if entry.file_type()?.is_dir() {
            let path = entry.path();
            collect_dirs(&path, out)?;
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_braces() {
        assert_eq!(
            expand_braces("bin/{g++,c++}.exe"),
            vec!["bin/g++.exe".to_string(), "bin/c++.exe".to_string()]
        );
        assert_eq!(
            expand_braces("share/man/**"),
            vec!["share/man/**".to_string()]
        );
    }

    #[test]
    fn matches_double_star() {
        assert!(glob_match(
            "share/locale/**",
            "share/locale/zh_CN/LC_MESSAGES/gcc.mo"
        ));
        assert!(glob_match("**/*.pdb", "bin/cc1plus.pdb"));
        // `**` 可匹配零段；规则只作用于文件，目录本身不会被删。
        assert!(glob_match("share/locale/**", "share/locale"));
        assert!(!glob_match("share/locale/**", "share/locale2/x.mo"));
    }

    #[test]
    fn matches_single_star_and_question() {
        assert!(glob_match(
            "lib/gcc/*/*/cc1plus.exe",
            "lib/gcc/x86_64-w64-mingw32/16.2.0/cc1plus.exe"
        ));
        assert!(!glob_match(
            "lib/gcc/*/*/cc1plus.exe",
            "lib/gcc/x86_64-w64-mingw32/16.2.0/plugin/cc1plus.exe"
        ));
        assert!(glob_match(
            "bin/cc1?.exe",
            "bin/cc1plus.exe".replace("plus", "x").as_str()
        ));
        assert!(glob_match("lib/libstdc++*", "lib/libstdc++.dll.a"));
    }

    #[test]
    fn star_does_not_cross_slash() {
        assert!(!glob_match("a/*", "a/b/c"));
        assert!(glob_match("a/*/*", "a/b/c"));
        assert!(glob_match("a/**", "a/b/c/d"));
        assert!(glob_match("**", "a/b/c"));
    }
}
