//! gen-notices：生成 / 校验 `packaging/third-party-notices.json`（SRS INS-006 / NFR-PKG-003，架构 §16.1）。
//!
//! - 默认：读 `cargo metadata`、`frontend/package-lock.json`、`packaging/toolchain.lock.json` 与
//!   `packaging/license-overrides.json`，写出清单（确定性输出，见 lib.rs）；
//! - `--check`：重新生成到内存并与入库文件逐字节比对，清单漂移或有未补的 `license = null` 条目时退出码 1。
//!   CI 跑的就是它：改了依赖没重新生成清单，或者升级后 override 指向了不存在的条目，都会在这里被拦住。
//!
//! 退出码：`0` 成功；`1` 清单漂移 / 缺许可证 / override 过期；操作错误（文件缺失、cargo metadata 失败）同样为 1。

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use clap::Parser;

use gen_notices::{Group, Inputs, OverridesFile, build, render, sha256_file};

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
    /// 人工补许可证的配置（默认 packaging/license-overrides.json）
    #[arg(long)]
    overrides: Option<PathBuf>,
    /// 只校验：与入库文件逐字节比对，漂移或缺许可证退出码 1
    #[arg(long)]
    check: bool,
    /// cargo metadata 的目标平台过滤（默认 x86_64-pc-windows-msvc，与桌面壳一致）
    #[arg(long, default_value = "x86_64-pc-windows-msvc")]
    filter_platform: String,
}

impl Cli {
    fn out_path(&self) -> PathBuf {
        self.out.clone().unwrap_or_else(|| {
            workspace_root()
                .join("packaging")
                .join("third-party-notices.json")
        })
    }

    fn overrides_path(&self) -> PathBuf {
        self.overrides.clone().unwrap_or_else(|| {
            workspace_root()
                .join("packaging")
                .join("license-overrides.json")
        })
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let inputs = gather_inputs(&cli.filter_platform)?;
    let overrides = load_overrides(&cli.overrides_path())?;
    let file = build(&inputs, &overrides)?;
    let missing = file.missing_licenses();

    if cli.check {
        let rendered = render(&file)?;
        let current = std::fs::read_to_string(cli.out_path()).with_context(|| {
            format!(
                "读取入库清单失败: {}（先运行 `cargo run -p gen-notices` 生成）",
                cli.out_path().display()
            )
        })?;
        if current != rendered {
            println!(
                "清单已漂移：{}，请运行 `cargo run -p gen-notices` 重新生成",
                cli.out_path().display()
            );
            print_diff_hint(&current, &rendered);
        }
        if !missing.is_empty() {
            println!("缺许可证的条目（在 license-overrides.json 里补上并写明理由）：");
            for (group, entry) in &missing {
                println!(
                    "  {:<9} {} {}",
                    format!("{group:?}").to_lowercase(),
                    entry.name,
                    entry.version
                );
            }
        }
        if current != rendered || !missing.is_empty() {
            std::process::exit(1);
        }
        println!(
            "清单与入库文件一致：工具链 {} / Rust {} / npm {}",
            file.toolchain.len(),
            file.rust.len(),
            file.npm.len()
        );
        return Ok(());
    }

    let rendered = render(&file)?;
    write_atomic(&cli.out_path(), rendered.as_bytes())?;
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
        for (group, entry) in &missing {
            println!(
                "  {:<9} {} {}",
                format!("{group:?}").to_lowercase(),
                entry.name,
                entry.version
            );
        }
    }
    println!(
        "已写入 {}（{} 字节）",
        cli.out_path().display(),
        rendered.len()
    );
    Ok(())
}

/// 读三份来源并记下三份 lock 的哈希。`cargo metadata` 用 `--locked`：清单必须对应 lock 里的版本，
/// 不是本地碰巧解析出的版本。
fn gather_inputs(filter_platform: &str) -> Result<Inputs> {
    let root = workspace_root();
    let cargo_lock = root.join("Cargo.lock");
    let npm_lock = root.join("frontend").join("package-lock.json");
    let toolchain_lock = root.join("packaging").join("toolchain.lock.json");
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
        generated_from: gen_notices::GeneratedFrom {
            cargo_lock_sha256: sha256_file(&cargo_lock)?,
            npm_lock_sha256: sha256_file(&npm_lock)?,
            toolchain_lock_sha256: sha256_file(&toolchain_lock)?,
        },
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
