//! `content-lint` 命令行入口：校验内容包并以文本或 JSON 输出报告（架构 §13.2）。
//!
//! ```text
//! content-lint [--profile coverage|release] [--content <目录>] [--schemas <目录>]
//!              [--toolchain <ucrt64 目录>] [--skip regression] [--json]
//! ```
//!
//! 退出码：`0` 全部检查通过；`1` 存在内容问题；`2` 操作错误（目录 / Schema / 工具链）。
//! Linux CI 没有工具链时加 `--skip regression`，报告里 ⑨ 标为 SKIP 而不是 PASS。

// clap 的 `--help` 文本不是 Markdown，字段注释里不加反引号。
#![allow(clippy::doc_markdown)]

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, ValueEnum};
use content_lint::{Options, Profile, report};
use serde::Serialize;

/// 退出码：存在内容问题。
const EXIT_CONTENT_ISSUES: u8 = 1;
/// 退出码：操作错误（目录不存在、Schema 编译失败、工具链不可用）。
const EXIT_OPERATIONAL: u8 = 2;

#[derive(Parser)]
#[command(
    name = "content-lint",
    version,
    about = "内容包校验工具：coverage（每次构建）/ release（发布前）（架构 §13.2）"
)]
struct Cli {
    /// 校验 profile（release = coverage 全部检查 + 绝对数量，ADR-018）
    #[arg(long, value_enum, default_value = "coverage")]
    profile: ProfileArg,

    /// 内容包目录（默认：仓库根/content）
    #[arg(long)]
    content: Option<PathBuf>,

    /// JSON Schema 目录（默认：仓库根/schemas）
    #[arg(long)]
    schemas: Option<PathBuf>,

    /// ucrt64 工具链目录（默认：CLEARNER_TOOLCHAIN_DIR，否则从当前目录向上找 .toolchain/ucrt64）
    #[arg(long)]
    toolchain: Option<PathBuf>,

    /// 跳过某一段检查；目前只有 regression（Linux CI 无工具链时用，报告中标为 SKIP）
    #[arg(long = "skip", value_name = "WHAT", value_enum, default_value = "none")]
    skip: SkipArg,

    /// 以 JSON 输出完整报告（含每条问题的路径与原因）
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, ValueEnum)]
enum ProfileArg {
    Coverage,
    Release,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, ValueEnum)]
enum SkipArg {
    None,
    Regression,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let options = Options {
        profile: match cli.profile {
            ProfileArg::Coverage => Profile::Coverage,
            ProfileArg::Release => Profile::Release,
        },
        content_dir: cli
            .content
            .unwrap_or_else(|| Options::default().content_dir),
        schemas_dir: cli
            .schemas
            .unwrap_or_else(|| Options::default().schemas_dir),
        toolchain_dir: cli.toolchain,
        skip_regression: cli.skip == SkipArg::Regression,
    };

    match content_lint::run(&options) {
        Ok(report) => {
            if cli.json {
                println!("{}", dump(&report));
            } else {
                print!("{}", report::text(&report));
            }
            if report.passed() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(EXIT_CONTENT_ISSUES)
            }
        }
        Err(err) => {
            eprintln!("content-lint：{err}");
            ExitCode::from(EXIT_OPERATIONAL)
        }
    }
}

fn dump<T: Serialize>(value: &T) -> String {
    serde_json::to_string_pretty(value).expect("Report 可序列化")
}

#[cfg(test)]
mod tests {
    use super::{Cli, ProfileArg, SkipArg};
    use clap::Parser;

    #[test]
    fn defaults_are_coverage_profile_and_no_skip() {
        let cli = Cli::try_parse_from(["content-lint"]).expect("无参数应可解析");
        assert_eq!(cli.profile, ProfileArg::Coverage);
        assert_eq!(cli.skip, SkipArg::None);
        assert!(!cli.json);
        assert!(cli.content.is_none() && cli.schemas.is_none() && cli.toolchain.is_none());
    }

    #[test]
    fn accepts_release_profile_and_skip_regression() {
        let cli = Cli::try_parse_from([
            "content-lint",
            "--profile",
            "release",
            "--skip",
            "regression",
            "--json",
            "--content",
            "c",
        ])
        .expect("release + 跳过回归应可解析");
        assert_eq!(cli.profile, ProfileArg::Release);
        assert_eq!(cli.skip, SkipArg::Regression);
        assert!(cli.json);
        assert_eq!(cli.content.as_deref(), Some(std::path::Path::new("c")));
    }

    #[test]
    fn rejects_unknown_skip_value() {
        assert!(
            Cli::try_parse_from(["content-lint", "--skip", "encoding"]).is_err(),
            "--skip 只接受 regression（其余检查没有跳过理由）"
        );
    }
}
