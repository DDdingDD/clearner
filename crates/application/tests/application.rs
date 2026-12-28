//! application 集成测试：临时数据目录 + mock 执行器驱动建档、保存、判题、关闭闸门。
//!
//! 真实工具链用例在缺少 `.toolchain/ucrt64`（且未设 `CLEARNER_TOOLCHAIN_DIR`）时会打印
//! 跳过原因并直接返回；跳过不等于通过（CLAUDE.md）。

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use application::shutdown::{abort_shutdown, begin_shutdown, mark_shutdown};
use application::{
    AppServices, SaveCodeRequest, StartJudgeRequest, TaskPhase, UserContext, boot_context,
    bootstrap, check_toolchain, tokio_spawner,
};
use common::{MockExecutor, MockProgram, by_name};
use judge_core::OperationErrorCode;
use judge_core::protocol::{CaseStatus, JudgeEvent, JudgeMode, TaskStatus};
use judge_core::service::{EventCollector, JudgeService, ToolchainConfig};
use serde_json::json;

const PROBLEM: &str = "hello-sum";
const CORRECT_C: &str = "#include <stdio.h>\n\nint main(void) {\n    int a, b;\n    if (scanf(\"%d %d\", &a, &b) != 2) return 1;\n    printf(\"%d\\n\", a + b);\n    return 0;\n}\n";

async fn boot(root: &Path) -> Arc<AppServices> {
    Arc::new(
        bootstrap(root.to_path_buf(), tokio_spawner())
            .await
            .expect("bootstrap 应成功"),
    )
}

async fn create_user(services: &AppServices) -> UserContext {
    let user = services.users.create("测试用户").await.expect("建档应成功");
    UserContext {
        user_id: user.user_id,
        session_id: services.session_id.clone(),
    }
}

fn save_req(source: &str, generation: i64, revision: i64) -> SaveCodeRequest {
    SaveCodeRequest {
        problem_id: PROBLEM.to_string(),
        source: source.to_string(),
        generation,
        revision,
    }
}

fn start_req(source: &str, mode: JudgeMode, generation: i64, revision: i64) -> StartJudgeRequest {
    StartJudgeRequest {
        problem_id: PROBLEM.to_string(),
        mode,
        source: source.to_string(),
        generation,
        revision,
    }
}

/// 按输入计算 a + b 的 mock 学生程序（与内置题期望一致）。
fn sum_program() -> MockProgram {
    MockProgram::computed(|input| {
        let nums: Vec<i64> = String::from_utf8_lossy(input)
            .split_whitespace()
            .filter_map(|t| t.parse().ok())
            .collect();
        let sum = nums.first().copied().unwrap_or(0) + nums.get(1).copied().unwrap_or(0);
        format!("{sum}\n")
    })
}

/// 安装 mock 执行器：`gcc.exe` 编译成功，学生程序按 `run` 脚本。
/// `judge-core` 在编译前检查 `gcc.exe` 文件存在（service.rs），所以在数据根下放一个空文件。
fn install_mock(
    services: &Arc<AppServices>,
    run: impl Fn(usize) -> MockProgram + Send + Sync + 'static,
) -> MockExecutor {
    let gcc = services
        .root
        .join("mock-toolchain")
        .join("bin")
        .join("gcc.exe");
    std::fs::create_dir_all(gcc.parent().expect("父目录")).expect("创建 mock 工具链目录");
    std::fs::write(&gcc, b"").expect("创建 mock gcc.exe");

    let executor = MockExecutor::new(by_name(MockProgram::compile_ok, run));
    let storage = services.storage.clone();
    let factory_executor = executor.clone();
    let factory: application::ServiceFactory = Arc::new(move |user_id: &str| {
        Ok(Arc::new(JudgeService::new(
            Arc::new(factory_executor.clone()),
            ToolchainConfig::with_default_flags(gcc.clone(), application::toolchain::base_env()),
            storage.tmp_root(user_id),
        )))
    });
    services.judges.install_factory(factory, "mock 工具链");
    executor
}

async fn wait_idle(services: &AppServices, ctx: &UserContext) -> judge_core::protocol::JudgeReport {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let current = services.judges.current(ctx).await.expect("current 应成功");
        if current.task.is_none() {
            return current.last_report.expect("空闲时应保留上一份报告");
        }
        assert!(Instant::now() < deadline, "等待判题结束超时");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn wait_phase(services: &AppServices, ctx: &UserContext, phase: TaskPhase) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let current = services.judges.current(ctx).await.expect("current 应成功");
        if current.task.is_some_and(|t| t.phase == phase) {
            return;
        }
        assert!(Instant::now() < deadline, "等待阶段 {phase:?} 超时");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn code_file(root: &Path, user_id: &str) -> PathBuf {
    root.join("users")
        .join(user_id)
        .join("code")
        .join(PROBLEM)
        .join("main.c")
}

// ------------------------------------------------------------------ 启动与建档

#[tokio::test]
async fn fresh_data_dir_needs_profile_then_user_creation_clears_it() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;

    let context = boot_context(&services, "0.1.0")
        .await
        .expect("boot_context");
    assert!(context.needs_profile);
    assert!(context.user.is_none());
    assert_eq!(context.last_shutdown_clean, None);
    assert_eq!(context.problem_ids, vec![PROBLEM.to_string()]);
    assert_eq!(
        context.toolchain.state,
        application::ToolchainState::Checking
    );
    assert_eq!(context.data_dir, temp.path().to_string_lossy());

    // camelCase 形状是前端手写镜像的依据。
    let json = serde_json::to_value(&context).expect("序列化");
    assert!(json.get("needsProfile").is_some());
    assert!(json.get("sessionId").is_some());

    let ctx = create_user(&services).await;
    let context = boot_context(&services, "0.1.0")
        .await
        .expect("boot_context");
    assert!(!context.needs_profile);
    assert_eq!(
        context.user.map(|u| u.display_name),
        Some("测试用户".to_string())
    );

    // 没有保存过：返回模板，generation=1、revision=0。
    let snapshot = services.code.load(&ctx, PROBLEM).await.expect("load_code");
    assert_eq!(snapshot.generation, 1);
    assert_eq!(snapshot.revision, 0);
    assert_eq!(snapshot.source, snapshot.problem.template);
    assert_eq!(snapshot.problem.public_cases.len(), 2);
}

#[tokio::test]
async fn invalid_display_name_is_rejected_with_reason() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let err = services
        .users
        .create("   ")
        .await
        .expect_err("空白名称应被拒绝");
    assert_eq!(err.code, OperationErrorCode::InternalError);
    assert_eq!(err.detail["reason"], "invalid-display-name");

    let long = "很".repeat(application::DISPLAY_NAME_MAX_CHARS + 1);
    let err = services
        .users
        .create(&long)
        .await
        .expect_err("超长名称应被拒绝");
    assert_eq!(err.detail["reason"], "invalid-display-name");
}

// ------------------------------------------------------------------ 保存

#[tokio::test]
async fn reopen_restores_current_user_and_code() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;
    let saved = services
        .code
        .save(&ctx, &save_req("int main(void) { return 0; }\n", 1, 0))
        .await
        .expect("保存");
    assert_eq!((saved.generation, saved.revision), (1, 1));
    mark_shutdown(&services.storage, true)
        .await
        .expect("写关闭标记");

    // 模拟重启：同一数据目录重新 bootstrap，session 变化但用户与代码保留（DAT-002）。
    let services = boot(temp.path()).await;
    assert_eq!(services.startup.last_shutdown_clean, Some(true));
    assert_ne!(services.session_id, ctx.session_id);
    let user = services
        .users
        .current()
        .await
        .expect("current")
        .expect("应有当前用户");
    assert_eq!(user.user_id, ctx.user_id);
    let ctx = UserContext {
        user_id: user.user_id,
        session_id: services.session_id.clone(),
    };
    let snapshot = services.code.load(&ctx, PROBLEM).await.expect("load_code");
    assert_eq!(snapshot.source, "int main(void) { return 0; }\n");
    assert_eq!((snapshot.generation, snapshot.revision), (1, 1));
}

#[tokio::test]
async fn stale_writes_are_rejected_and_file_stays_unchanged() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;
    services
        .code
        .save(&ctx, &save_req("// v1\n", 1, 0))
        .await
        .expect("第一次保存");

    // 仍以为磁盘是 revision 0 的客户端：请求里的 revision 与后端当前值不一致。
    let err = services
        .code
        .save(&ctx, &save_req("// stale\n", 1, 0))
        .await
        .expect_err("旧 revision 应被拒绝");
    assert_eq!(err.code, OperationErrorCode::StaleRevision);
    assert_eq!(err.detail["expectedRevision"], 1);
    assert_eq!(err.detail["actualRevision"], 0);

    let err = services
        .code
        .save(&ctx, &save_req("// stale\n", 2, 1))
        .await
        .expect_err("错误 generation 应被拒绝");
    assert_eq!(err.code, OperationErrorCode::StaleGeneration);
    assert_eq!(err.detail["expectedGeneration"], 1);

    assert_eq!(
        std::fs::read_to_string(code_file(temp.path(), &ctx.user_id)).unwrap(),
        "// v1\n"
    );
    let row = services
        .storage
        .load_code_row(&ctx.user_id, PROBLEM)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.revision, 1);
}

#[tokio::test]
async fn wrong_session_and_oversized_source_are_rejected() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;

    let stranger = UserContext {
        user_id: ctx.user_id.clone(),
        session_id: "not-this-process".to_string(),
    };
    let err = services
        .code
        .load(&stranger, PROBLEM)
        .await
        .expect_err("sessionId 不符");
    assert_eq!(err.code, OperationErrorCode::SessionExpired);

    let mut huge = save_req("", 1, 0);
    huge.source = "x".repeat((2 << 20) + 1);
    let err = services
        .code
        .save(&ctx, &huge)
        .await
        .expect_err("超过 2 MiB");
    assert_eq!(err.code, OperationErrorCode::SourceTooLarge);
    assert_eq!(err.detail["limitBytes"], 2 << 20);
    assert!(
        !code_file(temp.path(), &ctx.user_id).exists(),
        "被拒绝的保存不得落盘"
    );

    let err = services
        .code
        .load(&ctx, "no-such-problem")
        .await
        .expect_err("未知题目");
    assert_eq!(err.code, OperationErrorCode::ContentNotFound);
}

// ------------------------------------------------------------------ 判题（mock 执行器）

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn judge_passes_saves_first_and_injects_memory_limit() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;
    let executor = install_mock(&services, |_| sum_program());
    let events = Arc::new(EventCollector::new());

    let result = services
        .judges
        .start(
            &ctx,
            start_req(CORRECT_C, JudgeMode::Submit, 1, 0),
            events.clone(),
        )
        .await
        .expect("启动判题");
    assert!(result.task_id.starts_with("judge-"));
    assert_eq!(result.code.revision, 1, "判题前保存应推进 revision");
    assert_eq!(
        std::fs::read_to_string(code_file(temp.path(), &ctx.user_id)).unwrap(),
        CORRECT_C,
        "判题前保存写入的是请求里的源码"
    );

    let report = wait_idle(&services, &ctx).await;
    assert_eq!(report.status, TaskStatus::Ac);
    assert_eq!(report.task_id, result.task_id);
    assert_eq!(report.case_results.len(), 4);
    assert!(
        report
            .case_results
            .iter()
            .all(|c| c.status == CaseStatus::Passed)
    );

    // 事件：序号严格递增，终结事件携带同一份报告。
    let all = events.as_ref().clone().into_events();
    assert!(matches!(all[0], JudgeEvent::JudgeStarted { .. }));
    let sequences: Vec<u64> = all.iter().map(JudgeEvent::sequence).collect();
    assert!(sequences.windows(2).all(|w| w[0] < w[1]));
    let Some(JudgeEvent::JudgeFinished { final_report, .. }) = all.last() else {
        panic!("最后一条事件应是 JudgeFinished：{all:?}");
    };
    assert_eq!(final_report, &report);

    // 内存上限只注入到学生程序，编译器不加。
    let specs = executor.specs();
    assert!(
        specs
            .iter()
            .any(|s| s.program.file_name().is_some_and(|n| n == "gcc.exe"))
    );
    for spec in specs
        .iter()
        .filter(|s| s.program.file_name().is_none_or(|n| n != "gcc.exe"))
    {
        assert_eq!(spec.memory_limit_bytes, Some(256 << 20));
    }

    // 公开用例带输入/期望/实际，隐藏用例全部为 None。
    assert_eq!(report.case_results[0].stdout.as_deref(), Some("3\n"));
    assert!(report.case_results[0].expected.is_some());
    for hidden in report.case_results.iter().filter(|c| !c.is_public) {
        assert!(hidden.input.is_none() && hidden.expected.is_none() && hidden.stdout.is_none());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wrong_answer_stops_submit_at_first_failure() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;
    install_mock(&services, |n| {
        if n == 1 {
            sum_program()
        } else {
            MockProgram::runs(0, "999\n")
        }
    });

    let result = services
        .judges
        .start(
            &ctx,
            start_req(CORRECT_C, JudgeMode::Submit, 1, 0),
            Arc::new(EventCollector::new()),
        )
        .await
        .expect("启动判题");
    let report = wait_idle(&services, &ctx).await;
    assert_eq!(report.status, TaskStatus::Wa);
    assert_eq!(report.failed_case_number, Some(2));
    assert_eq!(report.case_results[1].status, CaseStatus::Wa);
    assert!(
        report.case_results[2..]
            .iter()
            .all(|c| c.status == CaseStatus::Skipped)
    );

    // current() 在空闲时给出上一份报告。
    let current = services.judges.current(&ctx).await.unwrap();
    assert!(current.task.is_none());
    assert_eq!(current.last_report.map(|r| r.task_id), Some(result.task_id));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hang_is_cancelled_and_second_start_is_task_in_progress() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;
    install_mock(&services, |_| MockProgram::hangs());
    let events = Arc::new(EventCollector::new());

    let result = services
        .judges
        .start(
            &ctx,
            start_req(CORRECT_C, JudgeMode::Run, 1, 0),
            events.clone(),
        )
        .await
        .expect("启动判题");
    wait_phase(&services, &ctx, TaskPhase::Running).await;

    let err = services
        .judges
        .start(
            &ctx,
            start_req(CORRECT_C, JudgeMode::Run, 1, 1),
            events.clone(),
        )
        .await
        .expect_err("单任务：第二次启动应被拒绝");
    assert_eq!(err.code, OperationErrorCode::TaskInProgress);
    assert_eq!(err.detail["taskId"], result.task_id.as_str());

    // 判题前保存已被推进到 revision 1；第二次启动不得再推进。
    let row = services
        .storage
        .load_code_row(&ctx.user_id, PROBLEM)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.revision, 1);

    assert_eq!(
        services.judges.cancel(&ctx, "judge-unknown").await.unwrap(),
        application::CancelOutcome::NotRunning
    );
    assert_eq!(
        services.judges.cancel(&ctx, &result.task_id).await.unwrap(),
        application::CancelOutcome::Cancelled
    );
    let report = wait_idle(&services, &ctx).await;
    assert_eq!(report.status, TaskStatus::Cancelled);
    assert_eq!(
        services.judges.cancel(&ctx, &result.task_id).await.unwrap(),
        application::CancelOutcome::NotRunning
    );

    // 取消后可以再次判题。
    install_mock(&services, |_| sum_program());
    services
        .judges
        .start(
            &ctx,
            start_req(CORRECT_C, JudgeMode::Run, 1, 1),
            events.clone(),
        )
        .await
        .expect("取消后再次启动");
    assert_eq!(
        wait_idle(&services, &ctx).await.status,
        TaskStatus::PublicPassed
    );
}

#[tokio::test]
async fn judge_validation_failures_never_start_nor_save() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;

    // 工具链未就绪：TOOLCHAIN_UNAVAILABLE，且不保存。
    let err = services
        .judges
        .start(
            &ctx,
            start_req(CORRECT_C, JudgeMode::Run, 1, 0),
            Arc::new(EventCollector::new()),
        )
        .await
        .expect_err("没有工厂时应拒绝");
    assert_eq!(err.code, OperationErrorCode::ToolchainUnavailable);
    assert!(
        services
            .storage
            .load_code_row(&ctx.user_id, PROBLEM)
            .await
            .unwrap()
            .is_none()
    );

    install_mock(&services, |_| sum_program());

    let err = services
        .judges
        .start(
            &ctx,
            start_req(&"x".repeat(65 << 10), JudgeMode::Run, 1, 0),
            Arc::new(EventCollector::new()),
        )
        .await
        .expect_err("超过 64 KiB 应被拒绝");
    assert_eq!(err.code, OperationErrorCode::SourceJudgeLimit);
    assert!(
        services
            .storage
            .load_code_row(&ctx.user_id, PROBLEM)
            .await
            .unwrap()
            .is_none()
    );

    let err = services
        .judges
        .start(
            &ctx,
            start_req(CORRECT_C, JudgeMode::Run, 1, 7),
            Arc::new(EventCollector::new()),
        )
        .await
        .expect_err("陈旧 revision 应被拒绝");
    assert_eq!(err.code, OperationErrorCode::StaleRevision);
    assert!(services.judges.current(&ctx).await.unwrap().task.is_none());
}

// ------------------------------------------------------------------ 关闭闸门与启动清扫

#[tokio::test]
async fn shutdown_gate_rejects_requests_until_aborted() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;

    let report = begin_shutdown(&services).await;
    assert_eq!(report.cancelled_task_id, None);
    assert!(!report.timed_out);

    let err = services
        .code
        .save(&ctx, &save_req("// x\n", 1, 0))
        .await
        .expect_err("关闭中不得保存");
    assert_eq!(err.code, OperationErrorCode::InternalError);
    assert_eq!(err.detail["reason"], "shutting-down");
    let err = services
        .judges
        .start(
            &ctx,
            start_req(CORRECT_C, JudgeMode::Run, 1, 0),
            Arc::new(EventCollector::new()),
        )
        .await
        .expect_err("关闭中不得判题");
    assert_eq!(err.detail["reason"], "shutting-down");

    abort_shutdown(&services);
    services
        .code
        .save(&ctx, &save_req("// x\n", 1, 0))
        .await
        .expect("中止关闭后可保存");
}

#[tokio::test]
async fn startup_sweep_cleans_tmp_and_ignores_foreign_pending_paths() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;

    let stale_task_dir = services.storage.tmp_root(&ctx.user_id).join("judge-stale");
    std::fs::create_dir_all(&stale_task_dir).expect("创建残留任务目录");
    std::fs::write(stale_task_dir.join("main.c"), b"x").expect("写残留文件");
    let outside = temp.path().join("outside").join("keep");
    std::fs::create_dir_all(&outside).expect("创建外部目录");
    services
        .storage
        .add_pending_cleanup(&outside, Some(4242))
        .await
        .expect("登记一个不在 tmp 下的路径");

    let services = boot(temp.path()).await;
    assert_eq!(services.startup.tmp_dirs_removed, 1);
    assert!(!stale_task_dir.exists());
    assert!(outside.exists(), "tmp 之外的路径不得被删除");
    assert_eq!(services.startup.pending_cleanup_handled, 1);
    assert!(
        services
            .startup
            .warnings
            .iter()
            .any(|w| w.contains("不在 tmp 下"))
    );
    assert!(
        services
            .storage
            .drain_pending_cleanup()
            .await
            .unwrap()
            .is_empty(),
        "登记只消费一次"
    );

    let context = boot_context(&services, "0.1.0").await.unwrap();
    assert_eq!(context.startup_warnings.len(), 1);
    assert_eq!(json!(context).get("lastShutdownClean"), Some(&json!(null)));
}

// ------------------------------------------------------------------ 真实工具链（缺省跳过）

fn real_toolchain_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(application::toolchain::TOOLCHAIN_ENV) {
        let dir = PathBuf::from(dir);
        return application::toolchain::looks_like_toolchain(&dir).then_some(dir);
    }
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = repo.join(".toolchain").join("ucrt64");
    application::toolchain::looks_like_toolchain(&dir).then_some(dir)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_toolchain_judges_hello_sum() {
    let Some(dir) = real_toolchain_dir() else {
        eprintln!(
            "跳过：未找到 .toolchain/ucrt64 且未设置 CLEARNER_TOOLCHAIN_DIR（跳过不等于通过）"
        );
        return;
    };
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;

    let status = check_toolchain(&services);
    assert_eq!(
        status.state,
        application::ToolchainState::Ready,
        "{}",
        status.summary
    );
    let located = PathBuf::from(status.dir.expect("就绪时应给出目录"));
    assert!(located.to_string_lossy().contains("ucrt64"));
    assert_eq!(
        std::path::absolute(&located).unwrap(),
        std::path::absolute(&dir).unwrap()
    );

    services
        .judges
        .start(
            &ctx,
            start_req(CORRECT_C, JudgeMode::Submit, 1, 0),
            Arc::new(EventCollector::new()),
        )
        .await
        .expect("启动判题");
    assert_eq!(wait_idle(&services, &ctx).await.status, TaskStatus::Ac);

    let wrong = CORRECT_C.replace("a + b", "a * b");
    services
        .judges
        .start(
            &ctx,
            start_req(&wrong, JudgeMode::Submit, 1, 1),
            Arc::new(EventCollector::new()),
        )
        .await
        .expect("启动判题");
    let report = wait_idle(&services, &ctx).await;
    assert_eq!(report.status, TaskStatus::Wa);
    assert_eq!(report.failed_case_number, Some(1));

    let broken = "int main(void) { return 0;\n";
    services
        .judges
        .start(
            &ctx,
            start_req(broken, JudgeMode::Run, 1, 2),
            Arc::new(EventCollector::new()),
        )
        .await
        .expect("启动判题");
    let report = wait_idle(&services, &ctx).await;
    assert_eq!(report.status, TaskStatus::Ce);
    assert!(!report.compile_diagnostics.is_empty());

    // 任务目录在判题结束后已被清理。
    // 任务目录在判题结束后已被清理。
    let task_root = services.storage.tmp_root(&ctx.user_id);
    let leftovers: Vec<_> = std::fs::read_dir(&task_root)
        .map(|entries| entries.filter_map(Result::ok).collect())
        .unwrap_or_default();
    assert!(leftovers.is_empty(), "任务目录应已清理：{leftovers:?}");
}

#[tokio::test]
async fn judge_manager_reports_toolchain_missing_without_factory() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    services
        .judges
        .set_toolchain_missing(application::ToolchainStatus {
            state: application::ToolchainState::Missing,
            summary: "未找到 GCC".to_string(),
            dir: None,
        });
    assert_eq!(
        services.judges.toolchain_status().state,
        application::ToolchainState::Missing
    );
    let ctx = create_user(&services).await;
    let err = services
        .judges
        .start(
            &ctx,
            start_req(CORRECT_C, JudgeMode::Run, 1, 0),
            Arc::new(EventCollector::new()),
        )
        .await
        .expect_err("工具链缺失时不得启动");
    assert_eq!(err.code, OperationErrorCode::ToolchainUnavailable);
    assert_eq!(err.message, "未找到 GCC");
}
