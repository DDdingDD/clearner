//! fetch-webview2：按 `packaging/webview2.lock.json` 下载、校验、解压 `WebView2` 固定版运行时
//! 到 `apps/desktop/src-tauri/.webview2/`（SRS TBD-08 / NFR-PKG-002，架构 §16.1）。
//!
//! 子命令：
//! - `fetch`：按 lock 取 `.cab`（`--cab` 喂本地文件，或按 `urls` 下载到 `<dest>/cache/`），
//!   校验 SHA-256 与字节数，`expand.exe` 解压，按标记 `msedgewebview2.exe` 定位运行时目录，
//!   改名到 `<dest>/EBWebView/`（先删旧树）
//! - `verify`：运行时目录与标记 exe 存在、文件数非零（任一不符退出码 1）
//! - `info`：打印 lock 概要与本地安装状态
//! - `hash`：对本地 `.cab` 算 SHA-256 / 字节数，输出可直接粘进 lock 的 JSON 片段
//!
//! 与 fetch-toolchain 同理是独立工具，不参与判题与桌面运行期；`.webview2/` 不入库（.gitignore），
//! `tauri build --config src-tauri/tauri.packaging.conf.json` 把它当资源复制到 exe 旁。

mod expand;
mod http;
mod lock;
mod util;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use serde::Serialize;

use crate::lock::Webview2Lock;

fn workspace_root() -> PathBuf {
    let raw = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    // 不用 canonicalize：它会返回 `\\?\` 前缀的 verbatim 路径，MinGW 工具链处理不好。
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

fn default_lock() -> PathBuf {
    workspace_root()
        .join("packaging")
        .join("webview2.lock.json")
}

/// 默认 `apps/desktop/src-tauri/.webview2`：必须是这个位置，tauri-build 把 `fixedRuntime.path`
/// 原样当作相对 `src-tauri` 的资源路径。
fn default_dest() -> PathBuf {
    workspace_root()
        .join("apps")
        .join("desktop")
        .join("src-tauri")
        .join(".webview2")
}

#[derive(Parser)]
#[command(
    name = "fetch-webview2",
    about = "下载、校验、解压 WebView2 固定版运行时（SRS TBD-08 / NFR-PKG-002）"
)]
struct Cli {
    /// lock 路径（默认 packaging/webview2.lock.json）
    #[arg(long, global = true)]
    lock: Option<PathBuf>,
    /// 运行时根目录（默认 `apps/desktop/src-tauri/.webview2`；产生 `cache/` 与 `EBWebView/`）
    #[arg(long, global = true)]
    dest: Option<PathBuf>,
    /// 整个 `.cab` 下载的总超时（秒；实测 417 MB 在家用宽带上 1–3 分钟）
    #[arg(long, global = true, default_value_t = 3600)]
    timeout_secs: u64,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 按 lock 下载（或 `--cab` 复制本地文件）、校验、解压到 `<dest>/EBWebView/`
    Fetch {
        /// 已下载的 `.cab`（官方页面手动下载时用；仍按 lock 校验哈希与字节数）
        #[arg(long)]
        cab: Option<PathBuf>,
    },
    /// 检查运行时目录与标记 exe 存在（任一不符退出码 1）
    Verify,
    /// 打印 lock 概要与本地安装状态
    Info,
    /// 对本地 `.cab` 算 SHA-256 / 字节数（更新 lock 用）
    Hash {
        /// `.cab` 文件路径
        #[arg(long)]
        cab: PathBuf,
    },
}

impl Cli {
    fn lock_path(&self) -> PathBuf {
        self.lock.clone().unwrap_or_else(default_lock)
    }

    fn dest_path(&self) -> PathBuf {
        self.dest.clone().unwrap_or_else(default_dest)
    }
}

/// `hash` 子命令的输出：字段名与 lock 一致，便于手工粘贴。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HashOutput {
    version: String,
    file_name: String,
    sha256: String,
    bytes: u64,
}

fn main() -> Result<()> {
    // rustls 需要显式安装 provider。选 ring 而不是 aws-lc-rs：后者在 Windows 上要 NASM/CMake，
    // 对开发期工具是不必要的负担（与 fetch-toolchain 同一取舍）。
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    let cli = Cli::parse();
    let timeout = Duration::from_secs(cli.timeout_secs);
    match &cli.command {
        Command::Fetch { cab } => cmd_fetch(&cli, cab.as_deref(), timeout)?,
        Command::Verify => {
            if cmd_verify(&cli)? != 0 {
                std::process::exit(1);
            }
        }
        Command::Info => cmd_info(&cli)?,
        Command::Hash { cab } => cmd_hash(cab)?,
    }
    Ok(())
}

/// 从 `.cab` 文件名猜版本（`Microsoft.WebView2.FixedVersionRuntime.<版本>.x64.cab`）。
fn version_from_file_name(file_name: &str) -> Option<String> {
    let rest = file_name.strip_prefix("Microsoft.WebView2.FixedVersionRuntime.")?;
    let end = rest.find(".x64.cab").or_else(|| rest.find(".arm64.cab"))?;
    Some(rest[..end].to_string())
}

// ---------------------------------------------------------------- fetch

fn runtime_target(dest: &Path, lock: &Webview2Lock) -> Result<PathBuf> {
    let name = lock
        .runtime_dir_name()
        .context("lock 的 targetDir 缺少目录名")?;
    Ok(dest.join(name))
}

fn cmd_fetch(cli: &Cli, cab: Option<&Path>, timeout: Duration) -> Result<()> {
    let lock = Webview2Lock::load(&cli.lock_path())?;
    let dest = cli.dest_path();
    let cache_dir = dest.join("cache");
    fs::create_dir_all(&cache_dir)
        .with_context(|| format!("创建目录失败: {}", cache_dir.display()))?;
    let cached_cab = cache_dir.join(&lock.file_name);

    // 1. 取 .cab：本地文件复制进 cache/（统一位置，便于 CI 缓存与重复 fetch），否则按 urls 下载。
    if let Some(path) = cab {
        if path == cached_cab {
            // 已在 cache/ 里：只校验
            http::check_file(path, &lock.sha256, lock.bytes)?;
        } else {
            let bytes = fs::copy(path, &cached_cab).with_context(|| {
                format!(
                    "复制 .cab 失败: {} -> {}",
                    path.display(),
                    cached_cab.display()
                )
            })?;
            if bytes != lock.bytes {
                let _ = fs::remove_file(&cached_cab);
                bail!(
                    "本地 .cab 字节数与 lock 不符: {}（期望 {}，实际 {bytes}）",
                    path.display(),
                    lock.bytes
                );
            }
            http::check_file(&cached_cab, &lock.sha256, lock.bytes)?;
        }
        eprintln!("  本地 .cab 已校验: {}", cached_cab.display());
    } else {
        let source = http::fetch_cab(&lock.urls, &cached_cab, &lock.sha256, lock.bytes, timeout)?;
        eprintln!(
            "  .cab 来源: {}",
            match source {
                http::FetchSource::Network => "网络",
                http::FetchSource::Cache => "cache/ 复用",
            }
        );
    }

    // 2. 解压到 --dest 下的临时 staging（与目标同卷，rename 才是原子的），再整体改名。
    let staging = tempfile::Builder::new()
        .prefix(".staging-")
        .tempdir_in(&dest)
        .context("创建解压临时目录失败")?;
    let started = std::time::Instant::now();
    expand::extract_cab(&cached_cab, staging.path())?;
    eprintln!("  解压耗时 {} ms", started.elapsed().as_millis());

    // 3. 定位运行时目录并改名到 <dest>/EBWebView。
    let target = runtime_target(&dest, &lock)?;
    let report = expand::move_into_place(staging.path(), &lock.marker_exe, &target)?;
    println!(
        "WebView2 固定版运行时 {} ({}) 已安装",
        lock.version, lock.arch
    );
    println!("目录: {}", report.runtime_dir.display());
    println!(
        "文件: {} 个，{}",
        report.file_count,
        util::mib(report.total_bytes)
    );
    println!(".cab: {} ({})", cached_cab.display(), util::mib(lock.bytes));
    if report.file_count != lock.installed.file_count
        || report.total_bytes != lock.installed.total_bytes
    {
        println!(
            "注意：解压结果与 lock 记录的 installed 不一致，请把下面这段更新进 {} 的 \"installed\"：",
            cli.lock_path().display()
        );
        println!(
            "\"installed\": {{ \"fileCount\": {}, \"totalBytes\": {} }}",
            report.file_count, report.total_bytes
        );
    }
    // staging 的 TempDir 在 drop 时会尝试删除已空目录；ignore 错误即可。
    Ok(())
}

// ---------------------------------------------------------------- verify

/// 返回不符的条数（0 = 通过）。
fn cmd_verify(cli: &Cli) -> Result<usize> {
    let lock = Webview2Lock::load(&cli.lock_path())?;
    let target = runtime_target(&cli.dest_path(), &lock)?;
    let mut problems = 0;
    let marker = target.join(&lock.marker_exe);
    if !marker.is_file() {
        eprintln!("缺失: {}", marker.display());
        problems += 1;
    }
    let (bytes, files) = util::dir_stats(&target)?;
    if files == 0 {
        eprintln!("运行时目录为空或不存在: {}", target.display());
        problems += 1;
    } else if files != lock.installed.file_count || bytes != lock.installed.total_bytes {
        eprintln!(
            "与 lock 记录的解压结果不符：文件 {}（lock {}），字节 {bytes}（lock {}）",
            files, lock.installed.file_count, lock.installed.total_bytes
        );
        problems += 1;
    }
    let cab = cli.dest_path().join("cache").join(&lock.file_name);
    let cab_state = if cab.is_file() {
        match http::check_file(&cab, &lock.sha256, lock.bytes) {
            Ok(()) => "cache/ 中的 .cab 与 lock 一致".to_string(),
            Err(err) => {
                problems += 1;
                format!("cache/ 中的 .cab 与 lock 不符: {err:#}")
            }
        }
    } else {
        "cache/ 无 .cab（不影响已安装的运行时）".to_string()
    };
    if problems == 0 {
        println!(
            "WebView2 固定版运行时 {} 完整：{} 个文件，{}；{}",
            lock.version,
            files,
            util::mib(bytes),
            cab_state
        );
    } else {
        eprintln!("WebView2 固定版运行时校验未通过（{problems} 项不符）");
    }
    Ok(problems)
}

// ---------------------------------------------------------------- info

fn cmd_info(cli: &Cli) -> Result<()> {
    let lock = Webview2Lock::load(&cli.lock_path())?;
    println!("产品: {} ({})", lock.product, lock.arch);
    println!("版本: {}", lock.version);
    println!("文件: {}（{}）", lock.file_name, util::mib(lock.bytes));
    println!("sha256: {}", lock.sha256);
    for url in &lock.urls {
        println!("直链: {url}");
    }
    println!("下载页: {}", lock.download_page);
    println!("许可: {}（全文 {}）", lock.license, lock.license_file);
    println!(
        "目标目录: {}（--dest 缺省 {}）",
        lock.target_dir,
        default_dest().display()
    );
    let target = runtime_target(&cli.dest_path(), &lock)?;
    let (bytes, files) = util::dir_stats(&target)?;
    println!(
        "本地: {}（{} 个文件，{}）",
        if target.is_dir() {
            "已安装"
        } else {
            "未安装"
        },
        files,
        util::mib(bytes)
    );
    Ok(())
}

// ---------------------------------------------------------------- hash

fn cmd_hash(cab: &Path) -> Result<()> {
    let bytes = fs::metadata(cab)
        .with_context(|| format!("读取文件属性失败: {}", cab.display()))?
        .len();
    let sha256 = util::sha256_file(cab)?;
    let file_name = cab
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let output = HashOutput {
        version: version_from_file_name(&file_name).unwrap_or_default(),
        file_name,
        sha256,
        bytes,
    };
    println!("{}", serde_json::to_string_pretty(&output)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_parsed_from_official_file_name() {
        assert_eq!(
            version_from_file_name("Microsoft.WebView2.FixedVersionRuntime.159.0.4402.78.x64.cab")
                .as_deref(),
            Some("159.0.4402.78")
        );
        assert_eq!(
            version_from_file_name(
                "Microsoft.WebView2.FixedVersionRuntime.158.0.4370.61.arm64.cab"
            )
            .as_deref(),
            Some("158.0.4370.61")
        );
        assert_eq!(version_from_file_name("random.cab"), None);
    }

    #[test]
    fn runtime_target_uses_last_segment_of_target_dir() {
        let lock = Webview2Lock::load(&default_lock()).unwrap();
        assert_eq!(
            runtime_target(Path::new(r"C:\x\.webview2"), &lock).unwrap(),
            PathBuf::from(r"C:\x\.webview2\EBWebView")
        );
    }

    #[test]
    fn default_dest_is_under_the_tauri_shell() {
        let dest = default_dest();
        assert!(
            dest.ends_with("apps/desktop/src-tauri/.webview2")
                || dest
                    .to_string_lossy()
                    .replace('\\', "/")
                    .ends_with("apps/desktop/src-tauri/.webview2")
        );
        assert!(dest.is_absolute());
    }
}
