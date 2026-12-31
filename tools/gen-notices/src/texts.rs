//! 许可全文（SRS TBD-23 / NFR-PKG-003，架构 §16.1）：为四组清单里的每条许可记录找一份全文，按内容去重后
//! 产出入库文件 `packaging/license-texts.json`；application 用 `include_str!` 内嵌，设置页「查看全文」按需取。
//!
//! 全文来源（按组）：
//! - 工具链：`<ucrt64>/share/licenses/<包名去掉 mingw-w64-ucrt-x86_64- 前缀>/` 目录下的全部普通文件
//!   （递归；MSYS2 包的许可目录名就是短名）；没有该目录 → `no-license-dir`；
//! - Rust：`cargo metadata` 的 `manifest_path` 所在目录下 `LICENSE*` / `LICENCE*` / `COPYING*` 的条目
//!   （普通文件直接收；同名目录如 `LICENSES/` 递归收其下普通文件）；
//! - npm：`frontend/node_modules/<package-lock packages 键>` 目录下的同类条目；
//! - `WebView2`：`packaging/webview2.lock.json` 的 `licenseFile`（相对仓库根）；缺失即报错——它是随安装包
//!   分发且许可以条款全文为准的那一个，不能没有全文。
//!
//! 同一条目下多个候选文件按路径排序后拼接为一份，段首 `===== <相对文件名> =====`；内容相同的条目共享一份
//! 全文（`textId` 相同）。不做有损转换：文件不是 UTF-8 就记 `not-utf8`，不用 lossy 伪造一份。
//!
//! 与清单一样是**确定性**的：`generatedFrom` 记五份输入的 SHA-256（四份 lock + `WebView2` 许可文件），
//! `texts` 按 `id` 排序、各组的 `refs` 按 name / version 排序，所以 `--check` 能逐字节比对。

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::{Group, NoticesFile, sha256_bytes};

/// 全文文件的形状版本；application 内嵌解析时核对。
pub const TEXTS_SCHEMA: u32 = 1;

/// 工具链包名前缀；去掉后就是 `share/licenses/` 下的目录短名。
pub const TOOLCHAIN_PACKAGE_PREFIX: &str = "mingw-w64-ucrt-x86_64-";

/// 候选文件名前缀（ASCII 大小写不敏感）：`LICENSE` / `LICENCE` / `COPYING`，含 `LICENSE.md`、`LICENSES/` 等。
const CANDIDATE_PREFIXES: [&str; 3] = ["LICENSE", "LICENCE", "COPYING"];

/// 全文文件里条目无全文的原因（闭集，kebab-case）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MissingReason {
    /// 元数据给了 `license_file` 但文件不存在 / 是目录（目前只用于 `WebView2` 之外的显式路径）。
    NoLicenseFile,
    /// 该包在工具链里没有 `share/licenses/<短名>` 目录（cc-libs / gmp / isl / mpc / mpfr / windows-default-manifest）。
    NoLicenseDir,
    /// 候选文件存在但不是 UTF-8 文本。
    NotUtf8,
    /// 候选文件存在但读取失败（权限等）。
    Unreadable,
}

impl MissingReason {
    pub fn as_str(self) -> &'static str {
        match self {
            MissingReason::NoLicenseFile => "no-license-file",
            MissingReason::NoLicenseDir => "no-license-dir",
            MissingReason::NotUtf8 => "not-utf8",
            MissingReason::Unreadable => "unreadable",
        }
    }
}

/// 一条「组 + 包」到全文的引用；`text_id` 为 `None` 表示该条目没有收录全文（原因在 `without_text` 里）。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextRef {
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_id: Option<String>,
}

/// 一份去重后的全文。`file_name` 是首次收录它的那个文件（多文件拼接时为首个），`sha256` 是 `text` 的哈希。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseText {
    pub id: String,
    pub file_name: String,
    pub sha256: String,
    pub text: String,
}

/// 没有全文的条目。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WithoutText {
    pub group: Group,
    pub name: String,
    pub version: String,
    pub reason: MissingReason,
}

/// 全文文件的 `generatedFrom`：四份 lock 的哈希 + `WebView2` 许可文件的哈希（lock 没变但条款换了也要重新生成）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextsGeneratedFrom {
    pub cargo_lock_sha256: String,
    pub npm_lock_sha256: String,
    pub toolchain_lock_sha256: String,
    pub webview2_lock_sha256: String,
    pub webview2_license_sha256: String,
}

/// 入库文件 `packaging/license-texts.json`；application 以同一形状内嵌解析。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseTextsFile {
    pub schema: u32,
    pub generated_from: TextsGeneratedFrom,
    pub toolchain: Vec<TextRef>,
    pub rust: Vec<TextRef>,
    pub npm: Vec<TextRef>,
    pub webview2: Vec<TextRef>,
    /// 去重后的全文，按 `id` 排序。
    pub texts: Vec<LicenseText>,
    /// 没有全文的条目，按 (group, name, version) 排序。
    pub without_text: Vec<WithoutText>,
}

impl LicenseTextsFile {
    pub fn group(&self, group: Group) -> &[TextRef] {
        match group {
            Group::Toolchain => &self.toolchain,
            Group::Rust => &self.rust,
            Group::Npm => &self.npm,
            Group::Webview2 => &self.webview2,
        }
    }
}

/// 一次全文收集的输入（路径都由调用方决定，库本身不猜仓库布局）。
#[derive(Debug, Clone)]
pub struct TextInputs {
    /// `<ucrt64>` 目录（许可目录是它的 `share/licenses/`）。
    pub toolchain_dir: PathBuf,
    /// `cargo metadata` 输出，用来取每个外部包的 `manifest_path`。
    pub cargo_metadata: String,
    /// `package-lock.json`，用来取每个 npm 包在 `node_modules` 下的目录键。
    pub npm_lock: String,
    /// `frontend/node_modules`。
    pub node_modules: PathBuf,
    /// `WebView2` 许可全文的路径（由调用方按 lock 的 `licenseFile` 解析成绝对 / 仓库相对路径）。
    pub webview2_license: PathBuf,
    pub generated_from: TextsGeneratedFrom,
}

/// 收集器：按内容去重，`id = <slug>-<sha256 前 8 位>`。
#[derive(Default)]
struct TextSink {
    by_hash: HashMap<String, usize>,
    texts: Vec<LicenseText>,
}

impl TextSink {
    /// 登记一份全文（可能由多个文件拼接），返回它的 `id`。
    fn push(&mut self, file_name: &str, text: String) -> String {
        let sha256 = sha256_bytes(text.as_bytes());
        if let Some(&index) = self.by_hash.get(&sha256) {
            return self.texts[index].id.clone();
        }
        let id = format!("{}-{}", slug(file_name), &sha256[..8]);
        let index = self.texts.len();
        self.texts.push(LicenseText {
            id,
            file_name: file_name.to_string(),
            sha256: sha256.clone(),
            text,
        });
        self.by_hash.insert(sha256, index);
        self.texts[index].id.clone()
    }

    fn finish(mut self) -> Vec<LicenseText> {
        self.texts.sort_by(|a, b| a.id.cmp(&b.id));
        self.texts
    }
}

/// 文件名 → 只含 `[a-z0-9-]` 的短标识（`LICENSE.md` → `license-md`，`COPYING.RUNTIME` → `copying-runtime`）。
fn slug(file_name: &str) -> String {
    let mut out = String::new();
    let mut last_dash = true;
    for ch in file_name.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower);
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "license".to_string()
    } else {
        out
    }
}

/// 收集四组全文。`notices` 是已应用 override 的清单（条目顺序 = 全文引用的顺序）。
///
/// 每组每条：候选文件 → 全部读为 UTF-8 → 拼接 → 去重登记。任一候选不可读 / 非 UTF-8 时该条目**不收录**
/// 并记原因（宁可缺一份，不收半份）。
pub fn collect(notices: &NoticesFile, inputs: &TextInputs) -> Result<LicenseTextsFile> {
    let rust_dirs = rust_package_dirs(&inputs.cargo_metadata)?;
    let npm_dirs = npm_package_dirs(&inputs.npm_lock)?;

    let mut sink = TextSink::default();
    let mut without = Vec::new();
    let mut groups: BTreeMap<Group, Vec<TextRef>> = BTreeMap::new();

    for group in Group::ALL {
        let mut refs = Vec::with_capacity(notices.group(group).len());
        for entry in notices.group(group) {
            // 定位该条目的全文：`Ok(Some(..))` 收录、`Ok(None)` 本组没有目录 / 候选（已记原因）、`Err` 读失败。
            let located: Result<Option<(PathBuf, String)>, MissingReason> = match group {
                Group::Toolchain => {
                    let short = entry
                        .name
                        .strip_prefix(TOOLCHAIN_PACKAGE_PREFIX)
                        .unwrap_or(&entry.name);
                    let dir = inputs
                        .toolchain_dir
                        .join("share")
                        .join("licenses")
                        .join(short);
                    if dir.is_dir() {
                        collect_dir(&dir).map(Some)
                    } else {
                        without.push(WithoutText {
                            group,
                            name: entry.name.clone(),
                            version: entry.version.clone(),
                            reason: MissingReason::NoLicenseDir,
                        });
                        Ok(None)
                    }
                }
                Group::Rust => match rust_dirs.get(&(entry.name.clone(), entry.version.clone())) {
                    Some(dir) => collect_dir(dir).map(Some),
                    None => Ok(None),
                },
                Group::Npm => match npm_dirs.get(&(entry.name.clone(), entry.version.clone())) {
                    Some(dir) => collect_dir(&inputs.node_modules.join(dir)).map(Some),
                    None => Ok(None),
                },
                Group::Webview2 => read_text(&inputs.webview2_license)
                    .map(|text| Some((inputs.webview2_license.clone(), text))),
            };
            let text_id = match located {
                Ok(Some((file, text))) => Some(sink.push(&file_name_of(&file), text)),
                Ok(None) => None,
                Err(reason) => {
                    without.push(WithoutText {
                        group,
                        name: entry.name.clone(),
                        version: entry.version.clone(),
                        reason,
                    });
                    None
                }
            };
            refs.push(TextRef {
                name: entry.name.clone(),
                version: entry.version.clone(),
                text_id,
            });
        }
        groups.insert(group, refs);
    }

    Ok(LicenseTextsFile {
        schema: TEXTS_SCHEMA,
        generated_from: inputs.generated_from.clone(),
        toolchain: groups.remove(&Group::Toolchain).unwrap_or_default(),
        rust: groups.remove(&Group::Rust).unwrap_or_default(),
        npm: groups.remove(&Group::Npm).unwrap_or_default(),
        webview2: groups.remove(&Group::Webview2).unwrap_or_default(),
        texts: sink.finish(),
        without_text: without,
    })
}

/// 目录下的候选条目（普通文件 / 同名目录），按路径排序；多文件拼接时每段前加 `===== <相对文件名> =====`。
/// 返回 `(代表文件, 全文)`；没有候选 → `Err(NoLicenseFile)`。
fn collect_dir(dir: &Path) -> Result<(PathBuf, String), MissingReason> {
    let candidates = candidate_files(dir)?;
    if candidates.is_empty() {
        return Err(MissingReason::NoLicenseFile);
    }
    let multi = candidates.len() > 1;
    let mut parts = Vec::with_capacity(candidates.len());
    let mut first: Option<PathBuf> = None;
    for path in &candidates {
        let text = read_text(path)?;
        if first.is_none() {
            first = Some(path.clone());
        }
        if multi {
            let name = path
                .strip_prefix(dir)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");
            parts.push(format!("===== {name} =====\n{text}"));
        } else {
            parts.push(text);
        }
    }
    let joined = parts.join("\n\n");
    Ok((first.expect("候选非空"), joined))
}

/// 读一个文件为 UTF-8 文本（剥 BOM）；不存在 / 是目录 → `NoLicenseFile`，读失败 → `Unreadable`，非 UTF-8 → `NotUtf8`。
fn read_text(path: &Path) -> Result<String, MissingReason> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(MissingReason::NoLicenseFile);
        }
        Err(_) => return Err(MissingReason::Unreadable),
    };
    let mut text = String::from_utf8(bytes).map_err(|_| MissingReason::NotUtf8)?;
    if text.starts_with('\u{feff}') {
        text.remove(0);
    }
    Ok(text)
}

/// 目录下名字以 `LICENSE` / `LICENCE` / `COPYING` 开头的普通文件，以及同名目录下的普通文件（递归），按路径排序。
fn candidate_files(dir: &Path) -> Result<Vec<PathBuf>, MissingReason> {
    if !dir.is_dir() {
        return Err(MissingReason::NoLicenseDir);
    }
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Err(MissingReason::Unreadable);
    };
    for entry in entries {
        let entry = entry.map_err(|_| MissingReason::Unreadable)?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if !name_is_candidate(&name) {
            continue;
        }
        match entry.file_type() {
            Ok(ty) if ty.is_dir() => collect_files_recursive(&path, &mut out)?,
            Ok(ty) if ty.is_file() => out.push(path),
            _ => {}
        }
    }
    out.sort();
    Ok(out)
}

fn name_is_candidate(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    CANDIDATE_PREFIXES.iter().any(|p| upper.starts_with(p))
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), MissingReason> {
    let entries = std::fs::read_dir(dir).map_err(|_| MissingReason::Unreadable)?;
    for entry in entries {
        let entry = entry.map_err(|_| MissingReason::Unreadable)?;
        let path = entry.path();
        match entry.file_type() {
            Ok(ty) if ty.is_dir() => collect_files_recursive(&path, out)?,
            Ok(ty) if ty.is_file() => out.push(path),
            _ => {}
        }
    }
    Ok(())
}

fn file_name_of(path: &Path) -> String {
    path.file_name().map_or_else(
        || "LICENSE".to_string(),
        |n| n.to_string_lossy().to_string(),
    )
}

// ------------------------------------------------------------------ 来源目录

/// `cargo metadata` 的 `packages[].manifest_path`。
#[derive(Deserialize)]
struct Metadata {
    packages: Vec<CargoPackage>,
}

#[derive(Deserialize)]
struct CargoPackage {
    name: String,
    version: String,
    source: Option<String>,
    /// 真实 `cargo metadata` 一定有；允许缺失只为测试夹具可以省略。
    #[serde(default)]
    manifest_path: Option<PathBuf>,
}

/// 外部包 (name, version) → crate 源码目录（`manifest_path` 的父目录）。
fn rust_package_dirs(cargo_metadata: &str) -> Result<BTreeMap<(String, String), PathBuf>> {
    let metadata: Metadata = serde_json::from_str(cargo_metadata)
        .with_context(|| "解析 cargo metadata 输出失败".to_string())?;
    Ok(metadata
        .packages
        .into_iter()
        .filter(|package| package.source.is_some())
        .filter_map(|package| {
            let manifest = package.manifest_path?;
            let dir = manifest.parent().unwrap_or(&manifest).to_path_buf();
            Some(((package.name, package.version), dir))
        })
        .collect())
}

/// `package-lock.json`（lock v3）里用到的字段。
#[derive(Deserialize)]
struct NpmLock {
    packages: BTreeMap<String, NpmPackage>,
}

#[derive(Deserialize)]
struct NpmPackage {
    name: Option<String>,
    version: Option<String>,
}

/// npm 包 (name, version) → 相对 `node_modules` 根的目录（lock 键去掉开头的 `node_modules/`：`@scope/pkg`、
/// 嵌套依赖 `a/node_modules/b`；与 `npm_from_lock` 同一套跳过规则）。
fn npm_package_dirs(npm_lock: &str) -> Result<BTreeMap<(String, String), PathBuf>> {
    let lock: NpmLock = serde_json::from_str(npm_lock)
        .with_context(|| "解析 package-lock.json 失败".to_string())?;
    Ok(lock
        .packages
        .into_iter()
        .filter(|(path, _)| !path.is_empty())
        .filter_map(|(path, package)| {
            let version = package
                .version
                .filter(|version| !version.starts_with("link:"))?;
            let name = package.name.unwrap_or_else(|| {
                path.rsplit("node_modules/")
                    .next()
                    .unwrap_or(&path)
                    .to_string()
            });
            let dir = path.strip_prefix("node_modules/").unwrap_or(&path);
            Some(((name, version), PathBuf::from(dir)))
        })
        .collect())
}

/// 入库文件文本：`to_string_pretty` + 末尾换行，LF，无 BOM。
pub fn render_texts(file: &LicenseTextsFile) -> Result<String> {
    let mut json = serde_json::to_string_pretty(file)?;
    json.push('\n');
    Ok(json)
}

/// 读 `packaging/webview2.lock.json` 里全文收集需要的字段（与 `fetch-webview2::lock::Webview2Lock` 同形，这里只读）。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Webview2LockFields {
    pub version: String,
    pub license: Option<String>,
    pub license_file: String,
}

impl Webview2LockFields {
    pub fn parse(json: &str) -> Result<Self> {
        serde_json::from_str(json).with_context(|| "解析 webview2.lock.json 失败".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_keeps_alphanumerics_and_dashes_only() {
        assert_eq!(slug("LICENSE.md"), "license-md");
        assert_eq!(slug("COPYING.RUNTIME"), "copying-runtime");
        assert_eq!(slug("LICENSE-APACHE"), "license-apache");
        assert_eq!(slug(" Licensing 3 "), "licensing-3");
        assert_eq!(slug("..."), "license");
    }

    #[test]
    fn candidate_names_match_prefixes_case_insensitively() {
        for name in [
            "LICENSE",
            "license.md",
            "LICENCE",
            "COPYING3",
            "COPYING.RUNTIME",
            "Licence",
            // `LICENSES` 是目录名候选：按前缀匹配，由调用方决定是文件还是目录。
            "LICENSES",
            "licenses",
        ] {
            assert!(name_is_candidate(name), "{name}");
        }
        assert!(!name_is_candidate("NOTICE"));
        assert!(!name_is_candidate("README"));
        assert!(!name_is_candidate("README.md"));
    }

    #[test]
    fn sink_dedupes_by_content_and_sorts_by_id() {
        let mut sink = TextSink::default();
        let a = sink.push("LICENSE", "MIT text".to_string());
        let b = sink.push("LICENSE-MIT", "MIT text".to_string());
        let c = sink.push("COPYING", "GPL text".to_string());
        assert_eq!(a, b, "同内容应共享 id");
        assert_ne!(a, c);
        let texts = sink.finish();
        assert_eq!(texts.len(), 2);
        assert!(texts.windows(2).all(|w| w[0].id < w[1].id), "按 id 排序");
    }

    #[test]
    fn webview2_lock_fields_parse() {
        let lock = Webview2LockFields::parse(
            r#"{"version":"159.0.4402.78","license":"Microsoft Edge WebView2 Runtime (Fixed Version) license terms","licenseFile":"packaging/webview2-license.txt","sha256":"00"}"#,
        )
        .expect("解析");
        assert_eq!(lock.version, "159.0.4402.78");
        assert_eq!(lock.license_file, "packaging/webview2-license.txt");
    }
}
