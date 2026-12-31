//! gen-notices 的解析 / 组装 / 全文收集测试：输入是 `tests/fixtures/notices/` 下的最小样例（与真实 lock 同形），
//! 不调用 cargo、不读仓库里的真实清单与全文。

use std::path::{Path, PathBuf};

use gen_notices::{
    GeneratedFrom, Group, Inputs, LicenseTextsFile, MissingReason, NoticesFile, Override,
    OverridesFile, TEXTS_SCHEMA, TextInputs, TextsGeneratedFrom, build, collect_texts,
    npm_from_lock, render, render_texts, rust_from_metadata, sha256_bytes, toolchain_from_lock,
    webview2_from_lock,
};

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("notices")
}

fn fixture(name: &str) -> String {
    let path = fixture_dir().join(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("读取夹具 {} 失败: {err}", path.display()))
}

fn inputs() -> Inputs {
    let cargo_metadata = fixture("cargo-metadata.json");
    let npm_lock = fixture("package-lock.json");
    let toolchain_lock = fixture("toolchain.lock.json");
    let webview2_lock = fixture("webview2.lock.json");
    Inputs {
        generated_from: GeneratedFrom {
            cargo_lock_sha256: sha256_bytes(cargo_metadata.as_bytes()),
            npm_lock_sha256: sha256_bytes(npm_lock.as_bytes()),
            toolchain_lock_sha256: sha256_bytes(toolchain_lock.as_bytes()),
            webview2_lock_sha256: sha256_bytes(webview2_lock.as_bytes()),
        },
        cargo_metadata,
        npm_lock,
        toolchain_lock,
        webview2_lock,
    }
}

fn overrides(entries: Vec<Override>) -> OverridesFile {
    OverridesFile { overrides: entries }
}

fn names(entries: &[gen_notices::NoticeEntry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.name.as_str()).collect()
}

fn ref_names(entries: &[gen_notices::TextRef]) -> Vec<(&str, bool)> {
    entries
        .iter()
        .map(|entry| (entry.name.as_str(), entry.text_id.is_some()))
        .collect()
}

#[test]
fn rust_entries_skip_workspace_members_dedupe_and_point_to_crates_io() {
    let entries = rust_from_metadata(&fixture("cargo-metadata.json")).expect("解析 cargo metadata");
    // 按 name 排序；workspace 成员（source = null）不进清单；重复的 serde 只留一条。
    assert_eq!(
        names(&entries),
        ["crc-catalog", "serde", "some-git-dep", "windows-sys"]
    );

    let serde = &entries[1];
    assert_eq!(serde.license.as_deref(), Some("MIT OR Apache-2.0"));
    assert_eq!(
        serde.source.as_deref(),
        Some("https://crates.io/crates/serde")
    );
    assert_eq!(
        serde.repository.as_deref(),
        Some("https://github.com/serde-rs/serde")
    );
    assert_eq!(serde.license_file, None);

    // git 来源原样保留，不伪装成 crates.io。
    let git = &entries[2];
    assert_eq!(
        git.source.as_deref(),
        Some("git+https://example.com/x/y?rev=abc")
    );

    // 只有 license_file 没有 license：license = null，license_file 保留给 override 判断用。
    let windows = &entries[3];
    assert_eq!(windows.license, None);
    assert_eq!(windows.license_file.as_deref(), Some("LICENSE-APACHE"));
}

#[test]
fn npm_entries_skip_root_and_links_and_keep_aliased_real_names() {
    let entries = npm_from_lock(&fixture("package-lock.json")).expect("解析 package-lock");
    // 根目录（""）、link: 条目、没有版本的 peer 占位都跳过；别名安装的 string-width-cjs 记真名 string-width。
    assert_eq!(
        entries
            .iter()
            .map(|entry| (entry.name.as_str(), entry.version.as_str()))
            .collect::<Vec<_>>(),
        [
            ("@scope/no-license", "2.0.0"),
            ("@scope/pkg", "1.0.0"),
            ("antd", "6.0.0"),
            ("string-width", "4.2.3"),
            ("string-width", "5.1.2")
        ]
    );
    // 来源页用 npmjs.com 而不是 lock 里镜像相关的 resolved。
    assert_eq!(
        entries[2].source.as_deref(),
        Some("https://www.npmjs.com/package/antd/v/6.0.0")
    );
    // 非 SPDX 的许可证字符串原样保留。
    assert_eq!(
        entries[1].license.as_deref(),
        Some("SEE LICENSE IN LICENSE")
    );
}

#[test]
fn toolchain_entries_keep_lock_license_verbatim() {
    let entries =
        toolchain_from_lock(&fixture("toolchain.lock.json")).expect("解析 toolchain lock");
    assert_eq!(
        names(&entries),
        [
            "mingw-w64-ucrt-x86_64-gcc",
            "mingw-w64-ucrt-x86_64-tzdata",
            "mingw-w64-ucrt-x86_64-zlib"
        ]
    );
    // `spdx:` / `custom:` 前缀是包数据库给的，原样保留；空串算缺失。
    assert_eq!(
        entries[0].license.as_deref(),
        Some("spdx:GPL-3.0-or-later WITH GCC-exception-3.1 AND GFDL-1.3-or-later")
    );
    assert_eq!(entries[1].license, None);
    assert_eq!(
        entries[1].source.as_deref(),
        Some("https://packages.msys2.org/package/mingw-w64-ucrt-x86_64-tzdata")
    );
}

#[test]
fn build_is_deterministic_and_reports_missing_licenses() {
    let none = OverridesFile {
        overrides: Vec::new(),
    };
    let first = build(&inputs(), &none).expect("组装");
    let second = build(&inputs(), &none).expect("再次组装");
    // 确定性：两次渲染逐字节相同；渲染结果能按同一形状解析回来（application 以 include_str! 内嵌后就是这样读的）。
    let rendered = render(&first).expect("渲染");
    assert_eq!(rendered, render(&second).expect("渲染"));
    assert!(rendered.ends_with('\n'));
    assert!(!rendered.starts_with('\u{feff}'));
    let parsed: NoticesFile = serde_json::from_str(&rendered).expect("回读");
    assert_eq!(parsed, first);

    let missing: Vec<(Group, &str)> = first
        .missing_licenses()
        .into_iter()
        .map(|(group, entry)| (group, entry.name.as_str()))
        .collect();
    assert_eq!(
        missing,
        [
            (Group::Toolchain, "mingw-w64-ucrt-x86_64-tzdata"),
            (Group::Rust, "windows-sys")
        ]
    );

    // generatedFrom 原样记录四份输入的哈希。
    assert_eq!(first.generated_from, inputs().generated_from);
    // 只在元数据里有值时才写 licenseFile / repository（文件保持紧凑）。
    let text = rendered;
    assert!(text.contains("\"licenseFile\": \"LICENSE-APACHE\""));
    assert!(text.contains("\"repository\": \"https://github.com/serde-rs/serde\""));
    assert!(!text.contains("\"licenseFile\": null"));
    // 第四组：WebView2 固定版运行时恰好一条，许可名称来自 lock。
    assert_eq!(first.webview2.len(), 1);
    assert_eq!(
        first.webview2[0].name,
        "Microsoft Edge WebView2 Fixed Version Runtime"
    );
    assert_eq!(first.webview2[0].version, "159.0.4402.78");
    assert_eq!(
        first.webview2[0].license.as_deref(),
        Some("Microsoft Edge WebView2 Runtime (Fixed Version) license terms")
    );
    assert_eq!(
        first.webview2[0].source.as_deref(),
        Some("https://developer.microsoft.com/en-us/microsoft-edge/webview2")
    );
}

#[test]
fn overrides_fill_missing_licenses_and_reject_stale_entries() {
    let fixture_overrides: OverridesFile =
        serde_json::from_str(&fixture("license-overrides.json")).expect("解析 override 夹具");
    let file = build(&inputs(), &fixture_overrides).expect("组装");
    let missing: Vec<(Group, &str)> = file
        .missing_licenses()
        .into_iter()
        .map(|(group, entry)| (group, entry.name.as_str()))
        .collect();
    assert_eq!(
        missing,
        [(Group::Toolchain, "mingw-w64-ucrt-x86_64-tzdata")]
    );
    let windows = file
        .rust
        .iter()
        .find(|entry| entry.name == "windows-sys")
        .expect("windows-sys");
    assert_eq!(windows.license.as_deref(), Some("MIT OR Apache-2.0"));

    // 指向不存在的条目：报错而不是静默忽略（升级后 override 可能过期）。
    let stale = overrides(vec![Override {
        group: Group::Npm,
        name: "no-longer-present".into(),
        license: "MIT".into(),
        reason: "测试".into(),
    }]);
    let err = build(&inputs(), &stale).expect_err("过期 override 应报错");
    assert!(err.to_string().contains("no-longer-present"), "{err}");

    // 缺理由的 override 不接受：补许可证必须留下判断依据。
    let no_reason = overrides(vec![Override {
        group: Group::Toolchain,
        name: "mingw-w64-ucrt-x86_64-tzdata".into(),
        license: "Public Domain".into(),
        reason: "  ".into(),
    }]);
    assert!(build(&inputs(), &no_reason).is_err());

    // 同一条目重复出现也不接受。
    let duplicated = overrides(vec![
        Override {
            group: Group::Rust,
            name: "windows-sys".into(),
            license: "MIT".into(),
            reason: "第一次".into(),
        },
        Override {
            group: Group::Rust,
            name: "windows-sys".into(),
            license: "Apache-2.0".into(),
            reason: "第二次".into(),
        },
    ]);
    assert!(build(&inputs(), &duplicated).is_err());
}

// ------------------------------------------------------------------ 阶段 2(b)：WebView2 组 + 许可全文

#[test]
fn webview2_group_is_one_entry_from_lock_and_requires_license() {
    let entries = webview2_from_lock(&fixture("webview2.lock.json")).expect("解析 webview2 lock");
    assert_eq!(entries.len(), 1);
    assert_eq!(
        names(&entries),
        ["Microsoft Edge WebView2 Fixed Version Runtime"]
    );
    assert_eq!(
        entries[0].license.as_deref(),
        Some("Microsoft Edge WebView2 Runtime (Fixed Version) license terms")
    );
    // lock 的 license 为空是 lock 损坏：报错而不是产 `license = null` 的条目。
    let broken = fixture("webview2.lock.json").replace(
        "\"license\": \"Microsoft Edge WebView2 Runtime (Fixed Version) license terms\",",
        "\"license\": \"  \",",
    );
    assert_ne!(broken, fixture("webview2.lock.json"));
    let err = webview2_from_lock(&broken).expect_err("空 license 应报错");
    assert!(err.to_string().contains("license 为空"), "{err}");
}

/// 全文夹具：树里各放几个有代表性的目录（工具链 gcc / zlib、注册表 serde / windows-sys / crc-catalog / some-git-dep、
/// `node_modules` 下 antd / string-width-cjs / @scope/pkg / @scope/no-license）。`cargo metadata` 夹具不含
/// `manifest_path`（绝对路径因机器而异），测试在这里按夹具树注入 `<夹具根>/license-tree/registry/<name>-<version>/`。
fn text_inputs() -> TextInputs {
    let root = fixture_dir().join("license-tree");
    let metadata: serde_json::Value =
        serde_json::from_str(&fixture("cargo-metadata.json")).expect("解析 metadata 夹具");
    let registry = root.join("registry");
    let packages: Vec<serde_json::Value> = metadata["packages"]
        .as_array()
        .expect("packages 数组")
        .iter()
        .map(|package| {
            let mut package = package.clone();
            if !package["source"].is_null() {
                let dir = registry.join(format!(
                    "{}-{}",
                    package["name"].as_str().unwrap_or_default(),
                    package["version"].as_str().unwrap_or_default()
                ));
                package["manifest_path"] =
                    serde_json::Value::String(dir.join("Cargo.toml").to_string_lossy().to_string());
            }
            package
        })
        .collect();
    let mut metadata = metadata;
    metadata["packages"] = serde_json::Value::Array(packages);
    TextInputs {
        toolchain_dir: root.join("ucrt64"),
        cargo_metadata: metadata.to_string(),
        npm_lock: fixture("package-lock.json"),
        node_modules: root.join("node_modules"),
        webview2_license: fixture_dir().join("webview2-license.txt"),
        generated_from: TextsGeneratedFrom {
            cargo_lock_sha256: "cargo".into(),
            npm_lock_sha256: "npm".into(),
            toolchain_lock_sha256: "toolchain".into(),
            webview2_lock_sha256: "webview2".into(),
            webview2_license_sha256: "eula".into(),
        },
    }
}

#[test]
fn texts_collect_dedupes_concats_and_records_why_text_is_missing() {
    let file = build(
        &inputs(),
        &OverridesFile {
            overrides: Vec::new(),
        },
    )
    .expect("组装");
    let texts = collect_texts(&file, &text_inputs()).expect("收集全文");

    // 工具链：gcc 目录有 COPYING3 + COPYING.RUNTIME → 拼接成一份；zlib 有 LICENSE；tzdata 没有目录 → no-license-dir。
    let toolchain = ref_names(&texts.toolchain);
    assert_eq!(
        toolchain,
        [
            ("mingw-w64-ucrt-x86_64-gcc", true),
            ("mingw-w64-ucrt-x86_64-tzdata", false),
            ("mingw-w64-ucrt-x86_64-zlib", true)
        ]
    );
    let gcc_id = texts.toolchain[0].text_id.clone().expect("gcc 应有全文");
    let gcc = texts
        .texts
        .iter()
        .find(|t| t.id == gcc_id)
        .expect("全文表里应有 gcc");
    // 按路径排序：'.'（0x2E）< '3'（0x33），COPYING.RUNTIME 排在 COPYING3 之前；代表文件名取首个。
    assert_eq!(gcc.file_name, "COPYING.RUNTIME");
    assert!(
        gcc.text
            .starts_with("===== COPYING.RUNTIME =====\nGCC runtime exception"),
        "{}",
        &gcc.text[..80.min(gcc.text.len())]
    );
    assert!(
        gcc.text
            .contains("===== COPYING3 =====\nGNU GENERAL PUBLIC LICENSE")
    );
    assert_eq!(gcc.sha256, sha256_bytes(gcc.text.as_bytes()));

    // Rust：serde 与 windows-sys 的 LICENSE-APACHE 内容相同 → 共享一份；crc-catalog 的 LICENSES/ 目录两份拼接；
    // some-git-dep 的 LICENSE 不是 UTF-8 → not-utf8。
    let rust = ref_names(&texts.rust);
    assert_eq!(
        rust,
        [
            ("crc-catalog", true),
            ("serde", true),
            ("some-git-dep", false),
            ("windows-sys", true)
        ]
    );
    assert_eq!(texts.rust[1].text_id, texts.rust[3].text_id);
    let crc = texts
        .texts
        .iter()
        .find(|t| Some(&t.id) == texts.rust[0].text_id.as_ref())
        .expect("crc-catalog 全文");
    assert!(
        crc.text
            .starts_with("===== LICENSES/Apache-2.0.txt =====\nApache License")
    );
    assert!(
        crc.text
            .contains("===== LICENSES/MIT.txt =====\nMIT License (crc-catalog)")
    );
    assert_eq!(crc.file_name, "Apache-2.0.txt");
}

#[test]
fn texts_collect_covers_npm_and_webview2_and_dedupes() {
    let file = build(
        &inputs(),
        &OverridesFile {
            overrides: Vec::new(),
        },
    )
    .expect("组装");
    let texts = collect_texts(&file, &text_inputs()).expect("收集全文");

    // 四组引用与清单一一对应、顺序相同。
    for group in Group::ALL {
        let notice_names = names(file.group(group));
        let text_names: Vec<&str> = ref_names(texts.group(group))
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(notice_names, text_names, "{group:?}");
    }

    // npm：别名包 string-width-cjs 的目录就是 node_modules/string-width-cjs；@scope/no-license 目录里没有许可文件 →
    // no-license-file；lock 里的 peer 占位与 link 不在清单里，自然也不在全文引用里。
    let npm = ref_names(&texts.npm);
    assert_eq!(
        npm,
        [
            ("@scope/no-license", false),
            ("@scope/pkg", true),
            ("antd", true),
            ("string-width", true),
            ("string-width", true)
        ]
    );
    assert_ne!(texts.npm[3].text_id, texts.npm[4].text_id);

    // WebView2：lock 的 licenseFile 指向夹具根下的文件，整份收录。
    assert_eq!(
        ref_names(&texts.webview2),
        [("Microsoft Edge WebView2 Fixed Version Runtime", true)]
    );
    let eula = texts
        .texts
        .iter()
        .find(|t| Some(&t.id) == texts.webview2[0].text_id.as_ref())
        .expect("WebView2 全文");
    assert!(
        eula.text
            .contains("MICROSOFT EDGE WEBVIEW2 RUNTIME (FIXED VERSION) - LICENSE TERMS")
    );
    assert_eq!(eula.file_name, "webview2-license.txt");

    // without_text：每条无全文的条目都有原因，且能按 (group, name) 找到。
    let without: Vec<(Group, &str, MissingReason)> = texts
        .without_text
        .iter()
        .map(|w| (w.group, w.name.as_str(), w.reason))
        .collect();
    assert_eq!(
        without,
        [
            (
                Group::Toolchain,
                "mingw-w64-ucrt-x86_64-tzdata",
                MissingReason::NoLicenseDir
            ),
            (Group::Rust, "some-git-dep", MissingReason::NotUtf8),
            (
                Group::Npm,
                "@scope/no-license",
                MissingReason::NoLicenseFile
            ),
        ]
    );

    // 去重：全文表里没有两份内容相同的文本；按 id 排序。
    let mut ids: Vec<&str> = texts.texts.iter().map(|t| t.id.as_str()).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted);
    ids.dedup();
    assert_eq!(ids.len(), texts.texts.len());
    let mut hashes: Vec<&str> = texts.texts.iter().map(|t| t.sha256.as_str()).collect();
    hashes.sort_unstable();
    hashes.dedup();
    assert_eq!(hashes.len(), texts.texts.len(), "全文表不应有重复内容");
    // 5 份：gcc 拼接、zlib、serde/windows-sys 共享、crc-catalog 拼接、antd、string-width ×2、@scope/pkg、WebView2 → 9 份？
    // 逐项数：gcc、zlib、LICENSE-APACHE、crc、antd、string-width-cjs、string-width、@scope/pkg、eula = 9。
    assert_eq!(texts.texts.len(), 9);
}

#[test]
fn texts_render_is_deterministic_and_round_trips() {
    let file = build(
        &inputs(),
        &OverridesFile {
            overrides: Vec::new(),
        },
    )
    .expect("组装");
    let first = collect_texts(&file, &text_inputs()).expect("收集全文");
    let second = collect_texts(&file, &text_inputs()).expect("再次收集");
    let rendered = render_texts(&first).expect("渲染");
    assert_eq!(rendered, render_texts(&second).expect("渲染"));
    assert!(rendered.ends_with('\n'));
    assert!(!rendered.starts_with('\u{feff}'));
    let parsed: LicenseTextsFile = serde_json::from_str(&rendered).expect("回读");
    assert_eq!(parsed, first);
    assert_eq!(parsed.schema, TEXTS_SCHEMA);
    // `textId` 缺省时省略键（文件紧凑），解析回来是 None。
    assert!(rendered.contains("\"name\": \"mingw-w64-ucrt-x86_64-tzdata\""));
    assert!(!rendered.contains("\"textId\": null"));
    // 原因是 kebab-case。
    assert!(rendered.contains("\"reason\": \"no-license-dir\""));
    assert!(rendered.contains("\"reason\": \"not-utf8\""));
    assert!(rendered.contains("\"reason\": \"no-license-file\""));
}

#[test]
fn webview2_license_missing_is_an_error_not_a_silent_gap() {
    let file = build(
        &inputs(),
        &OverridesFile {
            overrides: Vec::new(),
        },
    )
    .expect("组装");
    let mut inputs = text_inputs();
    inputs.webview2_license = fixture_dir().join("does-not-exist.txt");
    let texts = collect_texts(&file, &inputs).expect("收集本身不报错");
    // 库层面：文件缺失记为 without_text（no-license-file），WebView2 组那一条没有 textId；
    // `main` 在收集前就对缺失 bail!（它是随安装包分发的条款，不能没有全文）。
    assert_eq!(
        ref_names(&texts.webview2),
        [("Microsoft Edge WebView2 Fixed Version Runtime", false)]
    );
    let webview2_missing: Vec<(Group, MissingReason)> = texts
        .without_text
        .iter()
        .filter(|w| w.group == Group::Webview2)
        .map(|w| (w.group, w.reason))
        .collect();
    assert_eq!(
        webview2_missing,
        [(Group::Webview2, MissingReason::NoLicenseFile)]
    );
}

#[test]
fn missing_reason_serializes_as_kebab_case() {
    assert_eq!(
        serde_json::to_string(&MissingReason::NoLicenseDir).expect("序列化"),
        "\"no-license-dir\""
    );
    assert_eq!(
        serde_json::to_string(&MissingReason::Unreadable).expect("序列化"),
        "\"unreadable\""
    );
    let parsed: MissingReason = serde_json::from_str("\"no-license-file\"").expect("反序列化");
    assert_eq!(parsed, MissingReason::NoLicenseFile);
}
