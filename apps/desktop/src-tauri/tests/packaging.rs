//! 打包 overlay 与 NSIS 语言文件的形状契约（阶段 2(b) 决策 D24–D26 / D29 / D31；SRS INS-001 / INS-005 / DAT-006）。
//!
//! `tauri.packaging.conf.json` 只在 `tauri build --config` 时叠加到基础 `tauri.conf.json` 上（日常 `cargo build`
//! 不复制 1 GB 资源）。这里钉住：安装布局（`content/` 与 `.toolchain/` 四条映射、固定版 `WebView2`）、
//! `currentUser` 免管理员安装、单语言 + 自定义语言文件、**没有**签名键位（TBD-19 开放：不签名是显式决定，
//! 日后加 `certificateThumbprint` / `digestAlgorithm` / `timestampUrl` 三行即可）。
//! `nsis/SimpChinese.nsh` 是上游 tauri-cli 2.13.1 同名文件的整份复制，只允许 `deleteAppData` 一处不同；
//! 升级 `@tauri-apps/cli` 时与上游 `crates/tauri-bundler/src/bundle/windows/nsis/languages/SimpChinese.nsh` diff。

use std::path::Path;

use serde_json::Value;

const OVERLAY: &str = include_str!("../tauri.packaging.conf.json");
const BASE: &str = include_str!("../tauri.conf.json");
const NSIS_LANG: &str = include_str!("../nsis/SimpChinese.nsh");

fn json(text: &str) -> Value {
    serde_json::from_str(text).expect("配置应是合法 JSON")
}

#[test]
fn overlay_activates_nsis_bundling_without_touching_identity_or_base_build() {
    let overlay = json(OVERLAY);
    let base = json(BASE);
    // 基础配置不打包（日常 cargo build 不复制 1 GB 资源）；只有 overlay 打开。
    assert_eq!(base["bundle"]["active"], false);
    // 标识符 / 版本 / 产品名 / 窗口 / 构建钩子 / 图标都不在 overlay 里：基础配置是唯一来源
    //（数据目录测试 data_dir.rs 钉 identifier；$INSTDIR = %LOCALAPPDATA%\<productName> 由 productName 决定）。
    for key in ["identifier", "productName", "version", "app", "build"] {
        assert!(overlay.get(key).is_none(), "overlay 不应覆盖 {key}");
    }
    assert!(overlay["bundle"].get("icon").is_none(), "图标沿用基础配置");
    assert_eq!(
        base["productName"], "Clearner",
        "$INSTDIR = %LOCALAPPDATA%\\<productName>"
    );
    assert_eq!(overlay["bundle"]["active"], true);
    assert_eq!(overlay["bundle"]["targets"], serde_json::json!(["nsis"]));
    assert_eq!(overlay["bundle"]["publisher"], "Clearner");
}

/// 资源映射决定安装布局（架构 §16.1）：`content/`、`.toolchain/ucrt64/`（目标目录名不能改，
/// `files.json` 的 `root` 必须仍是 `ucrt64`）、以及 `files.json` / `licenses.txt` / `report.json` 三份
/// 兄弟文件；**绝不**映射整个 `.toolchain/`（会带上 `cache/` 里 100 MB 的下载包）。
#[test]
fn overlay_resources_match_the_install_layout() {
    let overlay = json(OVERLAY);
    let resources = overlay["bundle"]["resources"]
        .as_object()
        .expect("resources 应是 map");
    assert_eq!(
        serde_json::to_value(resources).expect("序列化"),
        serde_json::json!({
            "../../../content/": "content/",
            "../../../.toolchain/ucrt64/": ".toolchain/ucrt64/",
            "../../../.toolchain/files.json": ".toolchain/files.json",
            "../../../.toolchain/licenses.txt": ".toolchain/licenses.txt",
            "../../../.toolchain/report.json": ".toolchain/report.json",
        })
    );
    // 源路径相对 src-tauri；仓库自带的必须在，工具链 / WebView2 缺席时打印跳过原因（跳过不等于通过）。
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let content = root.join("../../../content/manifest.json");
    assert!(content.is_file(), "{}", content.display());
    for rel in [
        "../../../.toolchain/files.json",
        "../../../.toolchain/licenses.txt",
        "../../../.toolchain/report.json",
        "../../../.toolchain/ucrt64/bin/gcc.exe",
    ] {
        let path = root.join(rel);
        if !path.exists() {
            eprintln!(
                "跳过：{rel} 不存在（先 cargo run -p fetch-toolchain -- fetch；跳过不等于验证通过）"
            );
        }
    }
}

/// 固定版运行时（D25，关闭 TBD-08）：`path` 是相对 src-tauri 的纯相对目录，tauri 运行期用
/// `exe_dir.join(path)` 设 `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER`，所以安装后必须落在 `<exe 目录>\.webview2\EBWebView`。
#[test]
fn overlay_uses_fixed_version_webview2_runtime_beside_the_exe() {
    let overlay = json(OVERLAY);
    let mode = &overlay["bundle"]["windows"]["webviewInstallMode"];
    assert_eq!(mode["type"], "fixedRuntime");
    let path = mode["path"].as_str().expect("path 应是字符串");
    assert_eq!(path, ".webview2/EBWebView");
    assert!(
        !path.starts_with('/') && !path.contains(':') && !path.contains(".."),
        "只能是相对路径：{path}"
    );
    let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    if !runtime.join("msedgewebview2.exe").is_file() {
        eprintln!(
            "跳过：{path} 下没有 msedgewebview2.exe（先 cargo run -p fetch-webview2 -- fetch；跳过不等于验证通过）"
        );
    }
}

/// NSIS：`currentUser`（免管理员、无 UAC，$INSTDIR = %LOCALAPPDATA%\Clearner，D31）、单语言简体中文 + 自定义
/// 语言文件（D29）、**没有**任何签名键位（TBD-19 开放，D26）。
#[test]
fn overlay_nsis_section_installs_per_user_in_simplified_chinese_and_is_unsigned() {
    let overlay = json(OVERLAY);
    let nsis = &overlay["bundle"]["windows"]["nsis"];
    assert_eq!(nsis["installMode"], "currentUser");
    assert_eq!(nsis["languages"], serde_json::json!(["SimpChinese"]));
    assert_eq!(nsis["displayLanguageSelector"], false);
    assert_eq!(nsis["startMenuFolder"], "Clearner");
    let lang_file = nsis["customLanguageFiles"]["SimpChinese"]
        .as_str()
        .expect("customLanguageFiles.SimpChinese 应是字符串");
    assert_eq!(lang_file, "nsis/SimpChinese.nsh");
    assert!(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(lang_file)
            .is_file(),
        "{lang_file} 应存在"
    );
    // 不签名是显式决定：这些键位一个都不能出现（出现就等于悄悄改了决定）。
    for key in [
        "certificateThumbprint",
        "digestAlgorithm",
        "timestampUrl",
        "signCommand",
        "tsp",
        "installerHooks",
    ] {
        assert!(nsis.get(key).is_none(), "nsis.{key} 不应出现");
        assert!(
            overlay["bundle"]["windows"].get(key).is_none(),
            "windows.{key} 不应出现"
        );
    }
    assert!(
        overlay["bundle"].get("signCommand").is_none(),
        "bundle.signCommand 不应出现"
    );
    // 压缩保持默认 lzma（不写 = 默认）：none 有 2 GB 数据块上限，zlib 是太慢时的退路。
    assert!(nsis.get("compression").is_none());
}

/// 自定义语言文件是上游 tauri-cli 2.13.1 `SimpChinese.nsh` 的整份复制，只改 `deleteAppData`
/// （卸载器勾选框：删的是 `%LOCALAPPDATA%\com.clearner.desktop` 下的数据，DAT-006）。升级 tauri 时
/// 与上游 diff，只允许这一处不同。
#[test]
fn nsis_language_file_replaces_only_the_delete_app_data_label() {
    assert!(
        !NSIS_LANG.starts_with('\u{feff}'),
        "入库文件无 BOM；bundler 写出时会补 BOM"
    );
    assert!(!NSIS_LANG.contains('\r'), "入库文件用 LF");
    let lines: Vec<&str> = NSIS_LANG
        .lines()
        .filter(|line| line.starts_with("LangString "))
        .collect();
    assert_eq!(lines.len(), 28, "上游 tauri-cli 2.13.1 有 28 条 LangString");
    for line in &lines {
        assert!(line.contains("${LANG_SIMPCHINESE}"), "{line}");
        assert!(line.ends_with('"'), "{line}");
    }
    let delete: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|line| line.starts_with("LangString deleteAppData "))
        .collect();
    assert_eq!(delete.len(), 1);
    let label = delete[0].split('"').nth(1).expect("应有引号包裹的文案");
    assert!(label.contains("删除应用数据"), "{label}");
    // 字符串里的 `$` 会被 NSIS 当变量 / 换行转义展开，文案不能含。
    assert!(!label.contains('$'), "{label}");
}
