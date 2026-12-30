//! `.toolchain/files.json`：裁剪后工具链的逐文件清单（大小 + SHA-256），供安装自检 (b) 级完整性校验
//! （SRS INS-003；架构 §11.4）。
//!
//! 清单放在 `.toolchain/`（与 `report.json` / `licenses.txt` 同层），工具链目录 `ucrt64/` 自身不含它，
//! 所以校验对象与清单互不干扰。`fetch` 写、`verify` 读；桌面应用侧 `crates/application/src/toolchain.rs`
//! 持有同形结构并复算指纹——**改这里的字段、路径分隔符或指纹算法要同步那边**，
//! 两侧共用夹具 `tests/fixtures/toolchain-files/minimal/`。
//!
//! 指纹 = SHA-256( 对 `files` 按 key 字节序拼接的 `"{path}\0{sha256}\n"` )，只与清单内容有关，
//! 与生成时间、机器无关：同一份 lock 裁出的工具链在任何机器上指纹相同。

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufReader, Read};
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// 清单文件名（位于 `--dest` 目录）。
pub const FILES_FILE: &str = "files.json";
/// 当前清单结构版本；读取时必须相等。
pub const SCHEMA: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileManifest {
    pub schema: u32,
    pub profile: String,
    pub generated_at: String,
    /// 生成这份工具链所依据的 `toolchain.lock.json` 的 SHA-256（缓存键三元组之一）。
    pub lock_sha256: String,
    /// 工具链目录相对 `--dest` 的名字（如 `ucrt64`），`verify` 据此定位校验根。
    pub root: String,
    pub file_count: u64,
    pub total_bytes: u64,
    /// 相对工具链根的路径，统一 `/`；`BTreeMap` 让序列化与指纹与插入顺序无关。
    pub files: BTreeMap<String, FileEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileEntry {
    pub bytes: u64,
    pub sha256: String,
}

/// 清单与磁盘不符的明细；`size_mismatch` 带期望 / 实际字节数供前端展示。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerifyReport {
    /// 实际读过哈希的文件数（缺失 / 大小不符的不读）。
    pub checked: u64,
    pub missing: Vec<String>,
    /// 存在但打不开或读中途失败（权限、占用、坏盘）。
    pub unreadable: Vec<String>,
    pub size_mismatch: Vec<SizeMismatch>,
    pub hash_mismatch: Vec<String>,
    /// 磁盘上有、清单里没有的文件：忽略不报错，只在控制台提示数量。
    pub extra: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizeMismatch {
    pub path: String,
    pub expected: u64,
    pub actual: u64,
}

impl VerifyReport {
    pub fn is_ok(&self) -> bool {
        self.missing.is_empty()
            && self.unreadable.is_empty()
            && self.size_mismatch.is_empty()
            && self.hash_mismatch.is_empty()
    }
}

impl FileManifest {
    /// 递归遍历 `root` 下的普通文件（不跟随符号链接），算大小与 SHA-256，生成清单。
    pub fn build(root: &Path, root_name: &str, profile: &str, lock_sha256: &str) -> Result<Self> {
        let mut files = BTreeMap::new();
        let mut total_bytes = 0u64;
        let mut stack = vec![(root.to_path_buf(), String::new())];
        while let Some((dir, prefix)) = stack.pop() {
            let entries =
                fs::read_dir(&dir).with_context(|| format!("读取目录失败: {}", dir.display()))?;
            for entry in entries {
                let entry = entry.with_context(|| format!("读取目录项失败: {}", dir.display()))?;
                let ty = entry.file_type()?;
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                let relative = if prefix.is_empty() {
                    name.clone()
                } else {
                    format!("{prefix}/{name}")
                };
                if ty.is_dir() {
                    stack.push((path, relative));
                } else if ty.is_file() {
                    let bytes = entry.metadata()?.len();
                    let sha256 = crate::util::sha256_file(&path)?;
                    total_bytes += bytes;
                    files.insert(relative, FileEntry { bytes, sha256 });
                }
            }
        }
        let file_count = u64::try_from(files.len())?;
        Ok(Self {
            schema: SCHEMA,
            profile: profile.to_string(),
            generated_at: crate::util::now_rfc3339(),
            lock_sha256: lock_sha256.to_ascii_lowercase(),
            root: root_name.to_string(),
            file_count,
            total_bytes,
            files,
        })
    }

    pub fn write(&self, dest: &Path) -> Result<()> {
        let mut json = serde_json::to_string_pretty(self)?;
        json.push('\n');
        crate::util::write_atomic(&dest.join(FILES_FILE), json.as_bytes())
    }

    /// 读取 `dest/files.json` 并核对内部一致性（schema、计数、总量、路径形态）。
    pub fn load(dest: &Path) -> Result<Self> {
        let path = dest.join(FILES_FILE);
        let text = fs::read_to_string(&path)
            .with_context(|| format!("读取 {FILES_FILE} 失败: {}", path.display()))?;
        let manifest: Self = serde_json::from_str(&text)
            .with_context(|| format!("解析 {FILES_FILE} 失败: {}", path.display()))?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// 内部一致性：schema 必须是当前版本；`fileCount` / `totalBytes` 与 `files` 相符；
    /// 路径必须是安全的相对路径且只用 `/`，不能越出工具链根。
    pub fn validate(&self) -> Result<()> {
        if self.schema != SCHEMA {
            bail!("files.json schema {} 不是支持的 {SCHEMA}", self.schema);
        }
        if self.file_count != u64::try_from(self.files.len())? {
            bail!(
                "files.json fileCount {} 与实际 {} 条不符",
                self.file_count,
                self.files.len()
            );
        }
        let sum: u64 = self.files.values().map(|e| e.bytes).sum();
        if self.total_bytes != sum {
            bail!(
                "files.json totalBytes {} 与实际 {sum} 不符",
                self.total_bytes
            );
        }
        if self.root.is_empty() || self.root.contains(['/', '\\']) || self.root.contains(':') {
            bail!("files.json root 必须是单层目录名: {}", self.root);
        }
        for (path, entry) in &self.files {
            if path.contains('\\') {
                bail!("files.json 路径必须使用 '/': {path}");
            }
            crate::util::safe_relative_path(path)?;
            if entry.sha256.len() != 64 || !entry.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                bail!("files.json 哈希不是 64 位十六进制: {path}");
            }
        }
        Ok(())
    }

    /// 清单指纹：对 `files` 按 key 字节序拼接 `"{path}\0{sha256}\n"` 做 SHA-256（小写十六进制）。
    pub fn fingerprint(&self) -> String {
        let mut hasher = Sha256::new();
        for (path, entry) in &self.files {
            hasher.update(path.as_bytes());
            hasher.update(b"\0");
            hasher.update(entry.sha256.to_ascii_lowercase().as_bytes());
            hasher.update(b"\n");
        }
        hex::encode(hasher.finalize())
    }

    /// 逐文件核对 `dest/<root>/` 与清单：先查存在与大小（不符不读内容），再算 SHA-256。
    /// 任何磁盘问题都归入报告对应分组，不返回 `Err`；每处理完一个文件按**字节**回调
    /// `(done, total)` 一次，调用方据此推进进度条。
    pub fn verify(&self, dest: &Path, progress: &mut dyn FnMut(u64, u64)) -> VerifyReport {
        let root = dest.join(&self.root);
        let mut report = VerifyReport::default();
        let mut done = 0u64;
        for (path, entry) in &self.files {
            let full = root.join(path);
            match fs::metadata(&full) {
                // 路径上有东西但不是普通文件（目录、断链）：算「无法读取」而不是「缺失」。
                Ok(meta) if !meta.is_file() => report.unreadable.push(path.clone()),
                Ok(meta) if meta.len() != entry.bytes => report.size_mismatch.push(SizeMismatch {
                    path: path.clone(),
                    expected: entry.bytes,
                    actual: meta.len(),
                }),
                Ok(_) => match hash_of(&full) {
                    Ok(actual) if actual == entry.sha256.to_ascii_lowercase() => {
                        report.checked += 1;
                    }
                    Ok(_) => report.hash_mismatch.push(path.clone()),
                    Err(_) => report.unreadable.push(path.clone()),
                },
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    report.missing.push(path.clone());
                }
                Err(_) => report.unreadable.push(path.clone()),
            }
            done += entry.bytes;
            progress(done, self.total_bytes);
        }
        report.extra = extra_files(&root, &self.files);
        report
    }
}

fn hash_of(path: &Path) -> Result<String> {
    let file = fs::File::open(path)?;
    let mut reader = BufReader::with_capacity(1 << 20, file);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// 磁盘上有、清单里没有的普通文件（相对路径）。只为提示，不影响校验结论；
/// 读不到的目录直接跳过。
fn extra_files(root: &Path, files: &BTreeMap<String, FileEntry>) -> Vec<String> {
    let mut extra = Vec::new();
    if !root.exists() {
        return extra;
    }
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ty) = entry.file_type() else { continue };
            let name = entry.file_name().to_string_lossy().to_string();
            let relative = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            if ty.is_dir() {
                stack.push((entry.path(), relative));
            } else if ty.is_file() && !files.contains_key(&relative) {
                extra.push(relative);
            }
        }
    }
    extra.sort();
    extra
}

/// 控制台摘要（`verify` 子命令用）；每组最多打印 `limit` 条。
pub fn format_report(report: &VerifyReport, limit: usize) -> String {
    use std::fmt::Write as _;

    fn list(out: &mut String, title: &str, items: &[impl std::fmt::Display], limit: usize) {
        if items.is_empty() {
            return;
        }
        writeln!(out, "{title}（{}）:", items.len()).expect("写入 String 不会失败");
        for item in items.iter().take(limit) {
            writeln!(out, "  {item}").expect("写入 String 不会失败");
        }
        if items.len() > limit {
            writeln!(out, "  … 另有 {} 条", items.len() - limit).expect("写入 String 不会失败");
        }
    }
    let mut out = String::new();
    list(&mut out, "缺失", &report.missing, limit);
    list(&mut out, "无法读取", &report.unreadable, limit);
    list(
        &mut out,
        "大小不符",
        &report
            .size_mismatch
            .iter()
            .map(|m| format!("{}: 期望 {} 字节，实际 {}", m.path, m.expected, m.actual))
            .collect::<Vec<_>>(),
        limit,
    );
    list(&mut out, "哈希不符", &report.hash_mismatch, limit);
    out
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn fixture() -> FileManifest {
        FileManifest::load(&fixture_dir()).unwrap()
    }

    fn fixture_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("fixtures")
            .join("toolchain-files")
            .join("minimal")
    }

    #[test]
    fn builds_the_same_manifest_as_the_fixture() {
        let manifest = fixture();
        // 清单自身描述的目录重建一遍，必须逐字节得到同一份 files（指纹因此也相同）。
        let rebuilt = FileManifest::build(
            &fixture_dir().join(&manifest.root),
            &manifest.root,
            &manifest.profile,
            &manifest.lock_sha256,
        )
        .unwrap();
        assert_eq!(rebuilt.files, manifest.files);
        assert_eq!(rebuilt.file_count, 4);
        assert_eq!(rebuilt.total_bytes, 62);
        assert_eq!(rebuilt.fingerprint(), manifest.fingerprint());
        // 指纹不随生成时间变化。
        assert_ne!(rebuilt.generated_at, manifest.generated_at);
    }

    #[test]
    fn fixture_fingerprint_is_pinned() {
        // 固定向量：算法（key 字节序 + `\0` + `\n`）一旦改变这里就会失败，application 侧同样要改。
        assert_eq!(
            fixture().fingerprint(),
            "bb30c934aee66599163cf57834809728d79afb8d806855422712838e2cf7c87d"
        );
    }

    #[test]
    fn verify_passes_on_intact_tree_and_reports_every_kind_of_damage() {
        let manifest = fixture();
        let dest = tempfile::tempdir().unwrap();
        let root = dest.path().join(&manifest.root);
        for (path, entry) in &manifest.files {
            let full = root.join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            // 夹具内容是公开向量：按清单里的大小无法反推内容，直接从夹具目录复制。
            fs::copy(fixture_dir().join(&manifest.root).join(path), &full).unwrap();
            assert_eq!(fs::metadata(&full).unwrap().len(), entry.bytes);
        }
        let mut progress = Vec::new();
        let report = manifest.verify(dest.path(), &mut |done, total| progress.push((done, total)));
        assert!(report.is_ok());
        assert_eq!(report.checked, 4);
        assert_eq!(progress.last().copied(), Some((62, 62)));
        assert!(progress.windows(2).all(|w| w[0].0 <= w[1].0));

        // 多出的文件只提示，不算失败。
        fs::write(root.join("bin/extra.txt"), b"x").unwrap();
        let report = manifest.verify(dest.path(), &mut |_, _| {});
        assert!(report.is_ok());
        assert_eq!(report.extra, vec!["bin/extra.txt".to_string()]);

        // 缺失 / 大小不符 / 同大小篡改 / 清单外路径越界。
        fs::remove_file(root.join("lib/libc.a")).unwrap();
        fs::write(root.join("bin/gcc.exe"), b"ab").unwrap();
        fs::write(root.join("bin/cc1.exe"), b"0".repeat(56)).unwrap();
        let report = manifest.verify(dest.path(), &mut |_, _| {});
        assert!(!report.is_ok());
        assert_eq!(report.missing, vec!["lib/libc.a".to_string()]);
        assert_eq!(report.size_mismatch.len(), 1);
        assert_eq!(report.size_mismatch[0].path, "bin/gcc.exe");
        assert_eq!(report.size_mismatch[0].expected, 3);
        assert_eq!(report.size_mismatch[0].actual, 2);
        assert_eq!(report.hash_mismatch, vec!["bin/cc1.exe".to_string()]);
        // 大小不符的不读哈希；只有未被碰过的 lib/gcc/.../cc1.exe 真正读了。
        assert_eq!(report.checked, 1);
        let text = format_report(&report, 10);
        assert!(text.contains("缺失（1）"));
        assert!(text.contains("大小不符（1）"));
        assert!(text.contains("哈希不符（1）"));
    }

    #[test]
    fn load_rejects_inconsistent_manifest() {
        let good = fixture();
        let dest = tempfile::tempdir().unwrap();

        let mut bad = good.clone();
        bad.schema = 2;
        bad.write(dest.path()).unwrap();
        assert!(FileManifest::load(dest.path()).is_err());

        let mut bad = good.clone();
        bad.file_count += 1;
        bad.write(dest.path()).unwrap();
        assert!(FileManifest::load(dest.path()).is_err());

        let mut bad = good.clone();
        bad.total_bytes += 1;
        bad.write(dest.path()).unwrap();
        assert!(FileManifest::load(dest.path()).is_err());

        let mut bad = good.clone();
        bad.files.insert(
            "../evil".to_string(),
            FileEntry {
                bytes: 1,
                sha256: "0".repeat(64),
            },
        );
        bad.file_count += 1;
        bad.total_bytes += 1;
        bad.write(dest.path()).unwrap();
        assert!(FileManifest::load(dest.path()).is_err());

        // 未知字段也拒绝：两侧结构必须同形。
        good.write(dest.path()).unwrap();
        let path = dest.path().join(FILES_FILE);
        let mut json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        json.as_object_mut()
            .unwrap()
            .insert("filesV2".into(), serde_json::json!({}));
        fs::write(&path, serde_json::to_string(&json).unwrap()).unwrap();
        assert!(FileManifest::load(dest.path()).is_err());
    }

    #[test]
    fn verify_treats_non_file_as_unreadable() {
        let manifest = fixture();
        let dest = tempfile::tempdir().unwrap();
        let root = dest.path().join(&manifest.root);
        for path in manifest.files.keys() {
            let full = root.join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::copy(fixture_dir().join(&manifest.root).join(path), &full).unwrap();
        }
        // 用目录冒充文件：metadata 成功但不是普通文件 → 无法读取（Windows 上无法在测试里
        // 可靠地制造权限拒绝，这是 unreadable 分支的最低成本触发方式）。
        fs::remove_file(root.join("bin/gcc.exe")).unwrap();
        fs::create_dir(root.join("bin/gcc.exe")).unwrap();
        let report = manifest.verify(dest.path(), &mut |_, _| {});
        assert!(!report.is_ok());
        assert_eq!(report.unreadable, vec!["bin/gcc.exe".to_string()]);
        assert_eq!(report.missing, [] as [String; 0]);
        assert!(format_report(&report, 10).contains("无法读取（1）"));
    }
}
