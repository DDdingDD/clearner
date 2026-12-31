//! `JudgeService` 的流程契约测试（SRS 7.6 / 7.9 / 架构 10.2–10.5），用 `MockExecutor` 跑完整流程。

// 测试说明里直接写状态字面量（如 SYSTEM_ERROR / TOOLCHAIN_UNAVAILABLE），不逐个加反引号。
#![allow(clippy::doc_markdown)]

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{MockExecutor, MockProgram, by_name};
use judge_core::executor::{
    ExecutorCapabilities, ExitOutcome, ProcessExecutor, ProcessHandle, ProcessSpec, SpawnError,
    SpawnedProcess,
};
use judge_core::priority::LimitEvent;
use judge_core::protocol::{
    CaseStatus, JudgeEvent, JudgeMode, JudgeStage, LimitKind, OutputChannel, PROTOCOL_VERSION,
    TaskStatus, TestCase,
};
use judge_core::{
    EventCollector, JudgeService, OperationError, OperationErrorCode, ResourceLimits,
    SystemErrorCode, ToolchainConfig,
};
use tokio_util::sync::CancellationToken;

const GCC_ERROR_OUTPUT: &str = "main.c: In function 'main':\nmain.c:6:23: error: expected ';' before 'return'\n    6 |     printf(\"%d\\n\", a)\n      |                       ^\nmain.c:7:9: warning: unused variable 'b' [-Wunused-variable]\n";
const MULTIPLE_DEFINITION_OUTPUT: &str = "C:/tc/bin/ld.exe: C:/tmp/main.o:main.c:(.bss+0x0): multiple definition of `timezone'\nC:/tc/lib/libmsvcrt.a(tz.o): first defined here\ncollect2.exe: error: ld returned 1 exit status\n";

/// 搭建测试环境：临时目录 + 假 gcc.exe 文件（服务会检查编译器存在）+ 指定脚本。
struct Harness {
    /// 持有临时目录，Drop 时删除。
    _temp: tempfile::TempDir,
    executor: Arc<MockExecutor>,
    service: Arc<JudgeService>,
}

/// 模拟执行器故障：管道立即 EOF，但终止不产生退出结果，wait 永久等待。
struct StuckExecutor;
struct StuckHandle;

#[async_trait::async_trait]
impl ProcessExecutor for StuckExecutor {
    fn capabilities(&self) -> ExecutorCapabilities {
        ExecutorCapabilities::default()
    }

    async fn spawn(&self, _spec: &ProcessSpec) -> Result<SpawnedProcess, SpawnError> {
        Ok(SpawnedProcess {
            stdin: Box::new(tokio::io::sink()),
            stdout: Box::new(tokio::io::empty()),
            stderr: Box::new(tokio::io::empty()),
            handle: Box::new(StuckHandle),
        })
    }
}

#[async_trait::async_trait]
impl ProcessHandle for StuckHandle {
    async fn wait(&mut self) -> ExitOutcome {
        std::future::pending().await
    }

    async fn terminate_tree(&mut self) {}

    fn peak_memory_bytes(&self) -> Option<u64> {
        None
    }
}

fn harness(
    compiler_exists: bool,
    script: impl Fn(&ProcessSpec) -> MockProgram + Send + Sync + 'static,
) -> Harness {
    let temp = tempfile::tempdir().unwrap();
    let compiler = temp.path().join("toolchain").join("bin").join("gcc.exe");
    if compiler_exists {
        std::fs::create_dir_all(compiler.parent().unwrap()).unwrap();
        std::fs::write(&compiler, b"MZ").unwrap();
    }
    let executor = Arc::new(MockExecutor::new(script));
    let toolchain = ToolchainConfig::with_default_flags(
        compiler,
        vec![
            ("SYSTEMROOT".into(), r"C:\Windows".into()),
            ("WINDIR".into(), r"C:\Windows".into()),
        ],
    );
    let service = Arc::new(JudgeService::new(
        executor.clone(),
        toolchain,
        temp.path().join("tasks"),
    ));
    Harness {
        _temp: temp,
        executor,
        service,
    }
}

fn case(number: u32, is_public: bool, input: &str, expected: &str) -> TestCase {
    TestCase {
        number,
        is_public,
        input: input.to_string(),
        expected_stdout: expected.to_string(),
    }
}

fn request(mode: JudgeMode, cases: Vec<TestCase>) -> judge_core::JudgeRequest {
    judge_core::JudgeRequest {
        protocol_version: PROTOCOL_VERSION,
        task_id: "task-1".into(),
        user_id: "u1".into(),
        problem_id: "p1".into(),
        content_version: "v1".into(),
        mode,
        source: "int main(void) { return 0; }".into(),
        test_cases: cases,
        limits: ResourceLimits::default(),
    }
}

fn ok_script() -> impl Fn(&ProcessSpec) -> MockProgram + Send + Sync + 'static {
    by_name(MockProgram::compile_ok, |_| MockProgram::runs(0, "3\n"))
}

async fn run(
    service: &JudgeService,
    request: &judge_core::JudgeRequest,
) -> (judge_core::JudgeReport, Vec<JudgeEvent>) {
    let collector = EventCollector::new();
    let report = service
        .run(request, CancellationToken::new(), &collector)
        .await
        .unwrap();
    if let Some(message) = &report.system_error_message {
        eprintln!("[report] SYSTEM_ERROR {message}");
    }
    let events = collector.into_events();
    (report, events)
}

fn stage_names(events: &[JudgeEvent]) -> Vec<&'static str> {
    events
        .iter()
        .filter_map(|e| match e {
            JudgeEvent::JudgeStageChanged { stage, .. } => Some(match stage {
                JudgeStage::Saving => "SAVING",
                JudgeStage::Compiling => "COMPILING",
                JudgeStage::Running => "RUNNING",
            }),
            _ => None,
        })
        .collect()
}

/// 全流程：SUBMIT 两个用例全过 → AC；事件序号单调；任务目录已清理；学生进程环境不含 PATH。
#[tokio::test]
async fn submit_all_pass_is_ac_with_expected_events_and_cleanup() {
    let h = harness(true, ok_script());
    let req = request(
        JudgeMode::Submit,
        vec![case(1, true, "", "3\n"), case(2, false, "", "3\n")],
    );
    let (report, events) = run(&h.service, &req).await;

    assert_eq!(report.status, TaskStatus::Ac);
    assert_eq!(report.case_results.len(), 2);
    assert!(
        report
            .case_results
            .iter()
            .all(|c| c.status == CaseStatus::Passed)
    );
    assert_eq!(report.failed_case_number, None);
    assert!(report.system_error_code.is_none());
    assert!(report.persisted);
    assert_eq!(report.compile_exit_code, Some(0));
    assert_eq!(report.mode, JudgeMode::Submit);

    // 事件：Started → SAVING → COMPILING → RUNNING → CaseFinished×2 → Finished，序号 1..=7
    assert_eq!(stage_names(&events), ["SAVING", "COMPILING", "RUNNING"]);
    let sequences: Vec<u64> = events.iter().map(JudgeEvent::sequence).collect();
    assert_eq!(sequences, (1..=7).collect::<Vec<_>>());
    assert!(matches!(events[0], JudgeEvent::JudgeStarted { .. }));
    assert!(matches!(
        events.last(),
        Some(JudgeEvent::JudgeFinished { .. })
    ));
    let finished_count = events
        .iter()
        .filter(|e| matches!(e, JudgeEvent::JudgeFinished { .. }))
        .count();
    assert_eq!(finished_count, 1);

    // 任务目录清理
    let task_dir = h.service.temp_root().join("task-1");
    assert!(!task_dir.exists(), "任务目录应在判题结束后删除");

    // 环境块：编译带 PATH，学生进程不带
    let specs = h.executor.specs();
    assert_eq!(specs.len(), 3);
    let compile = &specs[0];
    assert_eq!(compile.program, h.service.toolchain().compiler);
    assert!(
        compile
            .env
            .iter()
            .any(|(k, v)| k == "PATH" && v.ends_with("bin"))
    );
    assert!(compile.args.contains(&"-std=c17".to_string()));
    for student in &specs[1..] {
        assert!(
            !student.env.iter().any(|(k, _)| k == "PATH"),
            "学生进程不得有 PATH"
        );
        assert!(student.cwd.ends_with("cases") || student.cwd.to_string_lossy().contains("cases"));
    }
}

/// RUN 模式只跑公开用例，全过 → PUBLIC_PASSED，不是 AC（SRS 7.6）。
#[tokio::test]
async fn run_mode_reports_public_passed_for_public_cases_only() {
    let h = harness(true, ok_script());
    let req = request(
        JudgeMode::Run,
        vec![case(1, true, "", "3\n"), case(2, false, "", "3\n")],
    );
    let (report, _) = run(&h.service, &req).await;
    assert_eq!(report.status, TaskStatus::PublicPassed);
    assert_eq!(
        report.case_results.len(),
        1,
        "隐藏用例在 RUN 模式不执行也不出现在结果里"
    );
    assert_eq!(h.executor.specs().len(), 2);
}

/// RUN 模式即使某用例失败也跑完全部公开用例；任务级状态取首个失败（SRS JDG-014）。
#[tokio::test]
async fn run_mode_executes_all_public_cases_after_failure() {
    let h = harness(
        true,
        by_name(MockProgram::compile_ok, |n| {
            if n == 1 {
                MockProgram::runs(0, "wrong\n")
            } else {
                MockProgram::runs(0, "3\n")
            }
        }),
    );
    let req = request(
        JudgeMode::Run,
        vec![
            case(1, true, "", "3\n"),
            case(2, true, "", "3\n"),
            case(3, true, "", "3\n"),
        ],
    );
    let (report, _) = run(&h.service, &req).await;
    assert_eq!(report.status, TaskStatus::Wa);
    assert_eq!(report.failed_case_number, Some(1));
    let statuses: Vec<CaseStatus> = report.case_results.iter().map(|c| c.status).collect();
    assert_eq!(
        statuses,
        [CaseStatus::Wa, CaseStatus::Passed, CaseStatus::Passed]
    );
    // 公开用例的 WA 带输入/期望/实际/首个差异与提示（SRS 7.8）
    let first = &report.case_results[0];
    assert_eq!(first.expected.as_deref(), Some("3\n"));
    assert_eq!(first.stdout.as_deref(), Some("wrong\n"));
    let diff = first.first_diff.as_ref().unwrap();
    assert_eq!((diff.line, diff.column), (1, 1));
    assert_eq!(diff.expected_line.as_deref(), Some("3"));
    assert!(first.hint.as_deref().unwrap().contains("第 1 行"));
}

/// SUBMIT 首败即停：之后用例 SKIPPED；隐藏用例的 WA 不泄露 I/O（架构 8.3）。
#[tokio::test]
async fn submit_stops_at_first_failure_and_hides_hidden_io() {
    let h = harness(
        true,
        by_name(MockProgram::compile_ok, |n| {
            if n == 2 {
                MockProgram::runs(0, "9\n")
            } else {
                MockProgram::runs(0, "3\n")
            }
        }),
    );
    let req = request(
        JudgeMode::Submit,
        vec![
            case(1, true, "", "3\n"),
            case(2, false, "5\n", "3\n"),
            case(3, true, "", "3\n"),
        ],
    );
    let (report, events) = run(&h.service, &req).await;
    assert_eq!(report.status, TaskStatus::Wa);
    assert_eq!(report.failed_case_number, Some(2));
    let statuses: Vec<CaseStatus> = report.case_results.iter().map(|c| c.status).collect();
    assert_eq!(
        statuses,
        [CaseStatus::Passed, CaseStatus::Wa, CaseStatus::Skipped]
    );
    let hidden = &report.case_results[1];
    assert!(
        hidden.input.is_none()
            && hidden.expected.is_none()
            && hidden.stdout.is_none()
            && hidden.stderr.is_none()
    );
    assert!(hidden.first_diff.is_none());
    assert!(hidden.hint.as_deref().unwrap().contains("隐藏用例"));
    assert_eq!(report.case_results[2].duration_ms, 0);
    // 只发了两次 CaseFinished
    let finished_cases = events
        .iter()
        .filter(|e| matches!(e, JudgeEvent::CaseFinished { .. }))
        .count();
    assert_eq!(finished_cases, 2);
    // 序列化后的报告里隐藏用例没有任何 I/O 字段
    let json = serde_json::to_value(&report).unwrap();
    let hidden_json = &json["caseResults"][1];
    for key in ["input", "expected", "stdout", "stderr", "firstDiff"] {
        assert!(hidden_json.get(key).is_none(), "隐藏用例不得包含 {key}");
    }
}

/// CE：退出码非零且诊断指向 main.c；用例全部 SKIPPED；诊断带中文解释但保留原文（SRS 7.8）。
#[tokio::test]
async fn compile_error_is_ce_with_structured_diagnostics() {
    let h = harness(
        true,
        by_name(
            |_| MockProgram::compile_fail(GCC_ERROR_OUTPUT, 1),
            |_| unreachable!("CE 时不应运行"),
        ),
    );
    let mut req = request(JudgeMode::Submit, vec![case(1, true, "", "3\n")]);
    // 80 字节：第一条诊断行完整（27 + 47），其后的代码摘录被截掉
    req.limits.diagnostics_limit_bytes = 80;
    let (report, events) = run(&h.service, &req).await;
    assert_eq!(report.status, TaskStatus::Ce);
    assert_eq!(report.compile_exit_code, Some(1));
    assert!(report.compile_diagnostics_truncated, "超过上限的诊断被截断");
    assert_eq!(
        report.compile_diagnostics_original_bytes,
        GCC_ERROR_OUTPUT.len() as u64
    );
    assert_eq!(report.case_results[0].status, CaseStatus::Skipped);
    // 截断后仍应解析出第一条错误
    assert_eq!(report.compile_diagnostics.len(), 1);
    let first = &report.compile_diagnostics[0];
    assert_eq!((first.line, first.column), (6, 23));
    assert_eq!(
        first.raw,
        "main.c:6:23: error: expected ';' before 'return'"
    );
    assert!(first.explanation.as_deref().unwrap().contains("分号"));
    assert_eq!(
        stage_names(&events),
        ["SAVING", "COMPILING"],
        "CE 后不进入 RUNNING"
    );

    // 不截断时两条诊断都在
    let h = harness(
        true,
        by_name(
            |_| MockProgram::compile_fail(GCC_ERROR_OUTPUT, 1),
            |_| unreachable!(),
        ),
    );
    let req = request(JudgeMode::Submit, vec![case(1, true, "", "3\n")]);
    let (report, _) = run(&h.service, &req).await;
    assert!(!report.compile_diagnostics_truncated);
    assert_eq!(report.compile_diagnostics.len(), 2);
    assert_eq!(
        report.compile_diagnostics[1].severity,
        judge_core::protocol::DiagnosticSeverity::Warning
    );
    // 诊断之后的代码摘录归入该诊断的 context；最后一条诊断后面没有内容，context 为空
    assert_eq!(report.compile_diagnostics[0].context.len(), 2);
    assert!(report.compile_diagnostics[0].context[0].contains("printf"));
    assert_eq!(report.compile_diagnostics[1].context, [] as [String; 0]);
}

/// 单编译单元的重复符号定义也是学生链接错误，不得误报工具链不可用（SRS 7.6）。
#[tokio::test]
async fn multiple_definition_link_error_is_ce() {
    let h = harness(
        true,
        by_name(
            |_| MockProgram::compile_fail(MULTIPLE_DEFINITION_OUTPUT, 1),
            |_| unreachable!("CE 时不应运行"),
        ),
    );
    let req = request(JudgeMode::Submit, vec![case(1, true, "", "")]);
    let (report, _) = run(&h.service, &req).await;

    assert_eq!(report.status, TaskStatus::Ce);
    assert_eq!(report.compile_exit_code, Some(1));
    assert_eq!(report.case_results[0].status, CaseStatus::Skipped);
    assert_eq!(report.compile_diagnostics.len(), 1);
    let diagnostic = &report.compile_diagnostics[0];
    assert_eq!(diagnostic.file, "main.c");
    assert_eq!((diagnostic.line, diagnostic.column), (0, 0));
    assert!(diagnostic.raw.contains("multiple definition of `timezone'"));
    assert_eq!(diagnostic.context.len(), 2);
    assert!(diagnostic.context[0].contains("first defined here"));
    assert_eq!(h.executor.specs().len(), 1, "只启动编译器");
}

/// gcc 静默失败（cc1 无法启动时退出 1 且无输出）→ SYSTEM_ERROR / TOOLCHAIN_UNAVAILABLE，不是 CE。
#[tokio::test]
async fn silent_gcc_failure_is_system_error_not_ce() {
    let h = harness(
        true,
        by_name(|_| MockProgram::compile_fail("", 1), |_| unreachable!()),
    );
    let req = request(JudgeMode::Submit, vec![case(1, true, "", "")]);
    let (report, events) = run(&h.service, &req).await;
    assert_eq!(report.status, TaskStatus::SystemError);
    assert_eq!(
        report.system_error_code,
        Some(SystemErrorCode::ToolchainUnavailable)
    );
    assert!(
        report
            .system_error_message
            .as_deref()
            .unwrap()
            .contains("退出码 1")
    );
    assert_eq!(report.compile_diagnostics, [] as [_; 0]);
    assert!(
        report
            .case_results
            .iter()
            .all(|c| c.status == CaseStatus::Skipped)
    );
    assert!(events.iter().any(|e| matches!(
        e,
        JudgeEvent::JudgeFailed {
            system_error_code: SystemErrorCode::ToolchainUnavailable,
            ..
        }
    )));
    let failed_idx = events
        .iter()
        .position(|e| matches!(e, JudgeEvent::JudgeFailed { .. }))
        .unwrap();
    let finished_idx = events
        .iter()
        .position(|e| matches!(e, JudgeEvent::JudgeFinished { .. }))
        .unwrap();
    assert!(failed_idx < finished_idx, "JudgeFailed 先于 JudgeFinished");
}

/// TBD-12（D33 方案 A）：MSYS2 as 的 ANSI 路径失败仍是 TOOLCHAIN_UNAVAILABLE，
/// 但 message 必须指出路径 / 用户名根因与修复方向，不能变成学生 CE。
#[tokio::test]
async fn ansi_path_compiler_failure_explains_tbd12() {
    let h = harness(
        true,
        by_name(
            |_| {
                MockProgram::compile_fail(
                    "C:\\Clearner\\.toolchain\\ucrt64\\bin\\as.exe: Fatal error: can't create C:\\Users\\?\\ccXXXX.o: Invalid argument\n",
                    1,
                )
            },
            |_| unreachable!("编译失败时不应运行"),
        ),
    );
    let req = request(JudgeMode::Submit, vec![case(1, true, "", "")]);
    let (report, _) = run(&h.service, &req).await;

    assert_eq!(report.status, TaskStatus::SystemError);
    assert_eq!(
        report.system_error_code,
        Some(SystemErrorCode::ToolchainUnavailable)
    );
    let message = report.system_error_message.as_deref().unwrap();
    assert!(message.contains("TBD-12"), "message: {message}");
    assert!(message.contains("ANSI"), "message: {message}");
    assert!(message.contains("纯 ASCII"), "message: {message}");
    assert!(
        report
            .case_results
            .iter()
            .all(|c| c.status == CaseStatus::Skipped)
    );
}

/// ICE → SYSTEM_ERROR / INTERNAL_ERROR（SRS 7.6 判定要求 2：不得归为学生失败）。
#[tokio::test]
async fn internal_compiler_error_is_system_error() {
    let h = harness(
        true,
        by_name(
            |_| {
                MockProgram::compile_fail(
                    "main.c:3:1: internal compiler error: Segmentation fault\n",
                    1,
                )
            },
            |_| unreachable!(),
        ),
    );
    let req = request(JudgeMode::Submit, vec![case(1, true, "", "")]);
    let (report, _) = run(&h.service, &req).await;
    assert_eq!(report.status, TaskStatus::SystemError);
    assert_eq!(
        report.system_error_code,
        Some(SystemErrorCode::InternalError)
    );
    assert!(
        report
            .system_error_message
            .as_deref()
            .unwrap()
            .contains("ICE")
    );
}

/// 建任务目录失败也必须走完整终结事件，订阅方不会永久等待（架构 8.4）。
#[tokio::test]
async fn task_dir_create_failure_emits_failed_then_finished() {
    let h = harness(true, ok_script());
    let temp = tempfile::tempdir().unwrap();
    let blocked_root = temp.path().join("not-a-directory");
    std::fs::write(&blocked_root, b"file").unwrap();
    let service = JudgeService::new(
        h.executor.clone(),
        h.service.toolchain().clone(),
        blocked_root,
    );
    let req = request(JudgeMode::Submit, vec![case(1, true, "", "")]);
    let (report, events) = run(&service, &req).await;

    assert_eq!(report.status, TaskStatus::SystemError);
    assert_eq!(
        report.system_error_code,
        Some(SystemErrorCode::InternalError)
    );
    assert!(
        report
            .system_error_message
            .as_deref()
            .unwrap()
            .contains("创建任务目录失败")
    );
    assert!(
        report
            .case_results
            .iter()
            .all(|c| c.status == CaseStatus::Skipped)
    );
    assert!(h.executor.specs().is_empty(), "建目录失败时不得 spawn");
    assert_eq!(events.len(), 4);
    assert!(matches!(events[0], JudgeEvent::JudgeStarted { .. }));
    assert!(matches!(
        events[1],
        JudgeEvent::JudgeStageChanged {
            stage: JudgeStage::Saving,
            ..
        }
    ));
    match &events[2] {
        JudgeEvent::JudgeFailed {
            system_error_code,
            message,
            ..
        } => {
            assert_eq!(*system_error_code, SystemErrorCode::InternalError);
            assert_eq!(Some(message), report.system_error_message.as_ref());
        }
        other => panic!("第三个事件应为 JudgeFailed: {other:?}"),
    }
    match &events[3] {
        JudgeEvent::JudgeFinished { final_report, .. } => {
            assert_eq!(final_report, &report);
        }
        other => panic!("第四个事件应为 JudgeFinished: {other:?}"),
    }
    let sequences: Vec<u64> = events.iter().map(JudgeEvent::sequence).collect();
    assert_eq!(sequences, [1, 2, 3, 4]);
}

/// 编译器文件缺失 → SYSTEM_ERROR / TOOLCHAIN_UNAVAILABLE；spawn 失败同理。
#[tokio::test]
async fn missing_compiler_is_toolchain_unavailable() {
    let h = harness(false, ok_script());
    let req = request(JudgeMode::Run, vec![case(1, true, "", "3\n")]);
    let (report, _) = run(&h.service, &req).await;
    assert_eq!(report.status, TaskStatus::SystemError);
    assert_eq!(
        report.system_error_code,
        Some(SystemErrorCode::ToolchainUnavailable)
    );
    assert!(h.executor.specs().is_empty(), "编译器不存在时不应 spawn");

    let temp = tempfile::tempdir().unwrap();
    let compiler = temp.path().join("gcc.exe");
    std::fs::write(&compiler, b"MZ").unwrap();
    let executor = Arc::new(
        MockExecutor::new(ok_script()).with_spawn_error(SpawnError::SpawnFailed("拒绝访问".into())),
    );
    let service = JudgeService::new(
        executor,
        ToolchainConfig::with_default_flags(compiler, vec![]),
        temp.path().join("tasks"),
    );
    let (report, _) = run(&service, &req).await;
    assert_eq!(report.status, TaskStatus::SystemError);
    assert_eq!(
        report.system_error_code,
        Some(SystemErrorCode::ToolchainUnavailable)
    );
}

/// 编译超时 → COMPILE_TIMEOUT，与 TLE 区分（SRS 7.8），compile_exit_code 不记录。
#[tokio::test]
async fn compile_hang_is_compile_timeout() {
    let h = harness(
        true,
        by_name(|_| MockProgram::compile_hang(), |_| unreachable!()),
    );
    let mut req = request(JudgeMode::Run, vec![case(1, true, "", "")]);
    req.limits.compile_timeout = Duration::from_millis(200);
    let started = Instant::now();
    let (report, _) = run(&h.service, &req).await;
    assert_eq!(report.status, TaskStatus::CompileTimeout);
    assert_eq!(report.compile_exit_code, None);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "超时后应很快终止"
    );
}

/// 终止编译器失败时，3 秒宽限后必须报执行器故障，不能永久等 wait（JDG-015）。
#[tokio::test]
async fn compile_terminate_failure_returns_system_error_after_grace() {
    let h = harness(true, ok_script());
    let service = JudgeService::new(
        Arc::new(StuckExecutor),
        h.service.toolchain().clone(),
        h.service.temp_root().join("stuck"),
    );
    let mut req = request(JudgeMode::Run, vec![case(1, true, "", "")]);
    req.limits.compile_timeout = Duration::from_millis(50);

    let started = Instant::now();
    let (report, _) = tokio::time::timeout(Duration::from_secs(5), run(&service, &req))
        .await
        .expect("终止宽限期后仍卡在 wait");
    assert_eq!(report.status, TaskStatus::SystemError);
    assert_eq!(
        report.system_error_code,
        Some(SystemErrorCode::InternalError)
    );
    assert!(
        report
            .system_error_message
            .as_deref()
            .unwrap()
            .contains("未返回退出结果")
    );
    assert!(
        started.elapsed() >= Duration::from_secs(2),
        "应先给执行器终止宽限，而不是立即放弃"
    );
}

/// RE：退出码非零即使输出匹配也是 RE，且按退出码给提示（SRS 7.5 / 7.8）。
#[tokio::test]
async fn nonzero_exit_is_re_even_when_output_matches() {
    let h = harness(
        true,
        by_name(MockProgram::compile_ok, |n| {
            if n == 1 {
                MockProgram::runs(3, "3\n")
            } else {
                MockProgram::runs(judge_core::feedback::STATUS_ACCESS_VIOLATION, "")
            }
        }),
    );
    let req = request(
        JudgeMode::Run,
        vec![case(1, true, "", "3\n"), case(2, true, "", "")],
    );
    let (report, _) = run(&h.service, &req).await;
    assert_eq!(report.status, TaskStatus::Re);
    assert_eq!(report.failed_case_number, Some(1));
    let a = &report.case_results[0];
    assert_eq!(a.status, CaseStatus::Re);
    assert_eq!(a.exit_code, Some(3));
    assert!(a.hint.as_deref().unwrap().contains("abort"));
    let b = &report.case_results[1];
    assert_eq!(b.status, CaseStatus::Re);
    assert!(b.hint.as_deref().unwrap().contains("数组越界"));
}

/// TLE：用例超时 → 执行器终止 → TLE，携带 limitEventAtMs ≈ 用例时限（SRS 7.6 判定要求 4）。
#[tokio::test]
async fn hanging_program_is_tle_at_case_deadline() {
    let h = harness(
        true,
        by_name(MockProgram::compile_ok, |_| MockProgram::hangs_after(b"")),
    );
    let mut req = request(JudgeMode::Run, vec![case(1, true, "", "")]);
    req.limits.case_timeout = Duration::from_millis(300);
    let started = Instant::now();
    let (report, _) = run(&h.service, &req).await;
    assert_eq!(report.status, TaskStatus::Tle);
    let c = &report.case_results[0];
    assert_eq!(c.status, CaseStatus::Tle);
    let at = c.limit_event_at_ms.expect("TLE 应有时间戳");
    assert!((280..=600).contains(&at), "limitEventAtMs={at}");
    assert_eq!(report.limit_event_at_ms, Some(at));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(c.hint.as_deref().unwrap().contains("循环"));
}

/// OLE：stdout 超过 1 MiB → OLE(stdout)；stderr 超过 → OLE(stderr) 且提示不同（SRS 7.7 / 7.8）。
#[tokio::test]
async fn output_over_limit_is_ole_with_channel() {
    let h = harness(
        true,
        by_name(MockProgram::compile_ok, |n| {
            if n == 1 {
                MockProgram::runs(0, &"x".repeat(2 * 1024 * 1024))
            } else {
                MockProgram {
                    stderr: "y".repeat(2 * 1024 * 1024).into_bytes(),
                    exit_code: Some(0),
                    drain_stdin: true,
                    ..Default::default()
                }
            }
        }),
    );
    let mut req = request(
        JudgeMode::Run,
        vec![case(1, true, "", ""), case(2, true, "", "")],
    );
    req.limits.display_limit_bytes = 32;
    let (report, _) = run(&h.service, &req).await;
    assert_eq!(report.status, TaskStatus::Ole);
    let a = &report.case_results[0];
    assert_eq!(a.status, CaseStatus::Ole);
    assert_eq!(a.limit_channel, Some(OutputChannel::Stdout));
    assert!(a.stdout_original_bytes >= 1024 * 1024);
    assert!(a.stdout.as_deref().unwrap().len() <= 32);
    assert!(a.truncated);
    assert!(a.hint.as_deref().unwrap().contains("不属于普通答案错误"));
    let b = &report.case_results[1];
    assert_eq!(b.status, CaseStatus::Ole);
    assert_eq!(b.limit_channel, Some(OutputChannel::Stderr));
    assert!(b.hint.as_deref().unwrap().contains("stderr"));
}

/// 刚好 1 MiB 且程序退出 → 仍判 OLE（SRS 7.7：达到上限立即终止）。
#[tokio::test]
async fn exactly_one_mib_is_ole() {
    let h = harness(
        true,
        by_name(MockProgram::compile_ok, |_| {
            MockProgram::runs(0, &"x".repeat(1024 * 1024))
        }),
    );
    let req = request(
        JudgeMode::Run,
        vec![case(1, true, "", &"x".repeat(1024 * 1024))],
    );
    let (report, _) = run(&h.service, &req).await;
    assert_eq!(report.case_results[0].status, CaseStatus::Ole);
}

/// stdin 被完整送入程序；程序读到 EOF。
#[tokio::test]
async fn stdin_is_streamed_to_program() {
    let input = "1 2\n".repeat(20_000); // 80 KB，超过管道缓冲，考验并发写
    let h = harness(
        true,
        by_name(MockProgram::compile_ok, |_| MockProgram {
            exit_code: Some(0),
            stdout: b"42\n".to_vec(),
            drain_stdin: true,
            ..Default::default()
        }),
    );
    let req = request(JudgeMode::Run, vec![case(1, true, &input, "42\n")]);
    let (report, _) = run(&h.service, &req).await;
    assert_eq!(report.status, TaskStatus::PublicPassed);
    let received = h.executor.received_stdin();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0], input.as_bytes());
}

/// 程序不读 stdin（父进程写满管道后程序退出）→ 不死锁，按输出判定。
#[tokio::test]
async fn program_ignoring_stdin_does_not_deadlock() {
    let h = harness(
        true,
        by_name(MockProgram::compile_ok, |_| MockProgram {
            exit_code: Some(0),
            stdout: b"ok\n".to_vec(),
            drain_stdin: false,
            ..Default::default()
        }),
    );
    let req = request(
        JudgeMode::Run,
        vec![case(1, true, &"x".repeat(200_000), "ok\n")],
    );
    let (report, _) = run(&h.service, &req).await;
    assert_eq!(report.status, TaskStatus::PublicPassed);
}

/// 取消：运行中取消 → CANCELLED，当前与后续用例 SKIPPED，终态快，不发 JudgeFailed。
#[tokio::test]
async fn cancel_during_case_yields_cancelled() {
    let h = harness(
        true,
        by_name(MockProgram::compile_ok, |_| MockProgram::hangs_after(b"")),
    );
    let req = request(
        JudgeMode::Submit,
        vec![case(1, true, "", ""), case(2, true, "", "")],
    );
    let cancel = CancellationToken::new();
    let collector = EventCollector::new();
    let started = Instant::now();
    let handle = tokio::spawn({
        let service = h.service.clone();
        let cancel = cancel.clone();
        let collector = collector.clone();
        async move { service.run(&req, cancel, &collector).await }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    cancel.cancel();
    let report = handle.await.unwrap().unwrap();
    assert_eq!(report.status, TaskStatus::Cancelled);
    assert!(
        report
            .case_results
            .iter()
            .all(|c| c.status == CaseStatus::Skipped)
    );
    assert!(report.failed_case_number.is_none());
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "取消后应很快进入终态"
    );
    let events = collector.into_events();
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, JudgeEvent::JudgeFailed { .. }))
    );
    assert!(matches!(
        events.last(),
        Some(JudgeEvent::JudgeFinished { .. })
    ));
    assert!(!h.service.temp_root().join("task-1").exists());
}

/// 任务总墙钟：用例时限很长但任务超时很短 → SYSTEM_ERROR / TASK_DEADLINE_EXCEEDED。
#[tokio::test]
async fn task_deadline_is_system_error() {
    let h = harness(
        true,
        by_name(MockProgram::compile_ok, |_| MockProgram::hangs_after(b"")),
    );
    let mut req = request(JudgeMode::Run, vec![case(1, true, "", "")]);
    req.limits.case_timeout = Duration::from_secs(20);
    req.limits.task_timeout = Duration::from_millis(300);
    let started = Instant::now();
    let (report, _) = run(&h.service, &req).await;
    assert_eq!(report.status, TaskStatus::SystemError);
    assert_eq!(
        report.system_error_code,
        Some(SystemErrorCode::TaskDeadlineExceeded)
    );
    assert_eq!(report.case_results[0].status, CaseStatus::Skipped);
    assert!(started.elapsed() < Duration::from_secs(2));
}

/// 执行器报告的 MLE 直接成为用例结论；平台不支持内存限制时不传 memory_limit（SRS 7.7）。
#[tokio::test]
async fn executor_limit_events_and_memory_limit_capability() {
    let h = harness(
        true,
        by_name(MockProgram::compile_ok, |_| MockProgram {
            exit_code: Some(1),
            executor_limits: vec![LimitEvent {
                kind: LimitKind::Mle,
                at_ms: 120,
                channel: None,
            }],
            ..Default::default()
        }),
    );
    let mut req = request(JudgeMode::Run, vec![case(1, true, "", "")]);
    req.limits.memory_limit_bytes = Some(256 << 20);
    let (report, _) = run(&h.service, &req).await;
    assert_eq!(
        report.case_results[0].status,
        CaseStatus::Mle,
        "限制事件优先于退出码"
    );
    assert_eq!(report.case_results[0].limit_event_at_ms, Some(120));
    let student_spec = &h.executor.specs()[1];
    assert_eq!(
        student_spec.memory_limit_bytes, None,
        "平台未声明支持时不传内存限制"
    );

    let temp = tempfile::tempdir().unwrap();
    let compiler = temp.path().join("gcc.exe");
    std::fs::write(&compiler, b"MZ").unwrap();
    let executor = Arc::new(MockExecutor::new(ok_script()).with_memory_limit());
    let service = JudgeService::new(
        executor.clone(),
        ToolchainConfig::with_default_flags(compiler, vec![]),
        temp.path().join("tasks"),
    );
    let mut req2 = request(JudgeMode::Run, vec![case(1, true, "", "3\n")]);
    req2.limits.memory_limit_bytes = Some(256 << 20);
    let (report, _) = run(&service, &req2).await;
    assert_eq!(report.status, TaskStatus::PublicPassed);
    assert_eq!(executor.specs()[1].memory_limit_bytes, Some(256 << 20));
    assert_eq!(
        executor.specs()[0].memory_limit_bytes,
        None,
        "编译进程不设内存限制"
    );
}

/// 进入判题前的操作错误：源码超限 / 协议版本 / 非法 taskId / 无用例 / 编号重复（SRS 7.9）。
#[tokio::test]
async fn pre_judge_validation_returns_operation_errors_without_report() {
    let h = harness(true, ok_script());

    let mut req = request(JudgeMode::Run, vec![case(1, true, "", "")]);
    req.source = "x".repeat(65_537);
    let err = h
        .service
        .run(&req, CancellationToken::new(), &judge_core::NoopSink)
        .await
        .unwrap_err();
    assert_eq!(err.code, OperationErrorCode::SourceJudgeLimit);
    assert_eq!(err.detail["actualBytes"], 65_537);

    let mut req = request(JudgeMode::Run, vec![case(1, true, "", "")]);
    req.protocol_version = 2;
    let err = h
        .service
        .run(&req, CancellationToken::new(), &judge_core::NoopSink)
        .await
        .unwrap_err();
    assert_eq!(err.code, OperationErrorCode::InternalError);

    let mut req = request(JudgeMode::Run, vec![case(1, true, "", "")]);
    req.task_id = "../escape".into();
    let err = h
        .service
        .run(&req, CancellationToken::new(), &judge_core::NoopSink)
        .await
        .unwrap_err();
    assert_eq!(err.code, OperationErrorCode::InternalError);

    // RUN 模式下只有隐藏用例 → 没有可执行用例 → CONTENT_CORRUPT
    let req = request(JudgeMode::Run, vec![case(1, false, "", "")]);
    let err = h
        .service
        .run(&req, CancellationToken::new(), &judge_core::NoopSink)
        .await
        .unwrap_err();
    assert_eq!(err.code, OperationErrorCode::ContentCorrupt);

    let req = request(
        JudgeMode::Run,
        vec![case(1, true, "", ""), case(1, true, "", "")],
    );
    let err = h
        .service
        .run(&req, CancellationToken::new(), &judge_core::NoopSink)
        .await
        .unwrap_err();
    assert_eq!(err.code, OperationErrorCode::ContentCorrupt);

    assert!(h.executor.specs().is_empty(), "校验失败不应启动任何进程");
    assert!(!h.service.temp_root().join("task-1").exists());
}

/// 操作错误是 `std::error::Error`，Display 为 `CODE: message`。
#[tokio::test]
async fn operation_error_implements_error_traits() {
    let err: OperationError = OperationError::source_judge_limit(1, 1);
    let boxed: Box<dyn std::error::Error> = Box::new(err);
    assert_eq!(
        boxed.to_string(),
        "SOURCE_JUDGE_LIMIT: 源码超过 64 KiB 判题上限，请精简后再运行"
    );
}
