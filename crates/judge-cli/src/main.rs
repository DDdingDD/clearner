//! `judge-cli`：阶段 0(a) 判题命令行样机的入口（SRS 14.1；架构 §19）。
//!
//! ```text
//! judge-cli run     --toolchain <ucrt64 目录> --source main.c --cases cases.json [--mode run|submit] [--events]
//! judge-cli selftest [--toolchain <目录>] [--fixtures <目录>] [--filter <前缀>] [--json]
//! judge-cli probe   --toolchain <目录> [--cold-dir <临时目录>]
//! ```
//!
//! 退出码：`0` 得到报告（任何判题状态）/ 自测与探针通过；`1` 报告为 `SYSTEM_ERROR`；
//! `2` 操作错误（进入判题前返回，`OperationError` JSON 打到 stdout）；`3` 自测有夹具不符期望。
//!
//! 与桌面端的约定一致：判题源码只来自 `--source` 文件的字节，工具链只认绝对路径，
//! 学生进程环境从零构造（ADR-017）。

// clap 的 `--help` 文本不是 Markdown，字段注释里不加反引号。
#![allow(clippy::doc_markdown)]

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use judge_cli::fixtures::{self, FixtureRun};
use judge_cli::{probe, run as run_cmd, toolchain};
use judge_core::TaskStatus;
use serde::Serialize;

/// 退出码：报告为 `SYSTEM_ERROR`。
const EXIT_SYSTEM_ERROR: u8 = 1;
/// 退出码：操作错误（进入判题前返回）。
const EXIT_OPERATION_ERROR: u8 = 2;
/// 退出码：自测有夹具不符期望。
const EXIT_SELFTEST_FAILED: u8 = 3;

#[derive(Parser)]
#[command(
    name = "judge-cli",
    version,
    about = "阶段 0 判题命令行样机：run / selftest / probe（SRS 14.1）"
)]
struct Cli {
    /// 输出 tracing 日志（等价于 CLEARNER_TRACE=1）
    #[arg(short, long, global = true)]
    verbose: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 判一次：源码 + 用例 → JudgeReport JSON（stdout）
    Run(RunArgs),
    /// 跑 tests/fixtures 全矩阵并核对期望，输出表格
    Selftest(SelftestArgs),
    /// TBD 探针（格式符 / DLL 依赖 / 诊断语言 / 路径 / 编译耗时 / 内存上限），输出 Markdown
    Probe(ProbeArgs),
}

#[derive(Args)]
struct RunArgs {
    /// ucrt64 工具链目录（默认：CLEARNER_TOOLCHAIN_DIR，否则从当前目录向上找 .toolchain/ucrt64）
    #[arg(long)]
    toolchain: Option<PathBuf>,

    /// 学生源码文件（C）
    #[arg(long)]
    source: PathBuf,

    /// 用例 JSON 文件（见 judge_cli::run 的文档）
    #[arg(long)]
    cases: PathBuf,

    /// 运行模式；不写则取 cases.json 的 mode，再默认 SUBMIT
    #[arg(long, value_enum)]
    mode: Option<ModeArg>,

    /// 资源上限 JSON 文件（覆盖 cases.json 的 limits）
    #[arg(long)]
    limits: Option<PathBuf>,

    /// 替换默认编译参数，可重复（如 --flag -std=gnu17）
    #[arg(
        long = "flag",
        value_name = "FLAG",
        allow_hyphen_values = true,
        num_args = 1
    )]
    flags: Vec<String>,

    /// 把判题事件（JSON 行）打到 stderr
    #[arg(long)]
    events: bool,

    /// 美化 JSON 输出
    #[arg(long)]
    pretty: bool,

    /// 关闭 Job 内存上限（TBD-03 对照）
    #[arg(long)]
    no_memory_limit: bool,
}

#[derive(Copy, Clone, PartialEq, Eq, ValueEnum)]
enum ModeArg {
    Run,
    Submit,
}

#[derive(Args)]
struct SelftestArgs {
    /// ucrt64 工具链目录（默认同 run）
    #[arg(long)]
    toolchain: Option<PathBuf>,

    /// 夹具根目录（默认：仓库根/tests/fixtures）
    #[arg(long)]
    fixtures: Option<PathBuf>,

    /// 只跑名字以此开头的夹具
    #[arg(long)]
    filter: Option<String>,

    /// 以 JSON 输出每次运行（含完整 JudgeReport）
    #[arg(long)]
    json: bool,

    /// 关闭 Job 内存上限；带 memoryLimit 的夹具改按 expectWithoutMemoryLimit 核对
    #[arg(long)]
    no_memory_limit: bool,
}

#[derive(Args)]
struct ProbeArgs {
    /// ucrt64 工具链目录（默认同 run）
    #[arg(long)]
    toolchain: Option<PathBuf>,

    /// 把工具链复制到该目录后量「首次编译」（TBD-16：杀软首扫）
    #[arg(long)]
    cold_dir: Option<PathBuf>,

    /// 热编译次数
    #[arg(long, default_value_t = 5)]
    warm_runs: usize,

    /// Markdown 报告写入文件（默认 stdout）
    #[arg(long)]
    out: Option<PathBuf>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    init_tracing(cli.verbose);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("创建 tokio 运行时失败");
    match runtime.block_on(dispatch(cli.command)) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("错误：{err:#}");
            ExitCode::from(EXIT_OPERATION_ERROR)
        }
    }
}

async fn dispatch(command: Command) -> anyhow::Result<ExitCode> {
    match command {
        Command::Run(args) => run(&args).await,
        Command::Selftest(args) => selftest(&args).await,
        Command::Probe(args) => probe_cmd(&args).await,
    }
}

// ------------------------------------------------------------------ run

async fn run(args: &RunArgs) -> anyhow::Result<ExitCode> {
    let cwd = std::env::current_dir()?;
    let toolchain_dir = toolchain::locate(args.toolchain.as_deref(), &cwd)?;
    run_cmd::ensure_files(&args.source, &args.cases)?;
    let cases = run_cmd::load_cases(&args.cases)?;
    let mode = args.mode.map(|m| match m {
        ModeArg::Run => judge_core::JudgeMode::Run,
        ModeArg::Submit => judge_core::JudgeMode::Submit,
    });
    let request = run_cmd::build_request(&args.source, &cases, mode, args.limits.as_deref())?;

    let scratch = tempfile::tempdir()?;
    let service = toolchain::build_service(
        &toolchain_dir,
        &args.flags,
        scratch.path(),
        !args.no_memory_limit,
    )?;
    let outcome = run_cmd::judge(&service, &request).await;

    if args.events {
        for event in &outcome.events {
            eprintln!("{}", serde_json::to_string(event)?);
        }
    }
    if let Some(error) = &outcome.error {
        println!("{}", dump(error, args.pretty));
        return Ok(ExitCode::from(EXIT_OPERATION_ERROR));
    }
    let report = outcome
        .report
        .expect("run(): 没有 OperationError 时必有 JudgeReport");
    println!("{}", dump(&report, args.pretty));
    Ok(if report.status == TaskStatus::SystemError {
        ExitCode::from(EXIT_SYSTEM_ERROR)
    } else {
        ExitCode::SUCCESS
    })
}

fn dump<T: Serialize>(value: &T, pretty: bool) -> String {
    if pretty {
        serde_json::to_string_pretty(value)
    } else {
        serde_json::to_string(value)
    }
    .expect("JudgeReport / OperationError 可序列化")
}

// ------------------------------------------------------------------ selftest

async fn selftest(args: &SelftestArgs) -> anyhow::Result<ExitCode> {
    let cwd = std::env::current_dir()?;
    let toolchain_dir = toolchain::locate(args.toolchain.as_deref(), &cwd)?;
    let fixtures_root = match &args.fixtures {
        Some(dir) => dir.clone(),
        None => toolchain::find_repo_root(&cwd)
            .with_context(|| {
                format!(
                    "未指定 --fixtures，且从 {} 向上找不到仓库根（Cargo.toml + crates/）",
                    cwd.display()
                )
            })?
            .join("tests")
            .join("fixtures"),
    };
    let mut fixtures = fixtures::load_all(&fixtures_root)?;
    if let Some(prefix) = &args.filter {
        fixtures.retain(|f| f.name.starts_with(prefix));
    }
    if fixtures.is_empty() {
        bail!("{} 下没有匹配的夹具", fixtures_root.display());
    }

    let scratch = tempfile::tempdir()?;
    let mut runs: Vec<FixtureRun> = Vec::new();
    for fixture in &fixtures {
        for memory_limit in fixtures::memory_variants(fixture, args.no_memory_limit) {
            let service = toolchain::build_service(
                &toolchain_dir,
                &fixture.flags,
                scratch.path(),
                memory_limit,
            )?;
            let run = fixtures::run_fixture(fixture, memory_limit, &service, scratch.path()).await;
            if !run.passed() && !args.json {
                eprintln!("[不符] {} / {}", run.name, run.variant);
            }
            runs.push(run);
        }
    }

    if args.json {
        println!("{}", serde_json::to_string_pretty(&runs)?);
    } else {
        print!("{}", fixtures::format_table(&runs));
    }
    let failed = runs.iter().filter(|r| !r.passed()).count();
    Ok(if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(EXIT_SELFTEST_FAILED)
    })
}

// ------------------------------------------------------------------ probe

async fn probe_cmd(args: &ProbeArgs) -> anyhow::Result<ExitCode> {
    let cwd = std::env::current_dir()?;
    let toolchain_dir = toolchain::locate(args.toolchain.as_deref(), &cwd)?;
    let options = probe::ProbeOptions {
        toolchain_dir,
        cold_dir: args.cold_dir.as_deref().map(toolchain::plain_path),
        warm_runs: args.warm_runs,
    };
    let sections = probe::run_all(&options).await?;
    let mut markdown = String::from("# 阶段 0 TBD 探针报告\n\n");
    for section in &sections {
        markdown.push_str(&section.markdown());
    }
    match &args.out {
        Some(path) => {
            std::fs::write(path, markdown).with_context(|| format!("写入 {}", path.display()))?;
        }
        None => print!("{markdown}"),
    }
    Ok(ExitCode::SUCCESS)
}

// ------------------------------------------------------------------ 其它

/// `CLEARNER_TRACE=1` 或 `--verbose` 时输出 tracing 日志到 stderr。
fn init_tracing(verbose: bool) {
    if !verbose && std::env::var_os("CLEARNER_TRACE").is_none() {
        return;
    }
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                tracing_subscriber::EnvFilter::new("judge_core=debug,judge_windows=debug")
            }),
        )
        .with_writer(std::io::stderr)
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::{Cli, Command};
    use clap::Parser;

    #[test]
    fn run_flags_accept_hyphen_values_and_preserve_order() {
        let cli = Cli::try_parse_from([
            "judge-cli",
            "run",
            "--source",
            "main.c",
            "--cases",
            "cases.json",
            "--flag",
            "-std=gnu17",
            "--flag",
            "-O0",
            "--pretty",
        ])
        .expect("以连字符开头的编译参数应能自然解析");

        let Command::Run(args) = cli.command else {
            panic!("应解析为 run 子命令");
        };
        assert_eq!(args.flags, ["-std=gnu17", "-O0"]);
        assert!(args.pretty);
    }
}
