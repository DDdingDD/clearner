//! MSYS2 包数据库解析与依赖闭包求解。
//!
//! `ucrt64.db` 是 zstd 压缩的 tar，内含每个包的 `<pkgname>/desc`。这里只取
//! `%NAME%/%VERSION%/%FILENAME%/%SHA256SUM%/%LICENSE%/%CSIZE%/%ISIZE%/%DEPENDS%`
//! 八个字段；哈希来自仓库元数据，因此 lock 与镜像无关（SRS TBD-01 / TBD-18）。

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io::Read;

use anyhow::{Context, Result, bail};

/// 包数据库里的一个包。
#[derive(Debug, Clone)]
pub struct PkgMeta {
    pub name: String,
    pub version: String,
    pub filename: String,
    pub sha256: String,
    pub license: String,
    pub compressed_bytes: u64,
    pub installed_bytes: u64,
    pub depends: Vec<String>,
}

/// 解析 `ucrt64.db` 的原始字节（zstd 压缩的 tar），返回以包名为键的表。
pub fn parse_database(bytes: &[u8]) -> Result<HashMap<String, PkgMeta>> {
    let tar_bytes = zstd::stream::decode_all(bytes).context("解压包数据库（zstd）失败")?;
    let mut archive = tar::Archive::new(tar_bytes.as_slice());
    let mut packages = HashMap::new();
    for entry in archive.entries().context("遍历包数据库失败")? {
        let mut entry = entry.context("读取包数据库条目失败")?;
        let path = entry.path()?.to_string_lossy().to_string();
        if !path.ends_with("/desc") {
            continue;
        }
        let mut text = String::new();
        entry
            .read_to_string(&mut text)
            .with_context(|| format!("读取 desc 失败: {path}"))?;
        if let Some(pkg) = parse_desc(&text) {
            packages.insert(pkg.name.clone(), pkg);
        }
    }
    Ok(packages)
}

/// 把 `desc` 文本切成「字段名 → 多行值」，再组装成 [`PkgMeta`]。
fn parse_desc(text: &str) -> Option<PkgMeta> {
    let mut fields: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.len() > 2 && line.starts_with('%') && line.ends_with('%') {
            current = Some(line[1..line.len() - 1].to_ascii_uppercase());
            fields
                .entry(current.clone().unwrap_or_default())
                .or_default();
        } else if let Some(key) = &current {
            let value = line.trim();
            if !value.is_empty() {
                fields
                    .entry(key.clone())
                    .or_default()
                    .push(value.to_string());
            }
        }
    }
    let first = |key: &str| fields.get(key).and_then(|values| values.first().cloned());
    Some(PkgMeta {
        name: first("NAME")?,
        version: first("VERSION").unwrap_or_default(),
        filename: first("FILENAME")?,
        sha256: first("SHA256SUM").unwrap_or_default().to_ascii_lowercase(),
        license: first("LICENSE").unwrap_or_default(),
        compressed_bytes: first("CSIZE").and_then(|s| s.parse().ok()).unwrap_or(0),
        installed_bytes: first("ISIZE").and_then(|s| s.parse().ok()).unwrap_or(0),
        depends: fields
            .get("DEPENDS")
            .map(|list| {
                list.iter()
                    // 依赖写法形如 `pkg>=1.0`、`pkg = 1.0`、`so:libfoo-1.dll`：去掉版本约束只留包名。
                    .filter_map(|dep| dep.split([' ', '=', '<', '>']).next().map(str::to_string))
                    .filter(|dep| !dep.is_empty() && !dep.starts_with("so:"))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// 从根包出发沿 `%DEPENDS%` 求传递闭包，按包名排序返回。
///
/// 只追踪带 `package_prefix` 的依赖：`so:xxx.dll` 这类虚拟依赖已由同名真实包提供，
/// 而 `msys2-runtime` 之类跨环境依赖不属于 Windows 原生工具链本身。
pub fn resolve_closure(
    packages: &HashMap<String, PkgMeta>,
    roots: &[String],
    package_prefix: &str,
) -> Result<Vec<PkgMeta>> {
    let mut queue: VecDeque<String> = VecDeque::new();
    for root in roots {
        if !packages.contains_key(root) {
            bail!("包数据库中找不到根包 {root}");
        }
        queue.push_back(root.clone());
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut closure: BTreeMap<String, PkgMeta> = BTreeMap::new();
    while let Some(name) = queue.pop_front() {
        if !seen.insert(name.clone()) {
            continue;
        }
        let pkg = packages
            .get(&name)
            .with_context(|| format!("包数据库中缺少依赖包 {name}"))?;
        for dep in &pkg.depends {
            if dep.starts_with(package_prefix) && !seen.contains(dep) {
                queue.push_back(dep.clone());
            }
        }
        closure.insert(name, pkg.clone());
    }
    Ok(closure.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESC: &str = "%FILENAME%\npkg-a-1.0-1-any.pkg.tar.zst\n\n%NAME%\npkg-a\n\n%VERSION%\n1.0-1\n\n%DEPENDS%\npkg-b >= 1.0\npkg-c=2.0-1\nso:libfoo-1.dll\n\n%LICENSE%\nGPL\n\n%SHA256SUM%\nABCDEF\n\n%CSIZE%\n100\n\n%ISIZE%\n900\n";

    #[test]
    fn parses_desc_fields() {
        let pkg = parse_desc(DESC).unwrap();
        assert_eq!(pkg.name, "pkg-a");
        assert_eq!(pkg.version, "1.0-1");
        assert_eq!(pkg.filename, "pkg-a-1.0-1-any.pkg.tar.zst");
        assert_eq!(pkg.sha256, "abcdef");
        assert_eq!(pkg.license, "GPL");
        assert_eq!(pkg.compressed_bytes, 100);
        assert_eq!(pkg.installed_bytes, 900);
        assert_eq!(pkg.depends, vec!["pkg-b".to_string(), "pkg-c".to_string()]);
    }

    #[test]
    fn desc_without_name_is_rejected() {
        assert!(parse_desc("%FILENAME%\nx\n").is_none());
    }

    fn pkg(name: &str, deps: &[&str]) -> PkgMeta {
        PkgMeta {
            name: name.to_string(),
            version: "1".into(),
            filename: format!("{name}-1.pkg.tar.zst"),
            sha256: String::new(),
            license: "MIT".into(),
            compressed_bytes: 1,
            installed_bytes: 1,
            depends: deps.iter().map(ToString::to_string).collect(),
        }
    }

    #[test]
    fn closure_follows_depends_and_sorts() {
        let packages: HashMap<String, PkgMeta> =
            [pkg("c", &[]), pkg("a", &["b"]), pkg("b", &["c"])]
                .into_iter()
                .map(|p| (p.name.clone(), p))
                .collect();
        let closure = resolve_closure(&packages, &["a".to_string()], "").unwrap();
        let names: Vec<&str> = closure.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["a", "b", "c"]);
    }

    #[test]
    fn closure_ignores_foreign_prefix() {
        let packages: HashMap<String, PkgMeta> =
            [pkg("a", &["msys2-runtime"]), pkg("msys2-runtime", &[])]
                .into_iter()
                .map(|p| (p.name.clone(), p))
                .collect();
        let closure =
            resolve_closure(&packages, &["a".to_string()], "mingw-w64-ucrt-x86_64-").unwrap();
        assert_eq!(closure.len(), 1);
    }

    #[test]
    fn closure_rejects_missing_root() {
        let packages = HashMap::new();
        assert!(resolve_closure(&packages, &["nope".to_string()], "").is_err());
    }
}
