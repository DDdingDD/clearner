//! 第三方许可（SRS INS-006、TBD-18；架构 §19）：首版只回传内置 GCC 工具链的许可清单——
//! `fetch-toolchain` 在 `.toolchain/licenses.txt` 生成的「包名 + SPDX + 对应源码地址」，
//! 它是 `ucrt64/` 的兄弟文件。Rust / npm 依赖的完整清单随安装包提供（阶段 2，TBD-08）。
//!
//! 许可不是启动或学习的先决条件：工具链缺失、文件不存在或读失败一律 `available = false`，
//! 不返回错误，只记日志。

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::toolchain;

/// `licenses.txt` 相对工具链目录的位置：`<父目录>/licenses.txt`。
pub const LICENSES_FILE: &str = "licenses.txt";

/// `get_third_party_notices` 的返回：`available = false` 时 `text` 为 `None`，前端提示「未随本次构建提供」。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThirdPartyNotices {
    pub available: bool,
    pub text: Option<String>,
    pub app_version: String,
    pub content_version: String,
}

/// 按默认顺序定位工具链并读取其许可清单。
pub fn third_party_notices(content_version: &str, app_version: &str) -> ThirdPartyNotices {
    let text = match toolchain::locate() {
        Ok(dir) => read_licenses(&dir),
        Err(err) => {
            tracing::debug!(code = %err.code, "未找到工具链，第三方许可不可用");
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
    ThirdPartyNotices {
        available: text.is_some(),
        text,
        app_version: app_version.to_string(),
        content_version: content_version.to_string(),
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
