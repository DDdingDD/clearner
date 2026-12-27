//! 夹具矩阵集成测试：对 `tests/fixtures` 全部夹具跑一遍与 `judge-cli selftest` 相同的核对。
//!
//! 这样 `cargo test --workspace`（含 CI）就覆盖了真实工具链下的端到端行为。没有工具链
//! （`.toolchain/ucrt64` 不存在且未设 `CLEARNER_TOOLCHAIN_DIR`）或在非 Windows 平台上直接跳过，
//! 输出提示而不是失败 —— 阶段 0 的 Linux 侧只验证 `judge-core` 可移植（架构 §18.2）。

use std::fmt::Write as _;

use anyhow::Context as _;
use judge_cli::fixtures;
use judge_cli::toolchain;

#[tokio::test(flavor = "current_thread")]
async fn all_fixtures_match_expectations() -> anyhow::Result<()> {
    if !cfg!(windows) {
        eprintln!("跳过：判题执行器只有 Windows 实现（架构 §18.2）");
        return Ok(());
    }
    let cwd = std::env::current_dir()?;
    let repo_root =
        toolchain::find_repo_root(&cwd).context("找不到仓库根（Cargo.toml + crates/）")?;
    let toolchain_dir = match toolchain::locate(None, &repo_root) {
        Ok(dir) => dir,
        Err(err) => {
            eprintln!("跳过：{err}");
            return Ok(());
        }
    };
    let fixtures_dir = repo_root.join("tests").join("fixtures");
    let all = fixtures::load_all(&fixtures_dir)?;
    assert!(!all.is_empty(), "{} 下没有夹具", fixtures_dir.display());

    let scratch = tempfile::tempdir()?;
    let mut runs = Vec::new();
    for fixture in &all {
        for memory_limit in fixtures::memory_variants(fixture, false) {
            let service = toolchain::build_service(
                &toolchain_dir,
                &fixture.flags,
                scratch.path(),
                memory_limit,
            )?;
            runs.push(fixtures::run_fixture(fixture, memory_limit, &service, scratch.path()).await);
        }
    }

    let mut failed = String::new();
    for run in &runs {
        for problem in &run.problems {
            let _ = writeln!(failed, "[不符] {} / {}：{problem}", run.name, run.variant);
        }
    }
    assert!(
        failed.is_empty(),
        "共 {} 项，其中不符：\n{failed}",
        runs.len()
    );
    Ok(())
}
