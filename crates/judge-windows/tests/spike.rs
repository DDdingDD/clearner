//! 真实 GCC 工具链端到端验证：源码 → `JudgeService` → `WindowsExecutor` → `JudgeReport`
//! （阶段 0 判题样机的核心证据；TBD-02/03/12/13/15/17）。
//!
//! 工具链探测顺序：`CLEARNER_TOOLCHAIN_DIR`（指向 `<...>/ucrt64`）→ 仓库根下 `.toolchain/ucrt64`。
//! 找不到就**跳过**（打印提示），不算失败：CI 先跑 `fetch-toolchain fetch` 再跑这里。
//! 临时根目录名含中文（TBD-12）；系统 ANSI 代码页表示不了中文时（en-US 的 CI runner）退到 ASCII 目录
//! 并打印跳过原因——`cc1` / `as` 用 ANSI API 在 TEMP 下建临时文件，这是工具链的限制不是判题链路的。
//! 设置 `CLEARNER_TRACE=1` 可看到执行器的 tracing 日志。

#![cfg(windows)]
#![allow(clippy::doc_markdown)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use judge_core::ProcessExecutor as _;
use judge_core::limits::ResourceLimits;
use judge_core::protocol::{
    CaseStatus, JudgeEvent, JudgeMode, JudgeReport, JudgeRequest, PROTOCOL_VERSION, TaskStatus,
    TestCase,
};
use judge_core::service::{EventCollector, JudgeService, NoopSink, ToolchainConfig};
use judge_windows::WindowsExecutor;
use tokio_util::sync::CancellationToken;

// ------------------------------------------------------------------ 工具链探测

/// 仓库根（`Cargo.toml` 所在目录的上两级）。
fn repo_root() -> PathBuf {
    plain_path(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .expect("仓库根目录"),
    )
}

/// 去掉 `canonicalize` 带来的 `\\?\` 前缀：`CreateProcessW` 与 gcc 参数都用普通路径。
fn plain_path(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    text.strip_prefix(r"\\?\")
        .map_or_else(|| path.to_path_buf(), PathBuf::from)
}

/// 探测到的 ucrt64 根目录（含 `bin/gcc.exe`）；`None` 表示跳过真实工具链测试。
fn detect_toolchain() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CLEARNER_TOOLCHAIN_DIR") {
        let dir = plain_path(&PathBuf::from(dir));
        return dir.join("bin").join("gcc.exe").is_file().then_some(dir);
    }
    let dir = repo_root().join(".toolchain").join("ucrt64");
    dir.join("bin").join("gcc.exe").is_file().then_some(dir)
}

fn init_tracing() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if std::env::var_os("CLEARNER_TRACE").is_some() {
            tracing_subscriber::fmt()
                .with_env_filter(
                    tracing_subscriber::EnvFilter::try_from_default_env()
                        .unwrap_or_else(|_| "judge_windows=debug,judge_core=debug".into()),
                )
                .with_test_writer()
                .init();
        }
    });
}

// ------------------------------------------------------------------ 判题辅助

/// 学生程序 / 编译器共用的最小环境（ADR-017：不含 PATH；编译期 PATH 由 `ToolchainConfig` 加上）。
fn base_env() -> Vec<(String, String)> {
    let systemroot = std::env::var("SYSTEMROOT").unwrap_or_else(|_| r"C:\Windows".to_string());
    vec![
        ("SYSTEMROOT".to_string(), systemroot.clone()),
        ("WINDIR".to_string(), systemroot),
    ]
}

/// 系统 ANSI 代码页能否表示中文：读 `reg.exe query HKLM\…\Nls\CodePage /v ACP`（与 `fetch-toolchain probe`
/// 同一办法）。MSYS2 的 `cc1` / `as` 用 ANSI API 在 TEMP 下建 `.s` / `.o`，ACP 表示不了的字符会变成 `?`
/// （2(b) 在 en-US 的 CI runner 上实测：`Fatal error: can't create … Invalid argument`）。读不到按能表示处理。
fn acp_encodes_chinese() -> bool {
    static CACHE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CACHE.get_or_init(|| {
        let output = std::process::Command::new("reg.exe")
            .args([
                "query",
                r"HKLM\SYSTEM\CurrentControlSet\Control\Nls\CodePage",
                "/v",
                "ACP",
            ])
            .output()
            .ok()
            .filter(|output| output.status.success());
        let Some(output) = output else {
            return true;
        };
        let acp = String::from_utf8_lossy(&output.stdout)
            .lines()
            .find_map(|line| {
                let mut fields = line.split_whitespace();
                match (fields.next(), fields.next(), fields.next()) {
                    (Some("ACP"), Some(_), Some(value)) => value.parse::<u32>().ok(),
                    _ => None,
                }
            });
        acp.is_none_or(|acp| matches!(acp, 936 | 53_936 | 950 | 65_001))
    })
}

/// 在含空格与中文的临时根目录下建服务（TBD-12：整条链路都要过非 ASCII 路径）。
/// 系统 ACP 表示不了中文时退到 ASCII 目录并打印跳过原因（跳过不等于验证通过）——判题把 TEMP 指到
/// 任务目录里，非 ASCII 的 TEMP 只在中文系统上可用（见 2(b) 报告 §10.6）。
fn service(toolchain_dir: &Path, temp_root: &Path) -> JudgeService {
    let gcc = toolchain_dir.join("bin").join("gcc.exe");
    let dir_name = if acp_encodes_chinese() {
        "判题 temp"
    } else {
        eprintln!(
            "跳过：系统 ANSI 代码页无法表示中文，临时根改用 ASCII 目录（非 ASCII 路径判题未验证，跳过不等于验证通过）"
        );
        "judge temp"
    };
    JudgeService::new(
        Arc::new(WindowsExecutor::new()),
        ToolchainConfig::with_default_flags(gcc, base_env()),
        temp_root.join(dir_name),
    )
}

fn case(number: u32, is_public: bool, input: &str, expected: &str) -> TestCase {
    TestCase {
        number,
        is_public,
        input: input.to_string(),
        expected_stdout: expected.to_string(),
    }
}

fn request(task_id: &str, source: &str, cases: Vec<TestCase>) -> JudgeRequest {
    JudgeRequest {
        protocol_version: PROTOCOL_VERSION,
        task_id: task_id.to_string(),
        user_id: "spike".to_string(),
        problem_id: "spike-problem".to_string(),
        content_version: "1".to_string(),
        mode: JudgeMode::Run,
        source: source.to_string(),
        test_cases: cases,
        limits: ResourceLimits::default(),
    }
}

async fn judge(service: &JudgeService, request: &JudgeRequest) -> JudgeReport {
    init_tracing();
    service
        .run(request, CancellationToken::new(), &NoopSink)
        .await
        .unwrap_or_else(|e| panic!("进入判题前失败: {e}"))
}

fn statuses(report: &JudgeReport) -> Vec<CaseStatus> {
    report.case_results.iter().map(|r| r.status).collect()
}

// ------------------------------------------------------------------ 冒烟测试

const HELLO: &str =
    "#include <stdio.h>\nint main(void) { printf(\"Hello, world!\\n\"); return 0; }\n";

/// 最小闭环：编译 → 运行 → AC；任务目录在结束后已删除。
#[tokio::test]
async fn hello_world_is_accepted() {
    let Some(toolchain) = detect_toolchain() else {
        eprintln!("跳过：未找到工具链（设置 CLEARNER_TOOLCHAIN_DIR 或先运行 fetch-toolchain）");
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let service = service(&toolchain, temp.path());
    let started = Instant::now();
    let report = judge(
        &service,
        &request(
            "spike-hello",
            HELLO,
            vec![case(1, true, "", "Hello, world!\n")],
        ),
    )
    .await;
    eprintln!(
        "hello: status={} 耗时 {} ms",
        report.status,
        started.elapsed().as_millis()
    );

    // RUN 模式只跑公开用例：全过的任务级状态是 PUBLIC_PASSED（SRS 7.6）
    assert_eq!(report.status, TaskStatus::PublicPassed, "{report:#?}");
    assert_eq!(report.compile_exit_code, Some(0));
    assert!(
        report.compile_diagnostics.is_empty(),
        "{:?}",
        report.compile_diagnostics
    );
    assert_eq!(statuses(&report), vec![CaseStatus::Passed]);
    assert_eq!(report.system_error_code, None);

    let task_dir = service.temp_root().join("spike-hello");
    assert!(
        !task_dir.exists(),
        "任务目录应已清理: {}",
        task_dir.display()
    );
}

/// 漏分号 → CE；诊断指向 `main.c` 的正确行号，且是英文（LC_ALL=C，TBD-17）。
#[tokio::test]
async fn missing_semicolon_is_compile_error_with_english_diagnostics() {
    let Some(toolchain) = detect_toolchain() else {
        eprintln!("跳过：未找到工具链");
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let service = service(&toolchain, temp.path());
    let source = "#include <stdio.h>\nint main(void) {\n    printf(\"hi\\n\")\n    return 0;\n}\n";
    let report = judge(
        &service,
        &request("spike-ce", source, vec![case(1, true, "", "hi\n")]),
    )
    .await;
    eprintln!(
        "ce: status={} diagnostics={:#?}",
        report.status, report.compile_diagnostics
    );

    assert_eq!(report.status, TaskStatus::Ce);
    assert_ne!(report.compile_exit_code, Some(0));
    assert_ne!(report.compile_diagnostics, [] as [_; 0]);
    let first = &report.compile_diagnostics[0];
    assert_eq!(first.file, "main.c");
    assert_eq!(first.line, 3, "错误应指向第 3 行（printf 语句）");
    assert!(
        first.message.contains("expected"),
        "实际: {}",
        first.message
    );
    assert!(
        report
            .compile_diagnostics
            .iter()
            .all(|d| d.message.is_ascii() && d.context.iter().all(|c| c.is_ascii())),
        "诊断正文必须是英文（LC_ALL=C，TBD-17）；`raw` 含中文路径属正常"
    );
    assert_eq!(statuses(&report), vec![CaseStatus::Skipped]);
}

/// 多用例 + stdin：两数之和，公开 + 隐藏用例；RUN 模式只跑公开用例。
#[tokio::test]
async fn sum_reads_stdin_and_run_mode_skips_hidden_cases() {
    let Some(toolchain) = detect_toolchain() else {
        eprintln!("跳过：未找到工具链");
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let service = service(&toolchain, temp.path());
    let source = "
#include <stdio.h>
int main(void) {
    int a, b;
    if (scanf(\"%d %d\", &a, &b) != 2) return 1;
    printf(\"%d\\n\", a + b);
    return 0;
}
";
    let cases = vec![
        case(1, true, "1 2\n", "3\n"),
        case(2, true, "-5 40\n", "35\n"),
        case(3, false, "100 200\n", "300\n"),
    ];
    let report = judge(&service, &request("spike-sum-run", source, cases.clone())).await;
    assert_eq!(report.status, TaskStatus::PublicPassed, "{report:#?}");
    assert_eq!(
        statuses(&report),
        vec![CaseStatus::Passed, CaseStatus::Passed]
    );

    let mut submit = request("spike-sum-submit", source, cases);
    submit.mode = JudgeMode::Submit;
    let collector = EventCollector::new();
    let report = service
        .run(&submit, CancellationToken::new(), &collector)
        .await
        .unwrap();
    assert_eq!(report.status, TaskStatus::Ac, "{report:#?}");
    assert_eq!(
        statuses(&report),
        vec![CaseStatus::Passed, CaseStatus::Passed, CaseStatus::Passed]
    );
    let hidden = &report.case_results[2];
    assert!(
        hidden.stdout.is_none() && hidden.input.is_none(),
        "隐藏用例不得带 I/O"
    );

    let events = collector.into_events();
    let sequences: Vec<u64> = events.iter().map(JudgeEvent::sequence).collect();
    assert!(
        sequences.windows(2).all(|w| w[0] < w[1]),
        "事件序号必须单调递增"
    );
    assert!(matches!(
        events.last(),
        Some(JudgeEvent::JudgeFinished { final_report, .. }) if final_report == &report
    ));
}

// ------------------------------------------------------------------ 执行器行为

/// 持续申请并触碰内存：1 MiB 一块，直到 malloc 失败也不退出（TBD-03）。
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

/// TBD-03：内存上限默认开启；超过 `memoryLimitBytes` 的程序在运行中被判 MLE（不需要等它退出），
/// `limitEventAtMs` 远小于用例时限，且不等 stdout 被读完才开始计时。
#[tokio::test]
async fn memory_limit_is_on_by_default_and_reports_mle_while_running() {
    let Some(toolchain) = detect_toolchain() else {
        eprintln!("跳过：未找到工具链");
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let executor = WindowsExecutor::new();
    assert!(
        executor.capabilities().memory_limit,
        "TBD-03：WindowsExecutor 默认应启用内存上限"
    );
    let gcc = toolchain.join("bin").join("gcc.exe");
    let service = JudgeService::new(
        Arc::new(executor),
        ToolchainConfig::with_default_flags(gcc, base_env()),
        temp.path().to_path_buf(),
    );
    let mut req = request("spike-mle", MEMORY_HOG, vec![case(1, true, "", "")]);
    req.limits.memory_limit_bytes = Some(32u64 << 20);
    req.limits.case_timeout = std::time::Duration::from_secs(10);
    let report = judge(&service, &req).await;
    eprintln!("mle: {report:#?}");
    assert_eq!(report.status, TaskStatus::Mle, "{report:#?}");
    let first = &report.case_results[0];
    assert_eq!(first.status, CaseStatus::Mle);
    let at = first.limit_event_at_ms.expect("MLE 必带 limitEventAtMs");
    assert!(at < 2000, "32 MiB 应在 2 s 内被触发，实际 {at} ms");
    assert!(
        first.duration_ms < 3000,
        "超限后应立即终止，不应等用例时限（durationMs={}）",
        first.duration_ms
    );
    assert!(
        report.limit_event_at_ms.is_some() && report.system_error_code.is_none(),
        "{report:#?}"
    );
}

/// TBD-03 对照：关闭内存上限后同一程序只能等到用例时限 → TLE。
#[tokio::test]
async fn without_memory_limit_the_same_program_is_tle() {
    let Some(toolchain) = detect_toolchain() else {
        eprintln!("跳过：未找到工具链");
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let executor = WindowsExecutor::new().with_memory_limit(false);
    assert!(!executor.capabilities().memory_limit);
    let gcc = toolchain.join("bin").join("gcc.exe");
    let service = JudgeService::new(
        Arc::new(executor),
        ToolchainConfig::with_default_flags(gcc, base_env()),
        temp.path().to_path_buf(),
    );
    let mut req = request("spike-no-mle", MEMORY_HOG, vec![case(1, true, "", "")]);
    req.limits.memory_limit_bytes = Some(32u64 << 20);
    req.limits.case_timeout = std::time::Duration::from_secs(1);
    let report = judge(&service, &req).await;
    assert_eq!(report.status, TaskStatus::Tle, "{report:#?}");
    assert!(report.case_results[0].limit_event_at_ms.is_some());
}

/// 取消：用户点「停止」后 1 s 内给出 `CANCELLED` 终态，进程树被终止（SRS 7.9 / 架构 §11.2）。
#[tokio::test]
async fn cancel_reaches_cancelled_state_within_one_second() {
    let Some(toolchain) = detect_toolchain() else {
        eprintln!("跳过：未找到工具链");
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let service = service(&toolchain, temp.path());
    let mut req = request(
        "spike-cancel",
        "#include <stdio.h>\nint main(void) { for (;;) { } }\n",
        vec![case(1, true, "", "")],
    );
    req.limits.case_timeout = std::time::Duration::from_secs(30);
    let cancel = CancellationToken::new();
    let cancel_for_timer = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        cancel_for_timer.cancel();
    });
    let started = Instant::now();
    let report = service
        .run(&req, cancel, &NoopSink)
        .await
        .expect("不应返回操作错误");
    // 400 ms 后才取消，所以从取消到终态的时间 = 总耗时 - 400 ms
    let after_cancel = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX) - 400;
    eprintln!(
        "cancel: status={} 取消后 {} ms",
        report.status, after_cancel
    );
    assert_eq!(report.status, TaskStatus::Cancelled, "{report:#?}");
    assert!(
        after_cancel < 1000,
        "取消后应在 1 s 内到达终态，实际 {after_cancel} ms"
    );
    assert!(
        !service.temp_root().join("spike-cancel").exists(),
        "取消后任务目录也要清理"
    );
}

/// TBD-14：崩溃的学生进程立即退出（退出码 0xC0000005），不被 WER 对话框挂住；
/// 崩溃前已刷新的输出保留。
#[tokio::test]
async fn crashing_process_exits_promptly_without_wer_dialog() {
    let Some(toolchain) = detect_toolchain() else {
        eprintln!("跳过：未找到工具链");
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let service = service(&toolchain, temp.path());
    let source = r#"#include <stdio.h>
int main(void) { printf("before\n"); fflush(stdout); int *p = 0; return *p; }
"#;
    let started = Instant::now();
    let report = judge(
        &service,
        &request("spike-crash", source, vec![case(1, true, "", "before\n")]),
    )
    .await;
    eprintln!(
        "crash: status={} 退出码 {:?} 耗时 {} ms",
        report.status,
        report.case_results[0].exit_code,
        started.elapsed().as_millis()
    );
    assert_eq!(report.status, TaskStatus::Re);
    assert_eq!(report.case_results[0].exit_code, Some(-1_073_741_819));
    // 展示值保留 text 模式的 CRLF（规范化只用于比较，SRS 7.5）
    let stdout = report.case_results[0]
        .stdout
        .as_deref()
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert_eq!(stdout, "before\n");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(3),
        "WER 对话框会把进程挂住：实际 {:?}",
        started.elapsed()
    );
}
