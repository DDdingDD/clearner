//! 第三方许可（SRS INS-006、NFR-PKG-003；架构 §16.1）。两部分：
//!
//! - **结构化清单**：`tools/gen-notices` 从 `cargo metadata` / `package-lock.json` / `toolchain.lock.json` /
//!   `webview2.lock.json` 生成并入库的 `packaging/third-party-notices.json`，这里用 `include_str!`
//!   **编译期内嵌**（安装包无需另带文件），首次使用时解析一次。四组（内置工具链 / Rust / npm / `WebView2`
//!   固定版运行时）每条 `{name, version, license, source[, licenseFile, repository]}`；CI 跑 `gen-notices --check`
//!   保证清单与 lock 一致、没有 `license = null`。
//! - **许可全文**：工具链的汇总 `licenses.txt`（`fetch-toolchain` 生成，是 `ucrt64/` 的兄弟文件，随 `text`
//!   整份下发）与 `packaging/license-texts.json`（`gen-notices` 按内容去重后入库，同样编译期内嵌，2(b) /
//!   TBD-23）；后者**按需**经 `get_license_text` 逐条取，不在启动路径上解析（约 2.6 MB JSON）。
//!
//! 许可不是启动或学习的先决条件：工具链缺失、文件不存在或读失败一律 `available = false`，
//! 不返回错误，只记日志。内嵌文件解析失败（入库文件损坏）同样只记错误、四组为空，不 panic。
//! 没有收录全文的包（`withoutText`：包里本就没有许可文件、非 UTF-8 等）`license_text` 返回 `None`，
//! 前端显示「未收录」而不是报错。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::toolchain;

/// `licenses.txt` 相对工具链目录的位置：`<父目录>/licenses.txt`。
pub const LICENSES_FILE: &str = "licenses.txt";

/// 入库的结构化清单；`gen-notices` 重新生成后编译即更新。
const EMBEDDED_NOTICES_JSON: &str = include_str!("../../../packaging/third-party-notices.json");

/// 清单文件当前的形状版本；`gen-notices` 改形状时同步这里。
const EMBEDDED_NOTICES_SCHEMA: u32 = 1;

/// 入库的许可全文（去重后的文本 + 四组引用）；`gen-notices` 重新生成后编译即更新。
const EMBEDDED_TEXTS_JSON: &str = include_str!("../../../packaging/license-texts.json");

/// 全文文件当前的形状版本。
const EMBEDDED_TEXTS_SCHEMA: u32 = 1;

/// `get_third_party_notices` 的返回。`available = false` 时 `text` 为 `None`（内置编译器的许可全文未随本次
/// 构建提供），四组结构化清单来自内嵌文件、与工具链是否安装无关。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThirdPartyNotices {
    pub available: bool,
    pub text: Option<String>,
    pub app_version: String,
    pub content_version: String,
    pub toolchain: Vec<NoticeEntry>,
    pub rust: Vec<NoticeEntry>,
    pub npm: Vec<NoticeEntry>,
    pub webview2: Vec<NoticeEntry>,
}

/// 四个许可组，顺序即设置页的展示顺序。命令参数用字符串传入、这里手写解析：未知值返回 `None`
/// 而不是让 serde 反序列化失败变成 IPC 错误（INS-006：许可查询永不报错）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoticeGroup {
    Toolchain,
    Rust,
    Npm,
    Webview2,
}

impl NoticeGroup {
    pub const ALL: [NoticeGroup; 4] = [
        NoticeGroup::Toolchain,
        NoticeGroup::Rust,
        NoticeGroup::Npm,
        NoticeGroup::Webview2,
    ];

    /// 只认小写组名（与清单 JSON 的键、前端 `NoticeGroup` 字面量一致）；大小写不符 → `None`。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "toolchain" => Some(Self::Toolchain),
            "rust" => Some(Self::Rust),
            "npm" => Some(Self::Npm),
            "webview2" => Some(Self::Webview2),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Toolchain => "toolchain",
            Self::Rust => "rust",
            Self::Npm => "npm",
            Self::Webview2 => "webview2",
        }
    }
}

/// `get_license_text` 的返回：一份许可全文。`textId` 是 `gen-notices` 按内容哈希给的稳定 ID
/// （同文本的多个包共用）；`fileName` 是来源文件（多文件拼接时为代表文件名）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseText {
    pub text_id: String,
    pub file_name: String,
    pub text: String,
}

/// 一条第三方许可记录。`license` / `source` / `licenseFile` / `repository` 一律序列化为 `null` 而不是省略
/// （DTO `Option` 约定）；`source` 是给人看的来源页（crates.io / npmjs.com / MSYS2 包页）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoticeEntry {
    pub name: String,
    pub version: String,
    pub license: Option<String>,
    pub source: Option<String>,
    /// 清单文件只在有值时写出，解析时缺省即 `None`。
    #[serde(default)]
    pub license_file: Option<String>,
    #[serde(default)]
    pub repository: Option<String>,
}

/// 内嵌文件的形状；`generatedFrom`（四份 lock 的哈希）只供人工核对，不下发。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EmbeddedNotices {
    schema: u32,
    toolchain: Vec<NoticeEntry>,
    rust: Vec<NoticeEntry>,
    npm: Vec<NoticeEntry>,
    webview2: Vec<NoticeEntry>,
}

impl EmbeddedNotices {
    fn empty() -> Self {
        Self {
            schema: EMBEDDED_NOTICES_SCHEMA,
            toolchain: Vec::new(),
            rust: Vec::new(),
            npm: Vec::new(),
            webview2: Vec::new(),
        }
    }

    /// 四组按枚举取（测试遍历用）。
    #[cfg(test)]
    fn group(&self, group: NoticeGroup) -> &[NoticeEntry] {
        match group {
            NoticeGroup::Toolchain => &self.toolchain,
            NoticeGroup::Rust => &self.rust,
            NoticeGroup::Npm => &self.npm,
            NoticeGroup::Webview2 => &self.webview2,
        }
    }
}

/// 解析内嵌清单（进程内一次）。失败只可能来自入库文件损坏——`gen-notices --check` 应已在 CI 拦住——
/// 记错误日志并返回空组，许可区显示为空而不是拖垮设置页。
fn embedded_notices() -> &'static EmbeddedNotices {
    static CACHE: OnceLock<EmbeddedNotices> = OnceLock::new();
    CACHE.get_or_init(|| {
        let parsed: Result<EmbeddedNotices, _> = serde_json::from_str(EMBEDDED_NOTICES_JSON);
        match parsed {
            Ok(file) if file.schema == EMBEDDED_NOTICES_SCHEMA => file,
            Ok(file) => {
                tracing::error!(
                    schema = file.schema,
                    expected = EMBEDDED_NOTICES_SCHEMA,
                    "内嵌第三方许可清单版本不受支持"
                );
                EmbeddedNotices::empty()
            }
            Err(err) => {
                tracing::error!(error = %err, "内嵌第三方许可清单解析失败");
                EmbeddedNotices::empty()
            }
        }
    })
}

/// `license-texts.json` 的形状（与 `gen-notices::texts::LicenseTextsFile` 同形，只取运行期要用的字段；
/// `generatedFrom` / `sha256` / `withoutText` 不下发也不解析）。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EmbeddedTextsFile {
    schema: u32,
    toolchain: Vec<EmbeddedTextRef>,
    rust: Vec<EmbeddedTextRef>,
    npm: Vec<EmbeddedTextRef>,
    webview2: Vec<EmbeddedTextRef>,
    texts: Vec<EmbeddedLicenseText>,
}

/// 某组里的一条引用；`textId` 缺省即该包没有收录全文。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EmbeddedTextRef {
    name: String,
    version: String,
    #[serde(default)]
    text_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EmbeddedLicenseText {
    id: String,
    file_name: String,
    text: String,
}

/// 解析后的全文索引：`(组, name, version)` → `texts` 下标。
struct EmbeddedTexts {
    by_key: HashMap<(NoticeGroup, String, String), usize>,
    texts: Vec<LicenseText>,
}

impl EmbeddedTexts {
    fn empty() -> Self {
        Self {
            by_key: HashMap::new(),
            texts: Vec::new(),
        }
    }
}

/// 解析并索引内嵌全文（进程内一次，首次点「查看全文」才做；不进启动路径）。入库文件损坏只可能
/// 是 `gen-notices --check` 没拦住——记错误日志并返回空索引，每条都显示「未收录」而不是拖垮设置页。
/// 引用指向不存在的 `textId` 同样只记错误、跳过该条。
fn embedded_texts() -> &'static EmbeddedTexts {
    static CACHE: OnceLock<EmbeddedTexts> = OnceLock::new();
    CACHE.get_or_init(|| {
        let parsed: Result<EmbeddedTextsFile, _> = serde_json::from_str(EMBEDDED_TEXTS_JSON);
        match parsed {
            Ok(file) if file.schema == EMBEDDED_TEXTS_SCHEMA => index_texts(file),
            Ok(file) => {
                tracing::error!(
                    schema = file.schema,
                    expected = EMBEDDED_TEXTS_SCHEMA,
                    "内嵌许可全文版本不受支持"
                );
                EmbeddedTexts::empty()
            }
            Err(err) => {
                tracing::error!(error = %err, "内嵌许可全文解析失败");
                EmbeddedTexts::empty()
            }
        }
    })
}

fn index_texts(file: EmbeddedTextsFile) -> EmbeddedTexts {
    let positions: HashMap<String, usize> = file
        .texts
        .iter()
        .enumerate()
        .map(|(idx, text)| (text.id.clone(), idx))
        .collect();
    let texts = file
        .texts
        .into_iter()
        .map(|text| LicenseText {
            text_id: text.id,
            file_name: text.file_name,
            text: text.text,
        })
        .collect();
    let mut by_key = HashMap::new();
    let mut dangling = 0usize;
    for group in NoticeGroup::ALL {
        let refs = match group {
            NoticeGroup::Toolchain => &file.toolchain,
            NoticeGroup::Rust => &file.rust,
            NoticeGroup::Npm => &file.npm,
            NoticeGroup::Webview2 => &file.webview2,
        };
        for entry in refs {
            let Some(text_id) = entry.text_id.as_deref() else {
                continue;
            };
            match positions.get(text_id) {
                Some(&idx) => {
                    by_key.insert((group, entry.name.clone(), entry.version.clone()), idx);
                }
                None => dangling += 1,
            }
        }
    }
    if dangling > 0 {
        tracing::error!(dangling, "内嵌许可全文引用了不存在的 textId");
    }
    EmbeddedTexts { by_key, texts }
}

/// 按需取一条许可全文（`get_license_text`）。组名不认识、包不在清单里、或该包没有收录全文都返回
/// `None`——前端据此显示「未收录」，永不报错（INS-006）。
pub fn license_text(group: &str, name: &str, version: &str) -> Option<LicenseText> {
    let group = NoticeGroup::parse(group)?;
    let embedded = embedded_texts();
    embedded
        .by_key
        .get(&(group, name.to_string(), version.to_string()))
        .map(|&idx| embedded.texts[idx].clone())
}

/// 按默认顺序定位工具链并读取其许可汇总；四组结构化清单始终来自内嵌文件。
pub fn third_party_notices(content_version: &str, app_version: &str) -> ThirdPartyNotices {
    let text = match toolchain::locate() {
        Ok(dir) => read_licenses(&dir),
        Err(err) => {
            tracing::debug!(code = %err.code, "未找到工具链，第三方许可全文不可用");
            None
        }
    };
    assemble(text, content_version, app_version)
}

/// 已定位的工具链目录（`…/ucrt64`）→ 清单文本；文件缺失、非 UTF-8 或读失败 → `None` 并记警告。
fn read_licenses(toolchain_dir: &Path) -> Option<String> {
    let path = licenses_path(toolchain_dir);
    let bytes = std::fs::read(&path)
        .inspect_err(|err| tracing::warn!(path = %path.display(), error = %err, "许可清单读取失败"))
        .ok()?;
    let mut text = String::from_utf8(bytes)
        .inspect_err(
            |err| tracing::warn!(path = %path.display(), error = %err, "许可清单不是 UTF-8"),
        )
        .ok()?;
    if text.starts_with('\u{feff}') {
        text.remove(0);
    }
    Some(text)
}

/// `locate()` 返回 `ucrt64` 目录；清单由 `fetch-toolchain` 写在它的父目录（不硬编码 `.toolchain`）。
fn licenses_path(toolchain_dir: &Path) -> PathBuf {
    toolchain_dir
        .parent()
        .unwrap_or(toolchain_dir)
        .join(LICENSES_FILE)
}

fn assemble(text: Option<String>, content_version: &str, app_version: &str) -> ThirdPartyNotices {
    let embedded = embedded_notices();
    ThirdPartyNotices {
        available: text.is_some(),
        text,
        app_version: app_version.to_string(),
        content_version: content_version.to_string(),
        toolchain: embedded.toolchain.clone(),
        rust: embedded.rust.clone(),
        npm: embedded.npm.clone(),
        webview2: embedded.webview2.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use judge_core::OperationErrorCode;

    use crate::toolchain::locate_with;

    fn fake_toolchain(root: &Path) -> PathBuf {
        let ucrt64 = root.join("tc").join("ucrt64");
        let bin = ucrt64.join("bin");
        std::fs::create_dir_all(&bin).expect("创建工具链 bin 目录");
        std::fs::write(bin.join("gcc.exe"), b"").expect("创建模拟 gcc");
        std::fs::write(
            root.join("tc").join(LICENSES_FILE),
            "== mingw-w64-ucrt-x86_64-gcc 16.2.0-9 ==\n许可 (SPDX): GPL-3.0-or-later WITH GCC-exception-3.1\n对应源码: https://gcc.gnu.org/releases.html\n",
        )
        .expect("写许可清单");
        ucrt64
    }

    #[test]
    fn notices_read_licenses_beside_toolchain() {
        let temp = tempfile::tempdir().expect("临时目录");
        let ucrt64 = fake_toolchain(temp.path());
        // 定位结果就是 `ucrt64`；清单在它旁边。
        let text = read_licenses(&ucrt64).expect("清单应可读");
        assert!(text.starts_with("== mingw-w64-ucrt-x86_64-gcc"));
        assert!(text.contains("GPL-3.0-or-later"));

        let notices = assemble(Some(text), "2026.12", "0.1.0");
        assert!(notices.available);
        assert_eq!(notices.app_version, "0.1.0");
        assert_eq!(notices.content_version, "2026.12");
        // 全文可用时四组结构化清单同样来自内嵌文件。
        assert_eq!(notices.toolchain, embedded_notices().toolchain);
    }

    #[test]
    fn notices_unavailable_when_file_missing_or_unreadable() {
        let temp = tempfile::tempdir().expect("临时目录");
        let ucrt64 = fake_toolchain(temp.path());
        let file = temp.path().join("tc").join(LICENSES_FILE);
        std::fs::remove_file(&file).expect("删清单");
        assert_eq!(read_licenses(&ucrt64), None);

        // 非 UTF-8：同样当作不可用，不返回半段乱码。
        std::fs::write(&file, [0xFF, 0xFE, 0x00]).expect("写坏清单");
        assert_eq!(read_licenses(&ucrt64), None);

        // 带 BOM 的 UTF-8 可读，BOM 剥掉。
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice("Clearner 内置 C 工具链\n".as_bytes());
        std::fs::write(&file, bom).expect("写带 BOM 清单");
        assert_eq!(
            read_licenses(&ucrt64).as_deref(),
            Some("Clearner 内置 C 工具链\n")
        );
    }

    #[test]
    fn notices_unavailable_when_toolchain_missing() {
        let temp = tempfile::tempdir().expect("临时目录");
        // 只从空临时目录向上找：定位失败。与 `third_party_notices` 的处理一致——没有文本 →
        // `available = false`，不把 `TOOLCHAIN_UNAVAILABLE` 当错误抛给前端。
        let err = locate_with(None, Some(temp.path()), None).expect_err("无工具链应失败");
        assert_eq!(err.code, OperationErrorCode::ToolchainUnavailable);
        let notices = assemble(None, "2026.12", "0.1.0");
        assert!(!notices.available);
        assert_eq!(notices.text, None);
        // 全文不可用不影响结构化清单：它编译期内嵌，与工具链是否安装无关。
        assert_ne!(notices.rust, [] as [_; 0]);
        assert_ne!(notices.npm, [] as [_; 0]);
        assert_ne!(notices.toolchain, [] as [_; 0]);
        assert_ne!(notices.webview2, [] as [_; 0]);
    }

    /// 内嵌清单能解析、形状版本匹配、四组非空且每条都有 name / version；来源页是 https。
    #[test]
    fn embedded_notices_parse() {
        let embedded = embedded_notices();
        assert_eq!(embedded.schema, EMBEDDED_NOTICES_SCHEMA);
        for group in NoticeGroup::ALL {
            let label = group.as_str();
            let entries = embedded.group(group);
            assert!(!entries.is_empty(), "{label} 组为空");
            for entry in entries {
                assert!(!entry.name.is_empty(), "{label}: {entry:?}");
                assert!(!entry.version.is_empty(), "{label}: {entry:?}");
                let source = entry.source.as_deref().unwrap_or_default();
                assert!(source.starts_with("https://"), "{label}: {entry:?}");
            }
        }
        // 条目按 (name, version) 排序且不重复（gen-notices 用 BTreeSet 去重；同一包的不同版本各占一条），
        // 前端直接按序展示。
        for group in NoticeGroup::ALL {
            let keys: Vec<(&str, &str)> = embedded
                .group(group)
                .iter()
                .map(|entry| (entry.name.as_str(), entry.version.as_str()))
                .collect();
            let mut sorted = keys.clone();
            sorted.sort_unstable();
            assert_eq!(keys, sorted);
            sorted.dedup();
            assert_eq!(sorted.len(), keys.len());
        }
        // 同一包多版本确实存在（npm 的 string-width 4 / 5），证明排序键含 version 不是多余的要求。
        let string_width_versions: Vec<&str> = embedded
            .npm
            .iter()
            .filter(|entry| entry.name == "string-width")
            .map(|entry| entry.version.as_str())
            .collect();
        assert!(
            string_width_versions.len() >= 2,
            "{string_width_versions:?}"
        );
        // 几个一定在清单里的包，证明读的是真实 lock 而不是空壳。
        assert!(
            embedded
                .toolchain
                .iter()
                .any(|entry| entry.name == "mingw-w64-ucrt-x86_64-gcc")
        );
        assert!(embedded.rust.iter().any(|entry| entry.name == "serde"));
        assert!(embedded.npm.iter().any(|entry| entry.name == "antd"));
        // WebView2 组恰好一条，来自 webview2.lock.json 的 product / version。
        assert_eq!(embedded.webview2.len(), 1);
        assert!(embedded.webview2[0].name.contains("WebView2"));
    }

    /// 与 `gen-notices --check` 同一约束：没有 `license = null` 的条目（缺的必须在 license-overrides.json 补）。
    #[test]
    fn embedded_entries_have_license() {
        let embedded = embedded_notices();
        for group in NoticeGroup::ALL {
            let label = group.as_str();
            for entry in embedded.group(group) {
                assert!(
                    entry
                        .license
                        .as_deref()
                        .is_some_and(|license| !license.trim().is_empty()),
                    "{label} / {} {} 没有许可证",
                    entry.name,
                    entry.version
                );
            }
        }
    }

    /// 内嵌文件缺 `licenseFile` / `repository` 时解析为 `None`，序列化回 `null` 而不是省略键（DTO 约定）。
    #[test]
    fn notice_entry_defaults_omitted_optional_fields() {
        let entry: NoticeEntry = serde_json::from_str(
            r#"{"name":"serde","version":"1.0.219","license":"MIT OR Apache-2.0","source":"https://crates.io/crates/serde"}"#,
        )
        .expect("解析");
        assert_eq!(entry.license_file, None);
        assert_eq!(entry.repository, None);
        assert_eq!(
            serde_json::to_value(&entry).expect("序列化"),
            serde_json::json!({
                "name": "serde",
                "version": "1.0.219",
                "license": "MIT OR Apache-2.0",
                "source": "https://crates.io/crates/serde",
                "licenseFile": null,
                "repository": null,
            })
        );
    }

    /// 内嵌清单里某个包（取第一个匹配版本）的版本号。
    fn entry_version(group: NoticeGroup, name: &str) -> String {
        embedded_notices()
            .group(group)
            .iter()
            .find(|entry| entry.name == name)
            .unwrap_or_else(|| panic!("清单 {group:?} 组没有 {name}"))
            .version
            .clone()
    }

    /// 内嵌全文能解析、形状版本匹配：`textId` 唯一、索引都指向合法下标、每份非空；同一文本的多个包
    /// （去重按内容哈希）共用一个 `textId`。
    #[test]
    fn embedded_texts_parse_and_dedupes_by_content() {
        type Key = (NoticeGroup, String, String);
        let texts = embedded_texts();
        let mut ids: Vec<&str> = texts
            .texts
            .iter()
            .map(|text| text.text_id.as_str())
            .collect();
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), total, "textId 重复");
        assert!(texts.by_key.values().all(|&idx| idx < texts.texts.len()));
        for text in &texts.texts {
            assert!(!text.file_name.is_empty(), "{}", text.text_id);
            assert!(text.text.len() > 100, "{} 全文过短", text.text_id);
        }
        // 找一对共用同一下标的不同包，证明去重真的生效。
        let mut first_by_text: HashMap<usize, Key> = HashMap::new();
        let mut shared: Option<(Key, Key)> = None;
        for group in NoticeGroup::ALL {
            for entry in embedded_notices().group(group) {
                let key: Key = (group, entry.name.clone(), entry.version.clone());
                if let Some(&idx) = texts.by_key.get(&key) {
                    match first_by_text.get(&idx) {
                        Some(previous) => shared = Some((previous.clone(), key)),
                        None => {
                            first_by_text.insert(idx, key);
                        }
                    }
                }
            }
        }
        let ((group_a, name_a, version_a), (_, name_b, version_b)) =
            shared.expect("真实清单里应有同文本的不同包（如 Rust 组多版本的 windows-sys）");
        let a = license_text(group_a.as_str(), &name_a, &version_a).expect("a 应有全文");
        let b = license_text(group_a.as_str(), &name_b, &version_b).expect("b 应有全文");
        assert_eq!(a, b);
        assert_ne!(
            (name_a.as_str(), version_a.as_str()),
            (name_b.as_str(), version_b.as_str())
        );
    }

    /// 四组各取一条真实条目：全文非空、文件名符合来源（gcc 多文件拼接、npm 的 LICENSE、WebView2 许可条款）；
    /// DTO 序列化为 camelCase 且没有 null。
    #[test]
    fn license_text_returns_full_text_for_each_group() {
        let gcc = license_text(
            "toolchain",
            "mingw-w64-ucrt-x86_64-gcc",
            &entry_version(NoticeGroup::Toolchain, "mingw-w64-ucrt-x86_64-gcc"),
        )
        .expect("gcc 应有全文");
        assert_eq!(gcc.file_name, "COPYING.RUNTIME");
        assert!(
            gcc.text
                .starts_with("===== COPYING.RUNTIME =====\nGCC RUNTIME LIBRARY EXCEPTION"),
            "{}",
            &gcc.text[..60.min(gcc.text.len())]
        );
        assert!(gcc.text.contains("===== COPYING3 ====="));

        let antd = license_text("npm", "antd", &entry_version(NoticeGroup::Npm, "antd"))
            .expect("antd 应有全文");
        assert_eq!(antd.file_name, "LICENSE");
        assert!(antd.text.starts_with("MIT LICENSE"), "{}", &antd.text[..40]);

        let webview2 = embedded_notices().webview2[0].clone();
        let terms = license_text("webview2", &webview2.name, &webview2.version)
            .expect("WebView2 许可条款应有全文");
        assert!(
            terms.text.starts_with(
                "===== MICROSOFT EDGE WEBVIEW2 RUNTIME (FIXED VERSION) - LICENSE TERMS"
            ),
            "{}",
            &terms.text[..80.min(terms.text.len())]
        );

        assert_eq!(
            serde_json::to_value(&gcc).expect("序列化"),
            serde_json::json!({
                "textId": gcc.text_id,
                "fileName": "COPYING.RUNTIME",
                "text": gcc.text,
            })
        );
    }

    /// 组名只认小写精确值；不认识的组名即使包存在也返回 `None`，不报错。
    #[test]
    fn notice_group_parse_is_exact_lowercase() {
        for (raw, expected) in [
            ("toolchain", Some(NoticeGroup::Toolchain)),
            ("rust", Some(NoticeGroup::Rust)),
            ("npm", Some(NoticeGroup::Npm)),
            ("webview2", Some(NoticeGroup::Webview2)),
            ("Webview2", None),
            ("WEBVIEW2", None),
            ("typescript", None),
            ("", None),
        ] {
            assert_eq!(NoticeGroup::parse(raw), expected, "{raw:?}");
        }
        assert_eq!(
            NoticeGroup::ALL.map(NoticeGroup::as_str),
            ["toolchain", "rust", "npm", "webview2"]
        );
        let name = "mingw-w64-ucrt-x86_64-gcc";
        let version = entry_version(NoticeGroup::Toolchain, name);
        assert!(license_text("Toolchain", name, &version).is_none());
    }

    /// 真实清单里确实有未收录全文的包（包里本就没有许可文件、非 UTF-8 等）：这些条目、未知包名、
    /// 版本不符都返回 `None`；有全文的条目数与索引大小一一对应。
    #[test]
    fn license_text_none_for_unknown_or_packages_without_text() {
        let texts = embedded_texts();
        let mut found = 0usize;
        let mut missing = 0usize;
        for group in NoticeGroup::ALL {
            for entry in embedded_notices().group(group) {
                if license_text(group.as_str(), &entry.name, &entry.version).is_some() {
                    found += 1;
                } else {
                    missing += 1;
                }
            }
        }
        assert!(found > 0);
        assert!(
            missing > 0,
            "真实清单应有未收录全文的包（当前 61 条），否则这个测试没有覆盖到 None 分支"
        );
        assert_eq!(found, texts.by_key.len());

        let version = entry_version(NoticeGroup::Rust, "serde");
        assert_eq!(license_text("rust", "serde", "0.0.0-not-a-version"), None);
        assert_eq!(license_text("rust", "not-a-crate", &version), None);
    }

    /// 本机有真实工具链时：清单里应列出 GCC 包。没有工具链（Linux CI）时打印跳过原因——跳过不等于通过。
    #[test]
    fn notices_text_lists_gcc_package() {
        let Ok(dir) = toolchain::locate() else {
            eprintln!("跳过：未找到 .toolchain/ucrt64（跳过不等于验证通过）");
            return;
        };
        let text = read_licenses(&dir).expect("fetch-toolchain 应已生成 licenses.txt");
        assert!(text.contains("mingw-w64-ucrt-x86_64-gcc"), "{text}");
        assert!(text.contains("对应源码"));
    }
}
