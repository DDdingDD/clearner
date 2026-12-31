//! fetch-toolchain：按 manifest/lock 下载、校验、解压、裁剪内置 C 工具链
//! （SRS TBD-01 / TBD-18，架构 §19 阶段 0）。
//!
//! 子命令：
//! - `resolve`：下载 `ucrt64.db`，沿 `%DEPENDS%` 求闭包，写 `packaging/toolchain.lock.json`
//! - `fetch`：按 lock 下载到 `.toolchain/cache/`，校验 SHA-256，解压到 `.toolchain/ucrt64/`，
//!   裁剪，写 `.toolchain/report.json`、`.toolchain/licenses.txt` 与 `.toolchain/files.json`
//! - `probe`：绝对路径运行 gcc；在含空格 + 中文的目录里编译并运行 hello world（TBD-11/12 预检）
//! - `verify`：按 `files.json` 逐文件核对大小与 SHA-256（SRS INS-003 (b) 级；任一不符退出码 1）
//! - `info`：打印 lock 概要

mod extract;
mod files;
mod http;
mod lock;
mod manifest;
mod msys2;
mod probe;
mod prune;
mod util;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use serde::Serialize;

use crate::lock::{LockedPackage, ToolchainLock};
use crate::manifest::ToolchainManifest;

/// 单个包下载上限（gcc 包压缩后约 40 MiB，留足余量）。
const MAX_PACKAGE_BYTES: u64 = 512 << 20;
/// 包数据库上限（实测约 600 KiB）。
const MAX_DATABASE_BYTES: u64 = 64 << 20;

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

fn default_manifest() -> PathBuf {
    workspace_root()
        .join("packaging")
        .join("toolchain-manifest.json")
}

fn default_lock() -> PathBuf {
    workspace_root()
        .join("packaging")
        .join("toolchain.lock.json")
}

fn default_dest() -> PathBuf {
    workspace_root().join(".toolchain")
}

#[derive(Parser)]
#[command(
    name = "fetch-toolchain",
    version,
    about = "下载、校验、解压并裁剪内置 C 工具链（SRS TBD-01 / TBD-18）"
)]
struct Cli {
    /// manifest 路径（默认 packaging/toolchain-manifest.json）
    #[arg(long, global = true)]
    manifest: Option<PathBuf>,
    /// lock 路径（默认 packaging/toolchain.lock.json；resolve 写入，fetch 读取，缺失时自动 resolve）
    #[arg(long, global = true)]
    lock: Option<PathBuf>,
    /// 工具链安装目录（默认 .toolchain；产生 ucrt64/、cache/、report.json、licenses.txt、files.json）
    #[arg(long, global = true)]
    dest: Option<PathBuf>,
    /// 覆盖 manifest 的镜像列表（可重复；需以 / 结尾）
    #[arg(long = "mirror", global = true)]
    mirrors: Vec<String>,
    /// 单个文件下载总超时（秒）
    #[arg(long, global = true, default_value_t = 1800)]
    timeout_secs: u64,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 下载包数据库，求依赖闭包，写 lock
    Resolve,
    /// 按 lock 下载、校验、解压、裁剪
    Fetch {
        /// 只解压不裁剪（调试用）
        #[arg(long)]
        no_prune: bool,
    },
    /// 验证工具链可用：gcc --version + 含空格/中文路径编译运行 hello world
    Probe,
    /// 按 `.toolchain/files.json` 逐文件核对大小与 SHA-256（任一不符退出码 1）
    Verify,
    /// 打印 lock 概要
    Info,
}

impl Cli {
    fn manifest_path(&self) -> PathBuf {
        self.manifest.clone().unwrap_or_else(default_manifest)
    }

    fn lock_path(&self) -> PathBuf {
        self.lock.clone().unwrap_or_else(default_lock)
    }

    fn dest_path(&self) -> PathBuf {
        self.dest.clone().unwrap_or_else(default_dest)
    }
}

fn main() -> Result<()> {
    // rustls 需要显式安装 provider。选 ring 而不是 aws-lc-rs：后者在 Windows 上要 NASM/CMake，
    // 对开发期工具是不必要的负担（rustls 已把 ring provider 标为 deprecated，这里是明知故选）。
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    let cli = Cli::parse();
    let timeout = Duration::from_secs(cli.timeout_secs);
    match &cli.command {
        Command::Resolve => {
            let lock = cmd_resolve(&cli, timeout)?;
            print_lock_summary(&lock);
        }
        Command::Fetch { no_prune } => cmd_fetch(&cli, timeout, *no_prune)?,
        Command::Probe => cmd_probe(&cli)?,
        Command::Verify => {
            if cmd_verify(&cli)? != 0 {
                std::process::exit(1);
            }
        }
        Command::Info => {
            let lock = ToolchainLock::load(&cli.lock_path())?;
            print_lock_summary(&lock);
        }
    }
    Ok(())
}

fn load_manifest(cli: &Cli) -> Result<ToolchainManifest> {
    load_manifest_from(&cli.manifest_path())
}

fn load_manifest_from(path: &Path) -> Result<ToolchainManifest> {
    ToolchainManifest::load(path)
}

fn effective_mirrors(manifest: &ToolchainManifest, overrides: &[String]) -> Result<Vec<String>> {
    if overrides.is_empty() {
        return Ok(manifest.msys2().mirrors.clone());
    }
    for mirror in overrides {
        if !mirror.ends_with('/') {
            bail!("--mirror 必须以 '/' 结尾: {mirror}");
        }
    }
    Ok(overrides.to_vec())
}

// ---------------------------------------------------------------- resolve

fn cmd_resolve(cli: &Cli, timeout: Duration) -> Result<ToolchainLock> {
    let manifest = load_manifest(cli)?;
    let mirrors = effective_mirrors(&manifest, &cli.mirrors)?;
    let src = manifest.msys2();

    let relative = format!("{}/{}", src.repo, src.database);
    println!("下载包数据库 {relative}（镜像 {mirrors:?}）");
    let bytes = http::download_bytes(&mirrors, &relative, MAX_DATABASE_BYTES, timeout)?;
    println!("包数据库 {} 字节", util::mib(bytes.len() as u64));

    let packages = msys2::parse_database(&bytes)?;
    println!("包数据库含 {} 个包", packages.len());
    let closure = msys2::resolve_closure(&packages, &src.root_packages, &src.package_prefix)?;
    println!(
        "根包 {:?} 的依赖闭包共 {} 个包",
        src.root_packages,
        closure.len()
    );

    let locked: Vec<LockedPackage> = closure
        .into_iter()
        .map(|p| LockedPackage {
            name: p.name,
            version: p.version,
            filename: p.filename.clone(),
            sha256: p.sha256,
            license: p.license,
            url: Some(format!("{}/{}", src.repo, p.filename)),
            compressed_bytes: p.compressed_bytes,
            installed_bytes: p.installed_bytes,
            depends: p.depends,
        })
        .collect();
    let lock = ToolchainLock {
        profile: manifest.profile.clone(),
        generated_at: util::now_rfc3339(),
        repository: mirrors[0].clone(),
        total_compressed_bytes: locked.iter().map(|p| p.compressed_bytes).sum(),
        total_installed_bytes: locked.iter().map(|p| p.installed_bytes).sum(),
        packages: locked,
    };
    lock.write(&cli.lock_path())?;
    println!("已写入 {}", cli.lock_path().display());
    Ok(lock)
}

fn ensure_lock(cli: &Cli, timeout: Duration) -> Result<(ToolchainManifest, ToolchainLock)> {
    let manifest = load_manifest(cli)?;
    if cli.lock_path().exists() {
        let lock = ToolchainLock::load(&cli.lock_path())?;
        if lock.profile != manifest.profile {
            bail!(
                "lock profile `{}` 与 manifest profile `{}` 不一致，请重新 resolve",
                lock.profile,
                manifest.profile
            );
        }
        Ok((manifest, lock))
    } else {
        println!("lock 不存在，先执行 resolve");
        let lock = cmd_resolve(cli, timeout)?;
        Ok((manifest, lock))
    }
}

fn print_lock_summary(lock: &ToolchainLock) {
    println!(
        "profile={} 生成于 {} 共 {} 个包，压缩 {} / 安装 {}",
        lock.profile,
        lock.generated_at,
        lock.packages.len(),
        util::mib(lock.total_compressed_bytes),
        util::mib(lock.total_installed_bytes)
    );
    for pkg in &lock.packages {
        println!(
            "  {:<40} {:<14} {:>10}  {}",
            pkg.name,
            pkg.version,
            util::mib(pkg.compressed_bytes),
            pkg.license
        );
    }
}

// ---------------------------------------------------------------- fetch

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FetchReport {
    profile: String,
    generated_at: String,
    lock_generated_at: String,
    repository: String,
    package_count: usize,
    downloaded_from_network: u32,
    reused_from_cache: u32,
    extracted_files: u64,
    extracted_bytes: u64,
    links_materialized: u64,
    skipped_links: Vec<String>,
    skipped_top_level: Vec<String>,
    before_prune_bytes: u64,
    before_prune_files: u64,
    after_prune_bytes: u64,
    after_prune_files: u64,
    prune_removed_files: u64,
    prune_removed_bytes: u64,
    prune_per_pattern: BTreeMap<String, u64>,
}

fn cmd_fetch(cli: &Cli, timeout: Duration, no_prune: bool) -> Result<()> {
    let (manifest, lock) = ensure_lock(cli, timeout)?;
    let mirrors = effective_mirrors(&manifest, &cli.mirrors)?;
    let src = manifest.msys2();
    // lock 文件本身的哈希写进 files.json：lock 变了即使文件集合恰好相同也算新工具链。
    let lock_sha256 = util::sha256_file(&cli.lock_path())?;

    let cache_dir = cli.dest_path().join("cache");
    fs::create_dir_all(&cache_dir)
        .with_context(|| format!("创建目录失败: {}", cache_dir.display()))?;

    // 1. 下载（已存在且哈希一致则复用）。
    let total = lock.packages.len();
    let mut downloaded = 0u32;
    let mut reused = 0u32;
    for (idx, pkg) in lock.packages.iter().enumerate() {
        println!("[{}/{}] {} {}", idx + 1, total, pkg.name, pkg.version);
        let relative = format!("{}/{}", src.repo, pkg.filename);
        let dest = cache_dir.join(&pkg.filename);
        match http::download_file(
            &mirrors,
            &relative,
            &dest,
            &pkg.sha256,
            MAX_PACKAGE_BYTES,
            timeout,
        )? {
            http::FetchSource::Network => downloaded += 1,
            http::FetchSource::Cache => {
                reused += 1;
                println!("  缓存命中 {}", util::mib(pkg.compressed_bytes));
            }
        }
    }

    // 2. 解压（先清掉旧树，避免升级后残留文件）。
    let extract_root = cli
        .dest_path()
        .join(manifest.strip_prefix.trim_end_matches('/'));
    if extract_root.exists() {
        fs::remove_dir_all(&extract_root)
            .with_context(|| format!("清空旧工具链失败: {}", extract_root.display()))?;
    }
    let mut extracted_files = 0u64;
    let mut extracted_bytes = 0u64;
    let mut links_materialized = 0u64;
    let mut skipped_links = Vec::new();
    let mut skipped_top_level = Vec::new();
    for pkg in &lock.packages {
        let path = cache_dir.join(&pkg.filename);
        let stats = extract::extract_pkg_zst(&path, &manifest.strip_prefix, &extract_root)
            .with_context(|| format!("解压失败: {}", path.display()))?;
        println!(
            "  解压 {} 文件 / {}，链接复制 {} 项，跳过顶层元数据 {} 项，无法解析链接 {} 项",
            stats.files,
            util::mib(stats.bytes),
            stats.links_materialized,
            stats.skipped_top_level.len(),
            stats.skipped_links.len()
        );
        extracted_files += stats.files;
        extracted_bytes += stats.bytes;
        links_materialized += stats.links_materialized;
        skipped_links.extend(stats.skipped_links);
        skipped_top_level.extend(stats.skipped_top_level);
    }
    let (before_bytes, before_files) = util::dir_stats(&extract_root)?;

    // 3. 裁剪：manifest 规则 + 按 keepLibs 生成的 `lib/*.a` 白名单补齐规则。
    let mut patterns = manifest.prune.clone();
    patterns.extend(lib_prune_patterns(&extract_root, &manifest.keep_libs)?);
    let prune_stats = if no_prune {
        prune::PruneStats::default()
    } else {
        prune::prune_tree(&extract_root, &patterns)?
    };
    let (after_bytes, after_files) = util::dir_stats(&extract_root)?;
    println!(
        "裁剪前 {} / {} 文件 → 裁剪后 {} / {} 文件（删除 {} 个文件，{}）",
        util::mib(before_bytes),
        before_files,
        util::mib(after_bytes),
        after_files,
        prune_stats.removed_files,
        util::mib(prune_stats.removed_bytes)
    );
    // `lib/*.a` 白名单会生成几百条逐文件规则，控制台合并成一行；report.json 仍保留逐条记录。
    // p 是裁剪规则（glob 字符串），不是路径，所以按字符串后缀判断。
    #[allow(clippy::case_sensitive_file_extension_comparisons)]
    let is_lib_file_rule =
        |p: &String| p.starts_with("lib/") && p.ends_with(".a") && !p.contains('*');
    let lib_rule_hits: u64 = prune_stats
        .per_pattern
        .iter()
        .filter(|(p, _)| is_lib_file_rule(p))
        .map(|(_, c)| c)
        .sum();
    for (pattern, count) in &prune_stats.per_pattern {
        if is_lib_file_rule(pattern) {
            continue;
        }
        println!("  规则 {pattern:<50} 命中 {count}");
    }
    if lib_rule_hits > 0 {
        println!("  规则 lib/*.a（keepLibs 白名单之外）              命中 {lib_rule_hits}");
    }

    // 4. 报告与许可清单。
    let report = FetchReport {
        profile: lock.profile.clone(),
        generated_at: util::now_rfc3339(),
        lock_generated_at: lock.generated_at.clone(),
        repository: mirrors[0].clone(),
        package_count: lock.packages.len(),
        downloaded_from_network: downloaded,
        reused_from_cache: reused,
        extracted_files,
        extracted_bytes,
        links_materialized,
        skipped_links,
        skipped_top_level,
        before_prune_bytes: before_bytes,
        before_prune_files: before_files,
        after_prune_bytes: after_bytes,
        after_prune_files: after_files,
        prune_removed_files: prune_stats.removed_files,
        prune_removed_bytes: prune_stats.removed_bytes,
        prune_per_pattern: prune_stats.per_pattern,
    };
    util::write_atomic(
        &cli.dest_path().join("report.json"),
        serde_json::to_string_pretty(&report)?.as_bytes(),
    )?;
    write_licenses(&cli.dest_path(), &manifest, &lock)?;
    write_files(&cli.dest_path(), &extract_root, &lock, &lock_sha256)?;
    println!(
        "完成：{} 个包（新下载 {downloaded}，缓存 {reused}），工具链位于 {}",
        lock.packages.len(),
        extract_root.display()
    );
    Ok(())
}

/// 裁剪后给整棵树逐文件记大小与 SHA-256，写 `.toolchain/files.json`（安装自检 (b) 级的依据，
/// SRS INS-003）。`lock_sha256` 是 lock 文件本身的哈希，与应用版本、清单指纹一起构成校验缓存键。
fn write_files(
    dest: &Path,
    extract_root: &Path,
    lock: &ToolchainLock,
    lock_sha256: &str,
) -> Result<()> {
    let root_name = extract_root
        .file_name()
        .map_or_else(|| "ucrt64".to_string(), |n| n.to_string_lossy().to_string());
    let started = std::time::Instant::now();
    let manifest =
        files::FileManifest::build(extract_root, &root_name, &lock.profile, lock_sha256)?;
    manifest.write(dest)?;
    println!(
        "已写 {}：{} 个文件 / {}，指纹 {}（{} ms）",
        files::FILES_FILE,
        manifest.file_count,
        util::mib(manifest.total_bytes),
        manifest.fingerprint(),
        started.elapsed().as_millis()
    );
    Ok(())
}

/// 为 `lib/` 下不在白名单里的 `*.a` 生成精确裁剪规则。
fn lib_prune_patterns(extract_root: &Path, keep: &[String]) -> Result<Vec<String>> {
    let lib_dir = extract_root.join("lib");
    let mut patterns = Vec::new();
    let entries = match fs::read_dir(&lib_dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(patterns),
        Err(err) => {
            return Err(err).with_context(|| format!("读取目录失败: {}", lib_dir.display()));
        }
    };
    for entry in entries {
        let entry = entry.with_context(|| format!("读取目录项失败: {}", lib_dir.display()))?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if Path::new(&name).extension().is_some_and(|e| e == "a")
            && !keep.iter().any(|k| k == &name)
        {
            patterns.push(format!("lib/{name}"));
        }
    }
    Ok(patterns)
}

/// 从 lock 生成 `.toolchain/licenses.txt`：SPDX + 对应源码地址，供阶段 2 第三方许可页面复用。
fn write_licenses(dest: &Path, manifest: &ToolchainManifest, lock: &ToolchainLock) -> Result<()> {
    use std::fmt::Write as _;

    let mut out = String::new();
    out.push_str("Clearner 内置 C 工具链 — 第三方许可清单\n");
    writeln!(out, "profile: {}", lock.profile)?;
    writeln!(out, "生成时间: {}", util::now_rfc3339())?;
    out.push_str("说明: 哈希来自 MSYS2 仓库元数据；对应源码地址见各包条目。\n\n");
    for pkg in &lock.packages {
        let short = pkg
            .name
            .strip_prefix(&manifest.msys2().package_prefix)
            .unwrap_or(&pkg.name);
        let source = manifest
            .source_code
            .get(short)
            .or_else(|| manifest.source_code.get("_default"))
            .map_or("<未记录>", String::as_str);
        writeln!(
            out,
            "== {} {} ==\n许可 (SPDX): {}\n包文件: {}\nSHA-256: {}\n对应源码: {}\n\n",
            pkg.name,
            pkg.version,
            pkg.license,
            pkg.url.as_deref().unwrap_or(""),
            pkg.sha256,
            source
        )?;
    }
    util::write_atomic(&dest.join("licenses.txt"), out.as_bytes())
}

// ---------------------------------------------------------------- verify

/// 控制台每组最多打印的失败明细条数。
const VERIFY_PRINT_LIMIT: usize = 50;

/// 读 `--dest/files.json`，逐文件核对大小与 SHA-256；返回进程退出码（0 通过，1 不符）。
/// 清单缺失 / 损坏由 `FileManifest::load` 报操作错误（anyhow 退出码 1，与其它子命令一致）。
fn cmd_verify(cli: &Cli) -> Result<i32> {
    let started = std::time::Instant::now();
    let manifest = files::FileManifest::load(&cli.dest_path())?;
    let report = manifest.verify(&cli.dest_path(), &mut |_, _| {});
    let elapsed = started.elapsed().as_millis();
    if report.is_ok() {
        println!(
            "校验通过：{} 个文件 / {}，指纹 {}（{elapsed} ms）",
            report.checked,
            util::mib(manifest.total_bytes),
            manifest.fingerprint()
        );
    } else {
        println!(
            "校验失败：{} 个文件 / {}，指纹 {}（{elapsed} ms）",
            manifest.file_count,
            util::mib(manifest.total_bytes),
            manifest.fingerprint()
        );
        print!("{}", files::format_report(&report, VERIFY_PRINT_LIMIT));
        eprintln!(
            "工具链目录：{}",
            cli.dest_path().join(&manifest.root).display()
        );
    }
    if !report.extra.is_empty() {
        let shown: Vec<String> = report.extra.iter().take(10).cloned().collect();
        println!(
            "清单外文件 {} 个（忽略）：{}",
            report.extra.len(),
            shown.join(", ")
        );
    }
    Ok(i32::from(!report.is_ok()))
}

// ---------------------------------------------------------------- probe

fn cmd_probe(cli: &Cli) -> Result<()> {
    let manifest = load_manifest(cli)?;
    let report = probe::run_probe(&cli.dest_path(), &manifest.layout)?;
    println!("gcc: {}", report.gcc_path.display());
    println!("版本: {}", report.gcc_version);
    println!("临时目录: {}", report.temp_dir);
    if let Some(reason) = &report.skipped_non_ascii_tmp {
        println!("编译期 TEMP/TMP: {}", report.compile_tmp_dir);
        println!("跳过（非 ASCII TEMP 未验证，跳过不等于验证通过）: {reason}");
    }
    println!("编译耗时: {} ms", report.compile_ms);
    println!("运行耗时: {} ms", report.run_ms);
    println!("stdout: {:?}", report.stdout);
    if !report.stderr.is_empty() {
        println!("stderr: {:?}", report.stderr);
    }
    println!(
        "DLL 导入 ({}): {:?}",
        report.dll_imports.len(),
        report.dll_imports
    );
    Ok(())
}
