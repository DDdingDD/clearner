//! gen-notices：生成 / 校验 `packaging/third-party-notices.json` 与 `packaging/license-texts.json`
//! （SRS INS-006 / NFR-PKG-003 / TBD-23，架构 §16.1）。
//!
//! - 默认：读 `cargo metadata`、`frontend/package-lock.json`、`packaging/toolchain.lock.json`、
//!   `packaging/webview2.lock.json` 与 `packaging/license-overrides.json`，写出两份文件（确定性输出，见 lib.rs）；
//!   全文另需本机的 `.toolchain/ucrt64`、cargo 注册表源码与 `frontend/node_modules`（都是 `fetch` / `npm ci` 的产物）；
//! - `--check`：重新生成到内存并与入库文件逐字节比对，任一漂移或有未补的 `license = null` 条目时退出码 1。
//!   CI 跑的就是它：改了依赖没重新生成清单，或者升级后 override 指向了不存在的条目，都会在这里被拦住。
//!
//! 退出码：`0` 成功；`1` 清单 / 全文漂移、缺许可证、override 过期；操作错误（文件缺失、cargo metadata 失败）同样为 1。

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use clap::Parser;

use gen_notices::{
    Group, Inputs, LicenseTextsFile, NoticeEntry, NoticesFile, OverridesFile, TextInputs, build,
    collect_texts, render, render_texts, sha256_file,
};

fn workspace_root() -> PathBuf {
    let raw = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    // 与 fetch-toolchain 同样的规范化：不用 canonicalize，避免 `\\?\` 前缀。
    let mut normalized = PathBuf::new();
    for comp in raw.components() {
        match comp {
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            std::path::Component::CurDir => {}
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

#[derive(Parser)]
#[command(
    name = "gen-notices",
    version,
    about = "生成 / 校验结构化第三方许可清单（SRS INS-006 / NFR-PKG-003）"
)]
struct Cli {
    /// 输出路径（默认 packaging/third-party-notices.json）
    #[arg(long)]
    out: Option<PathBuf>,
    /// 许可全文输出路径（默认 packaging/license-texts.json）
    #[arg(long)]
    texts_out: Option<PathBuf>,
    /// 人工补许可证的配置（默认 packaging/license-overrides.json）
    #[arg(long)]
    overrides: Option<PathBuf>,
    /// 只校验：与入库文件逐字节比对，漂移或缺许可证退出码 1
    #[arg(long)]
    check: bool,
    /// cargo metadata 的目标平台过滤（默认 x86_64-pc-windows-msvc，与桌面壳一致）
    #[arg(long, default_value = "x86_64-pc-windows-msvc")]
    filter_platform: String,
    /// 内置工具链目录（默认 .toolchain/ucrt64；全文的「工具链」组读它的 share/licenses/）
    #[arg(long)]
    toolchain_dir: Option<PathBuf>,
    /// `WebView2` 许可全文（默认按 `packaging/webview2.lock.json` 的 `licenseFile`，相对仓库根）
    #[arg(long)]
    webview2_license: Option<PathBuf>,
    /// `frontend/node_modules` 的位置（默认 `frontend/node_modules`；全文的「npm」组读它）
    #[arg(long)]
    node_modules: Option<PathBuf>,
}

impl Cli {
    fn out_path(&self) -> PathBuf {
        self.out.clone().unwrap_or_else(|| {
            workspace_root()
                .join("packaging")
                .join("third-party-notices.json")
        })
    }

    fn texts_out_path(&self) -> PathBuf {
        self.texts_out.clone().unwrap_or_else(|| {
            workspace_root()
                .join("packaging")
                .join("license-texts.json")
        })
    }

    fn overrides_path(&self) -> PathBuf {
        self.overrides.clone().unwrap_or_else(|| {
            workspace_root()
                .join("packaging")
                .join("license-overrides.json")
        })
    }

    fn toolchain_dir_path(&self) -> PathBuf {
        self.toolchain_dir
            .clone()
            .unwrap_or_else(|| workspace_root().join(".toolchain").join("ucrt64"))
    }

    fn node_modules_path(&self) -> PathBuf {
        self.node_modules
            .clone()
            .unwrap_or_else(|| workspace_root().join("frontend").join("node_modules"))
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let inputs = gather_inputs(&cli.filter_platform)?;
    let overrides = load_overrides(&cli.overrides_path())?;
    let file = build(&inputs, &overrides)?;
    let missing = file.missing_licenses();

    // 全文：需要本机的工具链 / cargo 注册表 / node_modules；输入缺失（没有 node_modules 等）是操作错误，
    // 与清单漂移区分开——`--check` 时同样要能生成，否则无法比对。
    let text_inputs = gather_text_inputs(&cli, &inputs)?;
    let texts = collect_texts(&file, &text_inputs)?;

    if cli.check {
        run_check(&cli, &file, &texts, &missing);
        return Ok(());
    }
    run_write(&cli, &file, &texts, &missing)
}

/// `--check`：两份文件逐字节比对 + 缺许可证检查；任一不符退出码 1。
fn run_check(
    cli: &Cli,
    file: &NoticesFile,
    texts: &LicenseTextsFile,
    missing: &[(Group, &NoticeEntry)],
) {
    let rendered = render(file).expect("渲染清单");
    let rendered_texts = render_texts(texts).expect("渲染全文");
    let current = std::fs::read_to_string(cli.out_path()).unwrap_or_else(|err| {
        panic!(
            "读取入库清单失败: {}（{err}；先运行 `cargo run -p gen-notices` 生成）",
            cli.out_path().display()
        )
    });
    let current_texts = std::fs::read_to_string(cli.texts_out_path()).unwrap_or_else(|err| {
        panic!(
            "读取入库许可全文失败: {}（{err}；先运行 `cargo run -p gen-notices` 生成）",
            cli.texts_out_path().display()
        )
    });
    let notices_drift = current != rendered;
    let texts_drift = current_texts != rendered_texts;
    if notices_drift {
        println!(
            "清单已漂移：{}，请运行 `cargo run -p gen-notices` 重新生成",
            cli.out_path().display()
        );
        print_diff_hint(&current, &rendered);
    }
    if texts_drift {
        println!(
            "许可全文已漂移：{}，请运行 `cargo run -p gen-notices` 重新生成",
            cli.texts_out_path().display()
        );
        print_diff_hint(&current_texts, &rendered_texts);
    }
    if !missing.is_empty() {
        println!("缺许可证的条目（在 license-overrides.json 里补上并写明理由）：");
        print_missing(missing);
    }
    if notices_drift || texts_drift || !missing.is_empty() {
        std::process::exit(1);
    }
    println!(
        "清单与入库文件一致：工具链 {} / Rust {} / npm {} / WebView2 {}",
        file.toolchain.len(),
        file.rust.len(),
        file.npm.len(),
        file.webview2.len()
    );
    println!(
        "许可全文与入库文件一致：{} 份，未收录 {} 条",
        texts.texts.len(),
        texts.without_text.len()
    );
}

/// 默认模式：写两份文件并打印摘要。
fn run_write(
    cli: &Cli,
    file: &NoticesFile,
    texts: &LicenseTextsFile,
    missing: &[(Group, &NoticeEntry)],
) -> Result<()> {
    let rendered = render(file)?;
    write_atomic(&cli.out_path(), rendered.as_bytes())?;
    let rendered_texts = render_texts(texts)?;
    write_atomic(&cli.texts_out_path(), rendered_texts.as_bytes())?;
    for group in Group::ALL {
        println!("{}：{} 条", group.label(), file.group(group).len());
    }
    if missing.is_empty() {
        println!("所有条目都有许可证");
    } else {
        println!(
            "注意：{} 条缺许可证（`--check` 会失败），请在 {} 里补上并写明理由：",
            missing.len(),
            cli.overrides_path().display()
        );
        print_missing(missing);
    }
    println!(
        "已写入 {}（{} 字节）",
        cli.out_path().display(),
        rendered.len()
    );
    for group in Group::ALL {
        let with_text = texts
            .group(group)
            .iter()
            .filter(|r| r.text_id.is_some())
            .count();
        println!(
            "全文 {}：{with_text}/{} 条有全文",
            group.label(),
            texts.group(group).len()
        );
    }
    println!(
        "全文去重后 {} 份，未收录 {} 条；已写入 {}（{} 字节）",
        texts.texts.len(),
        texts.without_text.len(),
        cli.texts_out_path().display(),
        rendered_texts.len()
    );
    Ok(())
}

fn print_missing(missing: &[(Group, &NoticeEntry)]) {
    for (group, entry) in missing {
        println!(
            "  {:<9} {} {}",
            format!("{group:?}").to_lowercase(),
            entry.name,
            entry.version
        );
    }
}

/// 读四份来源并记下四份 lock 的哈希。`cargo metadata` 用 `--locked`：清单必须对应 lock 里的版本，
/// 不是本地碰巧解析出的版本。
fn gather_inputs(filter_platform: &str) -> Result<Inputs> {
    let root = workspace_root();
    let cargo_lock = root.join("Cargo.lock");
    let npm_lock = root.join("frontend").join("package-lock.json");
    let toolchain_lock = root.join("packaging").join("toolchain.lock.json");
    let webview2_lock = root.join("packaging").join("webview2.lock.json");
    let metadata = Command::new("cargo")
        .args([
            "metadata",
            "--format-version",
            "1",
            "--locked",
            "--filter-platform",
            filter_platform,
        ])
        .current_dir(&root)
        .output()
        .context("运行 cargo metadata 失败")?;
    if !metadata.status.success() {
        bail!(
            "cargo metadata 失败（exit {}）：{}",
            metadata.status,
            String::from_utf8_lossy(&metadata.stderr).trim()
        );
    }
    Ok(Inputs {
        cargo_metadata: String::from_utf8(metadata.stdout)
            .context("cargo metadata 输出不是 UTF-8")?,
        npm_lock: std::fs::read_to_string(&npm_lock)
            .with_context(|| format!("读取 {} 失败", npm_lock.display()))?,
        toolchain_lock: std::fs::read_to_string(&toolchain_lock)
            .with_context(|| format!("读取 {} 失败", toolchain_lock.display()))?,
        webview2_lock: std::fs::read_to_string(&webview2_lock)
            .with_context(|| format!("读取 {} 失败", webview2_lock.display()))?,
        generated_from: gen_notices::GeneratedFrom {
            cargo_lock_sha256: sha256_file(&cargo_lock)?,
            npm_lock_sha256: sha256_file(&npm_lock)?,
            toolchain_lock_sha256: sha256_file(&toolchain_lock)?,
            webview2_lock_sha256: sha256_file(&webview2_lock)?,
        },
    })
}

/// 全文的输入：路径默认值 + `webview2.lock.json` 的 `licenseFile`（相对仓库根）。`--webview2-license` 可覆盖。
fn gather_text_inputs(cli: &Cli, inputs: &Inputs) -> Result<TextInputs> {
    let lock = gen_notices::texts::Webview2LockFields::parse(&inputs.webview2_lock)?;
    let license_path = cli.webview2_license.clone().unwrap_or_else(|| {
        let declared = Path::new(&lock.license_file);
        if declared.is_absolute() {
            declared.to_path_buf()
        } else {
            workspace_root().join(declared)
        }
    });
    if !license_path.is_file() {
        bail!(
            "WebView2 许可全文不存在: {}（lock 的 licenseFile = {:?}；这是随安装包分发的条款，不能缺失）",
            license_path.display(),
            lock.license_file
        );
    }
    let toolchain_dir = cli.toolchain_dir_path();
    if !toolchain_dir.join("share").join("licenses").is_dir() {
        bail!(
            "工具链许可目录不存在: {}（先运行 `cargo run -p fetch-toolchain -- fetch`，或用 --toolchain-dir 指定）",
            toolchain_dir.display()
        );
    }
    let node_modules = cli.node_modules_path();
    if !node_modules.is_dir() {
        bail!(
            "node_modules 不存在: {}（先在 frontend/ 下 `npm ci`，或用 --node-modules 指定）",
            node_modules.display()
        );
    }
    Ok(TextInputs {
        generated_from: gen_notices::TextsGeneratedFrom {
            cargo_lock_sha256: inputs.generated_from.cargo_lock_sha256.clone(),
            npm_lock_sha256: inputs.generated_from.npm_lock_sha256.clone(),
            toolchain_lock_sha256: inputs.generated_from.toolchain_lock_sha256.clone(),
            webview2_lock_sha256: inputs.generated_from.webview2_lock_sha256.clone(),
            webview2_license_sha256: sha256_file(&license_path)?,
        },
        toolchain_dir,
        cargo_metadata: inputs.cargo_metadata.clone(),
        npm_lock: inputs.npm_lock.clone(),
        node_modules,
        webview2_license: license_path,
    })
}

fn load_overrides(path: &Path) -> Result<OverridesFile> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("读取 {} 失败", path.display()))?;
    let file: OverridesFile =
        serde_json::from_str(&text).with_context(|| format!("解析 {} 失败", path.display()))?;
    Ok(file)
}

/// 先写同目录临时文件再原子重命名，避免留下半截清单。
fn write_atomic(path: &Path, content: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("创建目录失败: {}", parent.display()))?;
    }
    let tmp = path.with_extension("tmp-write");
    std::fs::write(&tmp, content)
        .with_context(|| format!("写入临时文件失败: {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("替换文件失败: {}", path.display()))?;
    Ok(())
}

/// 只指出第一处不同的行号，不打印整段 diff（清单可能上千行）。
fn print_diff_hint(current: &str, rendered: &str) {
    let mut common = current.lines().zip(rendered.lines());
    let line = common
        .position(|(a, b)| a != b)
        .unwrap_or_else(|| current.lines().count().min(rendered.lines().count()))
        + 1;
    println!("第一处不同在第 {line} 行");
}
