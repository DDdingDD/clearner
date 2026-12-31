//! gen-notices 的库部分：四份来源 → 一份结构化第三方许可清单 + 一份去重后的许可全文
//! （SRS INS-006 / NFR-PKG-003 / TBD-23，架构 §16.1）。
//!
//! - Rust：`cargo metadata --locked --filter-platform x86_64-pc-windows-msvc` 的输出，只取 `source` 非空的包
//!   （workspace 成员是自己的代码，不进清单）；
//! - npm：`frontend/package-lock.json`（lock v3 的 `packages`，每条自带 `license`），跳过根目录与 `link:` 项；
//! - 工具链：`packaging/toolchain.lock.json` 的包（许可证字符串来自 MSYS2 包数据库，原样保留）；
//! - `WebView2`：`packaging/webview2.lock.json` 的固定版运行时（一条；许可条款全文在 `licenseFile`）。
//!
//! 两份输出都是**确定性**的：不含时间戳，只记 lock 文件的 SHA-256（`generatedFrom`），条目按 name / version
//! 排序并去重，所以 `--check` 能与入库文件逐字节比对。全文的收集规则见 [`texts`] 模块。
//! 元数据缺许可证的条目 `license = null`，必须在 `license-overrides.json` 里带理由补上，否则 `--check` 失败。

pub mod texts;

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub use texts::{
    LicenseText, LicenseTextsFile, MissingReason, TEXTS_SCHEMA, TextInputs, TextRef,
    TextsGeneratedFrom, WithoutText, collect as collect_texts, render_texts,
};

pub const SCHEMA: u32 = 1;

/// 清单分组；`license-overrides.json` 与前端四组展示用同一套名字。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Toolchain,
    Rust,
    Npm,
    Webview2,
}

impl Group {
    pub const ALL: [Group; 4] = [Group::Toolchain, Group::Rust, Group::Npm, Group::Webview2];

    pub fn label(self) -> &'static str {
        match self {
            Group::Toolchain => "内置编译器工具链（MSYS2 ucrt64）",
            Group::Rust => "Rust 依赖（crates.io）",
            Group::Npm => "npm 依赖",
            Group::Webview2 => "Microsoft Edge WebView2 固定版运行时",
        }
    }
}

/// 入库文件 `packaging/third-party-notices.json`；`application::notices` 以同一形状内嵌解析。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoticesFile {
    pub schema: u32,
    pub generated_from: GeneratedFrom,
    pub toolchain: Vec<NoticeEntry>,
    pub rust: Vec<NoticeEntry>,
    pub npm: Vec<NoticeEntry>,
    pub webview2: Vec<NoticeEntry>,
}

impl NoticesFile {
    pub fn group(&self, group: Group) -> &[NoticeEntry] {
        match group {
            Group::Toolchain => &self.toolchain,
            Group::Rust => &self.rust,
            Group::Npm => &self.npm,
            Group::Webview2 => &self.webview2,
        }
    }

    /// `license = null` 的条目（未被 override 补上的）：`--check` 遇到即失败。
    pub fn missing_licenses(&self) -> Vec<(Group, &NoticeEntry)> {
        Group::ALL
            .iter()
            .flat_map(|group| self.group(*group).iter().map(move |entry| (*group, entry)))
            .filter(|(_, entry)| entry.license.is_none())
            .collect()
    }
}

/// 四份 lock 文件的 SHA-256：lock 变了清单就必须重新生成，哪怕条目集合恰好没变。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedFrom {
    pub cargo_lock_sha256: String,
    pub npm_lock_sha256: String,
    pub toolchain_lock_sha256: String,
    pub webview2_lock_sha256: String,
}

/// 一条许可记录。`source` 是给人看的来源页（crates.io / npmjs.com / MSYS2 包页），
/// `license_file` 与 `repository` 只在元数据里有值时才写出。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoticeEntry {
    pub name: String,
    pub version: String,
    pub license: Option<String>,
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
}

impl NoticeEntry {
    fn new(
        name: impl Into<String>,
        version: impl Into<String>,
        license: Option<String>,
        source: Option<String>,
    ) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
            license,
            source,
            license_file: None,
            repository: None,
        }
    }
}

/// `packaging/license-overrides.json`：为元数据缺许可证的条目人工补上，每条必须带理由。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverridesFile {
    pub overrides: Vec<Override>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Override {
    pub group: Group,
    pub name: String,
    pub license: String,
    pub reason: String,
}

/// 一次生成的全部输入；四段 JSON 文本与四份 lock 的哈希由调用方读入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inputs {
    pub cargo_metadata: String,
    pub npm_lock: String,
    pub toolchain_lock: String,
    pub webview2_lock: String,
    pub generated_from: GeneratedFrom,
}

/// 文件的 SHA-256，小写十六进制。
pub fn sha256_file(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).with_context(|| format!("读取文件失败: {}", path.display()))?;
    Ok(hex::encode(Sha256::digest(bytes)))
}

/// 文件的 SHA-256（对内存中的字节），测试与 `Inputs` 组装用。
pub fn sha256_bytes(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

// ------------------------------------------------------------------ Rust

/// `cargo metadata` 输出里用到的字段。
#[derive(Deserialize)]
struct Metadata {
    packages: Vec<CargoPackage>,
}

// cargo metadata 的字段是 snake_case（`license_file`），不要套 camelCase。
#[derive(Deserialize)]
struct CargoPackage {
    name: String,
    version: String,
    license: Option<String>,
    license_file: Option<String>,
    source: Option<String>,
    repository: Option<String>,
}

/// 从 `cargo metadata` JSON 提取外部依赖：`source` 为空的是 workspace 成员，不进清单。
pub fn rust_from_metadata(json: &str) -> Result<Vec<NoticeEntry>> {
    let metadata: Metadata =
        serde_json::from_str(json).with_context(|| "解析 cargo metadata 输出失败".to_string())?;
    let entries: BTreeSet<NoticeEntry> = metadata
        .packages
        .into_iter()
        .filter(|package| package.source.is_some())
        .map(|package| {
            let mut entry = NoticeEntry::new(
                &package.name,
                &package.version,
                non_empty(package.license),
                crate_source_page(&package.name, package.source.as_deref()),
            );
            entry.license_file = non_empty(package.license_file);
            entry.repository = non_empty(package.repository);
            entry
        })
        .collect();
    Ok(entries.into_iter().collect())
}

/// `registry+https://github.com/rust-lang/crates.io-index` → 包页面；git 等其它来源原样保留。
fn crate_source_page(name: &str, source: Option<&str>) -> Option<String> {
    let source = source?;
    if source.starts_with("registry+") && source.contains("crates.io-index") {
        return Some(format!("https://crates.io/crates/{name}"));
    }
    Some(source.to_string())
}

/// 把非空字符串规范成 `Some`；空串与空白都算缺失。
fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

// ------------------------------------------------------------------ npm

/// `package-lock.json`（lock v3）里用到的字段。
#[derive(Deserialize)]
struct NpmLock {
    packages: std::collections::BTreeMap<String, NpmPackage>,
}

#[derive(Deserialize)]
struct NpmPackage {
    name: Option<String>,
    version: Option<String>,
    license: Option<String>,
}

/// 从 `package-lock.json` 提取依赖：跳过根目录（`""`，项目自己）、没有版本的条目与 `link:`（workspace 链接），
/// 包名优先取条目自带的 `name`（`npm:` 别名安装时目录名与真名不同）；来源页用 npmjs.com
/// 而不是 lock 里的 `resolved`（那是镜像地址，因开发者的 registry 配置而异，输出会不确定）。
pub fn npm_from_lock(json: &str) -> Result<Vec<NoticeEntry>> {
    let lock: NpmLock =
        serde_json::from_str(json).with_context(|| "解析 package-lock.json 失败".to_string())?;
    let entries: BTreeSet<NoticeEntry> = lock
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
            let source = Some(format!("https://www.npmjs.com/package/{name}/v/{version}"));
            Some(NoticeEntry::new(
                name,
                version,
                non_empty(package.license),
                source,
            ))
        })
        .collect();
    Ok(entries.into_iter().collect())
}

// ------------------------------------------------------------------ 工具链

/// `toolchain.lock.json` 里用到的字段（与 `fetch-toolchain::lock::LockedPackage` 同形，这里只读）。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToolchainLock {
    packages: Vec<LockedPackage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LockedPackage {
    name: String,
    version: String,
    /// MSYS2 包数据库 `%LICENSE%`，形如 `spdx:GPL-3.0-or-later WITH GCC-exception-3.1` 或 `custom: public domain`，原样保留。
    license: Option<String>,
}

/// 从 `toolchain.lock.json` 提取内置工具链的包；来源页用 MSYS2 官方包浏览器（与镜像无关，输出才确定）。
pub fn toolchain_from_lock(json: &str) -> Result<Vec<NoticeEntry>> {
    let lock: ToolchainLock =
        serde_json::from_str(json).with_context(|| "解析 toolchain.lock.json 失败".to_string())?;
    let entries: BTreeSet<NoticeEntry> = lock
        .packages
        .into_iter()
        .map(|package| {
            let source = Some(format!(
                "https://packages.msys2.org/package/{}",
                package.name
            ));
            NoticeEntry::new(
                &package.name,
                &package.version,
                non_empty(package.license),
                source,
            )
        })
        .collect();
    Ok(entries.into_iter().collect())
}

// ------------------------------------------------------------------ WebView2

/// `webview2.lock.json` 里用到的字段（与 `fetch-webview2::lock::Webview2Lock` 同形，这里只读）。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Webview2Lock {
    product: String,
    version: String,
    /// 许可名称；lock 校验保证非空，这里再防一次（空串直接报错，不产 `license = null` 的条目）。
    license: Option<String>,
    download_page: String,
}

/// 从 `webview2.lock.json` 产固定版运行时的那一条：`name` 用 lock 的 `product`，来源页是官方下载页。
/// 许可为空是 lock 损坏，报错而不是静默置 `null`——这一组只有一条，`--check` 的缺失检查不应被它触发。
pub fn webview2_from_lock(json: &str) -> Result<Vec<NoticeEntry>> {
    let lock: Webview2Lock =
        serde_json::from_str(json).with_context(|| "解析 webview2.lock.json 失败".to_string())?;
    let license = non_empty(lock.license).with_context(|| {
        "webview2.lock.json 的 license 为空：固定版运行时的许可名称不能缺失".to_string()
    })?;
    Ok(vec![NoticeEntry::new(
        &lock.product,
        &lock.version,
        Some(license),
        Some(lock.download_page),
    )])
}

// ------------------------------------------------------------------ 组装

/// 组装清单并应用 override；override 指向不存在的条目视为过期配置，报错而不是静默忽略。
pub fn build(inputs: &Inputs, overrides: &OverridesFile) -> Result<NoticesFile> {
    let mut file = NoticesFile {
        schema: SCHEMA,
        generated_from: inputs.generated_from.clone(),
        toolchain: toolchain_from_lock(&inputs.toolchain_lock)?,
        rust: rust_from_metadata(&inputs.cargo_metadata)?,
        npm: npm_from_lock(&inputs.npm_lock)?,
        webview2: webview2_from_lock(&inputs.webview2_lock)?,
    };
    let mut seen = BTreeSet::new();
    for entry in &overrides.overrides {
        if !seen.insert((entry.group, entry.name.clone())) {
            bail!(
                "license-overrides.json 里重复的条目：{:?} / {}",
                entry.group,
                entry.name
            );
        }
        if entry.license.trim().is_empty() || entry.reason.trim().is_empty() {
            bail!(
                "license-overrides.json 的 {} / {} 必须同时给出 license 与 reason",
                entry.group.label(),
                entry.name
            );
        }
        let group = file.group_mut(entry.group);
        let Some(target) = group.iter_mut().find(|item| item.name == entry.name) else {
            bail!(
                "license-overrides.json 指向不存在的条目：{:?} / {}（已升级或改名，请删除该 override）",
                entry.group,
                entry.name
            );
        };
        target.license = Some(entry.license.clone());
    }
    Ok(file)
}

impl NoticesFile {
    fn group_mut(&mut self, group: Group) -> &mut Vec<NoticeEntry> {
        match group {
            Group::Toolchain => &mut self.toolchain,
            Group::Rust => &mut self.rust,
            Group::Npm => &mut self.npm,
            Group::Webview2 => &mut self.webview2,
        }
    }
}

/// 入库文件文本：`to_string_pretty` + 末尾换行，LF，无 BOM。
pub fn render(file: &NoticesFile) -> Result<String> {
    let mut json = serde_json::to_string_pretty(file)?;
    json.push('\n');
    Ok(json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_vector() {
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn missing_licenses_lists_every_group() {
        let file = NoticesFile {
            schema: SCHEMA,
            generated_from: GeneratedFrom {
                cargo_lock_sha256: String::new(),
                npm_lock_sha256: String::new(),
                toolchain_lock_sha256: String::new(),
                webview2_lock_sha256: String::new(),
            },
            toolchain: vec![NoticeEntry::new("tzdata", "1", None, None)],
            rust: vec![],
            npm: vec![NoticeEntry::new("foo", "2", Some("MIT".into()), None)],
            webview2: vec![NoticeEntry::new(
                "Microsoft Edge WebView2 Fixed Version Runtime",
                "159.0.4402.78",
                None,
                None,
            )],
        };
        let missing = file.missing_licenses();
        assert_eq!(missing.len(), 2);
        assert_eq!(missing[0].0, Group::Toolchain);
        assert_eq!(missing[0].1.name, "tzdata");
        assert_eq!(missing[1].0, Group::Webview2);
    }

    /// `webview2.lock.json` 的 `license` 为空是 lock 损坏：报错，不产 `license = null` 的条目。
    #[test]
    fn webview2_entry_requires_license_in_lock() {
        let ok = webview2_from_lock(
            r#"{"product":"Microsoft Edge WebView2 Fixed Version Runtime","version":"159.0.4402.78",
                "license":"Microsoft Edge WebView2 Runtime (Fixed Version) license terms",
                "downloadPage":"https://developer.microsoft.com/en-us/microsoft-edge/webview2"}"#,
        )
        .expect("合法 lock");
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].name, "Microsoft Edge WebView2 Fixed Version Runtime");
        assert_eq!(ok[0].version, "159.0.4402.78");
        assert_eq!(
            ok[0].source.as_deref(),
            Some("https://developer.microsoft.com/en-us/microsoft-edge/webview2")
        );

        let empty = webview2_from_lock(
            r#"{"product":"Microsoft Edge WebView2 Fixed Version Runtime","version":"159.0.4402.78",
                "license":"  ","downloadPage":"https://example.invalid/"}"#,
        )
        .expect_err("空 license 应报错");
        assert!(empty.to_string().contains("license 为空"), "{empty}");
    }
}
