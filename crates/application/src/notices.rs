//! 第三方许可（SRS INS-006、NFR-PKG-003；架构 §16.1）。两部分：
//!
//! - **结构化清单**：`tools/gen-notices` 从 `cargo metadata` / `package-lock.json` / `toolchain.lock.json`
//!   生成并入库的 `packaging/third-party-notices.json`，这里用 `include_str!` **编译期内嵌**（安装包无需另带
//!   文件），首次使用时解析一次。三组（内置工具链 / Rust / npm）每条 `{name, version, license, source[, licenseFile, repository]}`；
//!   CI 跑 `gen-notices --check` 保证清单与 lock 一致、没有 `license = null`。
//! - **许可全文**：目前只有内置 GCC 工具链的 `licenses.txt`（`fetch-toolchain` 生成，是 `ucrt64/` 的兄弟文件）；
//!   Rust / npm 的许可全文留阶段 2(b)。
//!
//! 许可不是启动或学习的先决条件：工具链缺失、文件不存在或读失败一律 `available = false`，
//! 不返回错误，只记日志。内嵌清单解析失败（入库文件损坏）同样只记错误、三组为空，不 panic。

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

/// `get_third_party_notices` 的返回。`available = false` 时 `text` 为 `None`（内置编译器的许可全文未随本次
/// 构建提供），三组结构化清单来自内嵌文件、与工具链是否安装无关。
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

/// 内嵌文件的形状；`generatedFrom`（三份 lock 的哈希）只供人工核对，不下发。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EmbeddedNotices {
    schema: u32,
    toolchain: Vec<NoticeEntry>,
    rust: Vec<NoticeEntry>,
    npm: Vec<NoticeEntry>,
}

impl EmbeddedNotices {
    fn empty() -> Self {
        Self {
            schema: EMBEDDED_NOTICES_SCHEMA,
            toolchain: Vec::new(),
            rust: Vec::new(),
            npm: Vec::new(),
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

/// 按默认顺序定位工具链并读取其许可全文；三组结构化清单始终来自内嵌文件。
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
        // 全文可用时三组结构化清单同样来自内嵌文件。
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
    }

    /// 内嵌清单能解析、形状版本匹配、三组非空且每条都有 name / version；来源页是 https。
    #[test]
    fn embedded_notices_parse() {
        let embedded = embedded_notices();
        assert_eq!(embedded.schema, EMBEDDED_NOTICES_SCHEMA);
        for (label, group) in [
            ("toolchain", &embedded.toolchain),
            ("rust", &embedded.rust),
            ("npm", &embedded.npm),
        ] {
            assert!(!group.is_empty(), "{label} 组为空");
            for entry in group {
                assert!(!entry.name.is_empty(), "{label}: {entry:?}");
                assert!(!entry.version.is_empty(), "{label}: {entry:?}");
                let source = entry.source.as_deref().unwrap_or_default();
                assert!(source.starts_with("https://"), "{label}: {entry:?}");
            }
        }
        // 条目按 (name, version) 排序且不重复（gen-notices 用 BTreeSet 去重；同一包的不同版本各占一条），
        // 前端直接按序展示。
        for group in [&embedded.toolchain, &embedded.rust, &embedded.npm] {
            let keys: Vec<(&str, &str)> = group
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
    }

    /// 与 `gen-notices --check` 同一约束：没有 `license = null` 的条目（缺的必须在 license-overrides.json 补）。
    #[test]
    fn embedded_entries_have_license() {
        let embedded = embedded_notices();
        for (label, group) in [
            ("toolchain", &embedded.toolchain),
            ("rust", &embedded.rust),
            ("npm", &embedded.npm),
        ] {
            for entry in group {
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
