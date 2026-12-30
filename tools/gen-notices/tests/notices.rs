//! gen-notices 的解析 / 组装测试：输入是 `tests/fixtures/notices/` 下的最小样例（与真实 lock 同形），
//! 不调用 cargo、不读仓库里的真实清单。

use std::path::Path;

use gen_notices::{
    GeneratedFrom, Group, Inputs, NoticesFile, Override, OverridesFile, build, npm_from_lock,
    render, rust_from_metadata, sha256_bytes, toolchain_from_lock,
};

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("notices")
        .join(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("读取夹具 {} 失败: {err}", path.display()))
}

fn inputs() -> Inputs {
    let cargo_metadata = fixture("cargo-metadata.json");
    let npm_lock = fixture("package-lock.json");
    let toolchain_lock = fixture("toolchain.lock.json");
    Inputs {
        generated_from: GeneratedFrom {
            cargo_lock_sha256: sha256_bytes(cargo_metadata.as_bytes()),
            npm_lock_sha256: sha256_bytes(npm_lock.as_bytes()),
            toolchain_lock_sha256: sha256_bytes(toolchain_lock.as_bytes()),
        },
        cargo_metadata,
        npm_lock,
        toolchain_lock,
    }
}

fn overrides(entries: Vec<Override>) -> OverridesFile {
    OverridesFile { overrides: entries }
}

fn names(entries: &[gen_notices::NoticeEntry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.name.as_str()).collect()
}

#[test]
fn rust_entries_skip_workspace_members_dedupe_and_point_to_crates_io() {
    let entries = rust_from_metadata(&fixture("cargo-metadata.json")).expect("解析 cargo metadata");
    // 按 name 排序；workspace 成员（source = null）不进清单；重复的 serde 只留一条。
    assert_eq!(names(&entries), ["serde", "some-git-dep", "windows-sys"]);

    let serde = &entries[0];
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
    let git = &entries[1];
    assert_eq!(
        git.source.as_deref(),
        Some("git+https://example.com/x/y?rev=abc")
    );

    // 只有 license_file 没有 license：license = null，license_file 保留给 override 判断用。
    let windows = &entries[2];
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
            ("@scope/pkg", "1.0.0"),
            ("antd", "6.0.0"),
            ("string-width", "4.2.3"),
            ("string-width", "5.1.2")
        ]
    );
    // 来源页用 npmjs.com 而不是 lock 里镜像相关的 resolved。
    assert_eq!(
        entries[1].source.as_deref(),
        Some("https://www.npmjs.com/package/antd/v/6.0.0")
    );
    // 非 SPDX 的许可证字符串原样保留。
    assert_eq!(
        entries[0].license.as_deref(),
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

    // generatedFrom 原样记录三份输入的哈希。
    assert_eq!(first.generated_from, inputs().generated_from);
    // 只在元数据里有值时才写 licenseFile / repository（文件保持紧凑）。
    let text = rendered;
    assert!(text.contains("\"licenseFile\": \"LICENSE-APACHE\""));
    assert!(text.contains("\"repository\": \"https://github.com/serde-rs/serde\""));
    assert!(!text.contains("\"licenseFile\": null"));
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
