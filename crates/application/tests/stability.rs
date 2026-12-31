//! 阶段 2(c) 稳定性测试（SRS NFR-REL-003 / E10）：≥ 100 次正确 / 错误 / 超时混合提交，
//! 断言没有持续的进程、临时目录或内存增长，主应用（`AppServices`）全程不重启。
//!
//! 默认 `#[ignore]`（要真实 GCC，本机约 1.5 分钟），显式运行：
//!
//! ```powershell
//! cargo test --locked -p application --test stability -- --ignored --nocapture
//! ```
//!
//! 迭代数由 `CLEARNER_STABILITY_ITERATIONS` 控制（默认 100，按 10 个场景一轮取整）；
//! 不足 100 次时末尾打印「跳过不等于验证通过」。缺工具链时打印跳过原因并直接返回。
#![cfg(windows)]

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use application::shutdown::{abort_shutdown, begin_shutdown};
use application::{
    AppServices, StartJudgeRequest, UserContext, bootstrap, check_toolchain, load_content,
    repo_content_dir, switch_user, tokio_spawner,
};
use common::real_toolchain_dir;
use judge_core::OperationErrorCode;
use judge_core::protocol::{JudgeMode, JudgeReport, TaskStatus};
use judge_core::service::EventCollector;
use judge_windows::process::{own_working_set_bytes, running_images_under};
use storage::SUBMISSIONS_KEEP;

/// 全部场景都打这一题：1 个公开用例 + 5 个隐藏用例，输入为空、编译运行最快。
const PROBLEM: &str = "hello-clearner";
const ITERATIONS_ENV: &str = "CLEARNER_STABILITY_ITERATIONS";
/// 复核阈值（与 D32 同思路：先实测基线，再定阈值；实测见 phase-2-report §11）。
/// 第 30 次提交（热身结束）到末次的工作集总增长上限。
const MAX_TOTAL_GROWTH_BYTES: u64 = 32 * 1024 * 1024;
/// 后半段工作集斜率上限（字节 / 轮，一轮 = 10 次提交）。
const MAX_SLOPE_BYTES_PER_ROUND: f64 = 1024.0 * 1024.0;

const CE_SOURCE: &str = "int main(void) { return 0;\n";
const LOOP_SOURCE: &str = "int main(void) {\n    for (;;) { }\n}\n";
const CRASH_SOURCE: &str = "int main(void) {\n    *(volatile int *)0 = 0;\n    return 0;\n}\n";
const OLE_SOURCE: &str = "#include <stdio.h>\nint main(void) {\n    for (;;) {\n        printf(\"0123456789abcdef\\n\");\n    }\n}\n";
/// 与 `judge-windows/tests/spike.rs` 的 `MEMORY_HOG` 同款：持续申请并触碰内存，直到 Job 判 MLE。
const MEMORY_HOG: &str = r#"#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int main(void) {
    for (int i = 0;; i++) {
        unsigned char *p = malloc(1u << 20);
        if (!p) { printf("failed at %d\n", i); fflush(stdout); for (;;) { } }
        memset(p, 1, 1u << 20);
    }
}
"#;
/// 派生 3 个「后台子进程」后自己正常 AC：子进程直接以自身镜像启动（不复制 exe——
/// 首次运行时杀毒软件逐个扫描新复制的 exe 曾把父进程拖过 2 s 用例限时，状态时而过 `PublicPassed`
/// 时而过 `Tle`），`bInheritHandles = FALSE`，所以子进程不持有判题管道。判题只等主进程退出 +
/// 管道 EOF，不等整棵树：主进程退出即用例通过，仍在空转的 3 个子进程由 Job 的
/// `KILL_ON_JOB_CLOSE` 在句柄关闭时回收（NFR-REL-002 / JDG-011）。之后断言进程扫描为空、
/// 任务目录能删除（子进程还运行时 `main.exe` 被映像锁定，目录删不掉）。
const SPAWN_SOURCE: &str = r#"#include <stdio.h>
#include <windows.h>

int main(int argc, char **argv) {
    (void)argv;
    if (argc > 1) {
        for (;;) { Sleep(1000); }
    }
    char self[MAX_PATH];
    if (GetModuleFileNameA(NULL, self, MAX_PATH) == 0) { return 2; }
    for (int i = 0; i < 3; i++) {
        char command[MAX_PATH + 16];
        snprintf(command, sizeof command, "\"%s\" child", self);
        STARTUPINFOA si;
        ZeroMemory(&si, sizeof si);
        si.cb = sizeof si;
        PROCESS_INFORMATION pi;
        if (!CreateProcessA(NULL, command, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) { return 3; }
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
    }
    printf("Hello, Clearner!\n");
    return 0;
}
"#;

/// 场景结束方式：普通跑完 / 在途任务被取消（偶数轮直接取消、奇数轮走关闭握手）。
#[derive(Clone, Copy)]
enum Kind {
    Normal,
    Cancel,
}

struct Scenario {
    name: &'static str,
    mode: JudgeMode,
    source: String,
    expect: TaskStatus,
    kind: Kind,
}

fn scenarios(services: &AppServices) -> Vec<Scenario> {
    let problem = services.content.problem(PROBLEM).expect("内容包应有此题");
    let solution = services
        .content
        .problem_solution(PROBLEM)
        .expect("内容包应有参考解答");
    let normal = |name, mode, source, expect| Scenario {
        name,
        mode,
        source,
        expect,
        kind: Kind::Normal,
    };
    vec![
        normal(
            "正确 SUBMIT",
            JudgeMode::Submit,
            solution.clone(),
            TaskStatus::Ac,
        ),
        normal(
            "正确 RUN",
            JudgeMode::Run,
            solution,
            TaskStatus::PublicPassed,
        ),
        normal(
            "错误答案",
            JudgeMode::Submit,
            problem.template.clone(),
            TaskStatus::Wa,
        ),
        normal(
            "编译错误",
            JudgeMode::Submit,
            CE_SOURCE.to_string(),
            TaskStatus::Ce,
        ),
        normal(
            "超时",
            JudgeMode::Submit,
            LOOP_SOURCE.to_string(),
            TaskStatus::Tle,
        ),
        normal(
            "内存超限",
            JudgeMode::Submit,
            MEMORY_HOG.to_string(),
            TaskStatus::Mle,
        ),
        normal(
            "运行时错误",
            JudgeMode::Submit,
            CRASH_SOURCE.to_string(),
            TaskStatus::Re,
        ),
        normal(
            "输出超限",
            JudgeMode::Submit,
            OLE_SOURCE.to_string(),
            TaskStatus::Ole,
        ),
        normal(
            "派生子进程（Job 回收）",
            JudgeMode::Run,
            SPAWN_SOURCE.to_string(),
            TaskStatus::PublicPassed,
        ),
        Scenario {
            name: "取消 / 关闭握手",
            mode: JudgeMode::Run,
            source: LOOP_SOURCE.to_string(),
            expect: TaskStatus::Cancelled,
            kind: Kind::Cancel, // 每轮按奇偶在 Cancel / Shutdown 间交替
        },
    ]
}

fn repo_content() -> Arc<content::ContentPack> {
    Arc::new(load_content(&repo_content_dir()).expect("仓库内容包应能加载"))
}

fn ctx(services: &AppServices, user_id: &str) -> UserContext {
    UserContext {
        user_id: user_id.to_string(),
        session_id: services.session_id(),
    }
}

async fn wait_idle(services: &AppServices, user_id: &str) -> JudgeReport {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let current = services
            .judges
            .current(&ctx(services, user_id))
            .await
            .expect("current 应成功");
        if current.task.is_none() {
            return current.last_report.expect("空闲时应保留上一份报告");
        }
        assert!(Instant::now() < deadline, "等待判题结束超时（60 s）");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// 「没有持续的进程与临时目录」：任务目录已删除、工具链与任务根下没有任何进程镜像。
/// 进程退出略晚于报告落库是允许的，所以轮询最多 2 s 再断言。
fn assert_no_leftovers(services: &AppServices, toolchain_dir: &Path, what: &str) {
    let tmp = services.root.join("tmp");
    let roots = [toolchain_dir.to_path_buf(), tmp.clone()];
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let running = running_images_under(&roots);
        if running.is_empty() {
            break;
        }
        assert!(Instant::now() < deadline, "{what}：残留进程 {running:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
    if let Ok(entries) = std::fs::read_dir(&tmp) {
        for user in entries.filter_map(Result::ok) {
            let leftovers: Vec<_> = std::fs::read_dir(user.path())
                .map(|e| e.filter_map(Result::ok).collect::<Vec<_>>())
                .unwrap_or_default();
            assert!(leftovers.is_empty(), "{what}：任务目录未清理 {leftovers:?}");
        }
    }
}

/// 字节 → MiB（报表展示用，精度损失无所谓）。
#[allow(clippy::cast_precision_loss)]
fn mib(bytes: u64) -> f64 {
    bytes as f64 / 1_048_576.0
}

/// 最小二乘斜率（字节 / 个采样点）。
#[allow(clippy::cast_precision_loss)]
fn slope(samples: &[u64]) -> f64 {
    let n = samples.len() as f64;
    if samples.len() < 2 {
        return 0.0;
    }
    let mean_x = (n - 1.0) / 2.0;
    let mean_y = samples.iter().sum::<u64>() as f64 / n;
    let mut numerator = 0.0;
    let mut denominator = 0.0;
    for (index, y) in samples.iter().enumerate() {
        let dx = index as f64 - mean_x;
        numerator += dx * (*y as f64 - mean_y);
        denominator += dx * dx;
    }
    if denominator == 0.0 {
        0.0
    } else {
        numerator / denominator
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "稳定性长跑：真实 GCC + 100 次混合提交，见 phase-2-report §11"]
#[allow(clippy::too_many_lines)] // 10 个场景 × 启动 / 取消 / 关闭三条路径 + 收尾报表，拆开反而难读
async fn mixed_submissions_leave_no_processes_dirs_or_memory_growth() {
    // 排障：CLEARNER_TRACE=1 时按 RUST_LOG 把 tracing 写到 stderr（--nocapture 可见）。
    if std::env::var_os("CLEARNER_TRACE").is_some() {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
            .try_init();
    }
    let Some(toolchain_dir) = real_toolchain_dir() else {
        eprintln!(
            "跳过：未找到 .toolchain/ucrt64 且未设置 CLEARNER_TOOLCHAIN_DIR（跳过不等于通过）"
        );
        return;
    };
    let iterations: usize = std::env::var(ITERATIONS_ENV)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100);
    let rounds = (iterations / 10).max(1);
    let temp = tempfile::tempdir().expect("临时数据目录");
    let services = Arc::new(
        bootstrap(temp.path().to_path_buf(), repo_content(), tokio_spawner())
            .await
            .expect("bootstrap 应成功"),
    );
    let mut users = Vec::new();
    for index in 0..3 {
        let user = services
            .users
            .create(&format!("稳定性用户{index}"))
            .await
            .expect("建档应成功");
        users.push(user.user_id);
    }
    // 真实三段自检到 Ready，之后 start 才放行（INS-003）；全程只此一次。
    let status = check_toolchain(&services, "stability").await;
    assert_eq!(
        status.state,
        application::ToolchainState::Checking,
        "{}",
        status.summary
    );
    let status = application::verify_toolchain(&services, "stability", &|_| {}).await;
    assert_eq!(
        status.state,
        application::ToolchainState::Ready,
        "{}",
        status.summary
    );

    let scenarios = scenarios(&services);
    // (generation, revision)：If-Match 语义，只用 start 返回的 CodeRow 推进，不自己 +1。
    let mut versions: BTreeMap<String, (i64, i64)> =
        users.iter().map(|u| (u.clone(), (1, 0))).collect();
    let mut submissions: BTreeMap<String, usize> = users.iter().map(|u| (u.clone(), 0)).collect();
    let mut by_status: BTreeMap<String, usize> = BTreeMap::new();
    // 只有真的跑到过「正确 SUBMIT」场景的用户才应有完成事实（短试跑时并非人人都轮到）。
    let mut ac_users: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut durations_ms: Vec<u128> = Vec::new();
    let mut memory_samples: Vec<u64> = Vec::new();
    let mut max_cancel_ms = 0;
    let mut max_shutdown_ms = 0;
    let total = rounds * 10;
    let suite_started = Instant::now();

    for round in 0..rounds {
        let round_started = Instant::now();
        for (index, scenario) in scenarios.iter().enumerate() {
            let user_id = users[(round * 10 + index) % users.len()].clone();
            let what = format!(
                "第 {round} 轮场景 {}（{}，用户 {user_id}）",
                index + 1,
                scenario.name
            );
            let (generation, revision) = versions[&user_id];
            let collector = EventCollector::new();
            let request = StartJudgeRequest {
                problem_id: PROBLEM.to_string(),
                mode: scenario.mode,
                source: scenario.source.clone(),
                generation,
                revision,
            };
            let started = Instant::now();
            let started_result = services
                .judges
                .start(
                    &ctx(&services, &user_id),
                    request,
                    Arc::new(collector.clone()),
                )
                .await
                .unwrap_or_else(|err| panic!("{what}：启动判题失败 {err:?}"));
            let code = started_result.code;
            let previous_revision = versions[&user_id].1;
            assert_eq!(
                code.revision,
                previous_revision + 1,
                "{what}：revision 应恰好 +1"
            );
            versions.insert(user_id.clone(), (code.generation, code.revision));

            match scenario.kind {
                Kind::Normal => {
                    // 第 3 / 7 轮：判题进行中切换用户必须被拒，且旧上下文照常可用。
                    if index == 4 && (round == 2 || round == 6) {
                        let target = users[(round + 1) % users.len()].clone();
                        let err =
                            switch_user(&services, &ctx(&services, &user_id), &target, "stability")
                                .await
                                .expect_err("判题进行中切换用户应被拒");
                        assert_eq!(
                            err.code,
                            OperationErrorCode::UserSwitchBlocked,
                            "{what}：{err:?}"
                        );
                    }
                    let report = wait_idle(&services, &user_id).await;
                    assert_eq!(report.status, scenario.expect, "{what}：{report:?}");
                    assert!(report.persisted, "{what}：摘要应已落库");
                    let events = collector.clone().into_events();
                    let sequences: Vec<u64> = events
                        .iter()
                        .map(judge_core::JudgeEvent::sequence)
                        .collect();
                    assert!(
                        sequences.windows(2).all(|w| w[0] < w[1]),
                        "{what}：事件序号应严格递增"
                    );
                }
                Kind::Cancel if round % 2 == 0 => {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    let cancel_started = Instant::now();
                    services
                        .judges
                        .cancel(&ctx(&services, &user_id), &started_result.task_id)
                        .await
                        .expect("取消应被接受");
                    let report = wait_idle(&services, &user_id).await;
                    let elapsed = cancel_started.elapsed().as_millis();
                    max_cancel_ms = max_cancel_ms.max(elapsed);
                    assert_eq!(report.status, TaskStatus::Cancelled, "{what}：{report:?}");
                    assert!(elapsed <= 3000, "{what}：取消耗时 {elapsed} ms 超过 3 s");
                }
                Kind::Cancel => {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    let close_started = Instant::now();
                    let report = begin_shutdown(&services).await;
                    let elapsed = close_started.elapsed().as_millis();
                    max_shutdown_ms = max_shutdown_ms.max(elapsed);
                    eprintln!(
                        "{what}：关闭握手 {elapsed} ms，timed_out={}",
                        report.timed_out
                    );
                    assert_eq!(
                        report.cancelled_task_id.as_deref(),
                        Some(started_result.task_id.as_str()),
                        "{what}：应取消在途任务"
                    );
                    assert!(!report.timed_out, "{what}：清理不应超时");
                    assert!(
                        elapsed <= 8000,
                        "{what}：关闭耗时 {elapsed} ms 超过 8 s（NFR-REL-008）"
                    );
                    abort_shutdown(&services);
                    let current = services
                        .judges
                        .current(&ctx(&services, &user_id))
                        .await
                        .expect("关闭握手后 current 应成功");
                    assert_eq!(
                        current.last_report.map(|r| r.status),
                        Some(TaskStatus::Cancelled),
                        "{what}：在途任务应以 CANCELLED 结束"
                    );
                }
            }
            durations_ms.push(started.elapsed().as_millis());
            *by_status
                .entry(format!("{:?}", scenario.expect))
                .or_default() += 1;
            if scenario.mode == JudgeMode::Submit && scenario.expect == TaskStatus::Ac {
                ac_users.insert(user_id.clone());
            }
            *submissions.get_mut(&user_id).expect("用户存在") += 1;
            assert_no_leftovers(&services, &toolchain_dir, &what);
        }

        // 每轮结束：判题空闲时切换用户应成功（会话轮换后 ctx 由 ctx() 重新取 session）。
        let target = users[round % users.len()].clone();
        switch_user(&services, &ctx(&services, &users[0]), &target, "stability")
            .await
            .expect("空闲时切换用户应成功");
        let working_set = own_working_set_bytes().expect("应能读到自身工作集");
        memory_samples.push(working_set);
        eprintln!(
            "第 {:>2} 轮完成：{} 次提交，本轮 {} ms，工作集 {:.1} MiB",
            round + 1,
            (round + 1) * 10,
            round_started.elapsed().as_millis(),
            mib(working_set)
        );
    }

    // 收尾：摘要按 SUBMISSIONS_KEEP 裁剪后数量正确；完成事实只在轮到「正确 SUBMIT」的用户上出现。
    for user_id in &users {
        let summaries = services
            .storage
            .list_submissions(user_id, PROBLEM)
            .await
            .expect("列出摘要");
        let expected = submissions[user_id].min(SUBMISSIONS_KEEP as usize);
        assert_eq!(
            summaries.len(),
            expected,
            "用户 {user_id} 的摘要条数（含裁剪）"
        );
        let progress = services
            .storage
            .progress_rows(user_id)
            .await
            .expect("进度行");
        let row = progress.iter().find(|r| r.problem_id == PROBLEM);
        assert_eq!(
            row.is_some_and(|r| r.completed_at.is_some()),
            ac_users.contains(user_id),
            "用户 {user_id} 的完成事实应与是否轮到正确 SUBMIT 一致"
        );
    }
    assert_no_leftovers(&services, &toolchain_dir, "收尾");

    // 内存：热身后的总增长与后半段斜率（NFR-REL-003「不应出现持续的内存增长」）。
    if memory_samples.len() >= 6 {
        let baseline = memory_samples[2];
        let last = *memory_samples.last().expect("有采样");
        let growth = last.saturating_sub(baseline);
        let tail = &memory_samples[memory_samples.len() / 2..];
        let tail_slope = slope(tail);
        eprintln!(
            "工作集：首 {:.1} MiB，第 3 个采样点 {:.1} MiB，末 {:.1} MiB；增长 {} 字节；后半段斜率 {:.0} 字节/轮",
            mib(memory_samples[0]),
            mib(baseline),
            mib(last),
            growth,
            tail_slope
        );
        assert!(
            growth <= MAX_TOTAL_GROWTH_BYTES,
            "工作集持续增长 {growth} 字节，超过阈值 {MAX_TOTAL_GROWTH_BYTES}"
        );
        assert!(
            tail_slope <= MAX_SLOPE_BYTES_PER_ROUND,
            "后半段工作集斜率 {tail_slope:.0} 字节/轮，超过阈值 {MAX_SLOPE_BYTES_PER_ROUND}"
        );
    }

    durations_ms.sort_unstable();
    let percentile = |p: usize| durations_ms[durations_ms.len() * p / 100];
    eprintln!("========== 稳定性结果 ==========");
    eprintln!(
        "提交总数 {total}，总耗时 {} s",
        suite_started.elapsed().as_secs()
    );
    eprintln!("状态分布：{by_status:?}");
    eprintln!(
        "单次提交耗时 ms：p50={} p95={} max={}",
        percentile(50),
        percentile(95),
        durations_ms[durations_ms.len() - 1]
    );
    eprintln!("取消最大耗时 {max_cancel_ms} ms；关闭握手最大耗时 {max_shutdown_ms} ms");
    eprintln!(
        "工作集采样（MiB）：{:?}",
        memory_samples
            .iter()
            .map(|b| b / 1_048_576)
            .collect::<Vec<_>>()
    );
    eprintln!("残留进程 0、残留任务目录 0");
    if total < 100 {
        eprintln!(
            "注意：本次仅 {total} 次提交，少于 NFR-REL-003 要求的 100 次（跳过不等于验证通过）"
        );
    }
}
