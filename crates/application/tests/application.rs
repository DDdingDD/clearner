//! application 集成测试：临时数据目录 + mock 执行器驱动建档、保存、判题、摘要落库、关闭闸门。
//!
//! 内容来自仓库 `content/`（阶段 1a 的真实内容包）；真实工具链用例在缺少 `.toolchain/ucrt64`
//!（且未设 `CLEARNER_TOOLCHAIN_DIR`）时会打印跳过原因并直接返回；跳过不等于通过（CLAUDE.md）。

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use application::shutdown::{abort_shutdown, begin_shutdown, mark_shutdown};
use application::{
    AppServices, CompletionFilter, FONT_SIZE_DEFAULT, FONT_SIZE_MAX, FONT_SIZE_MIN, LessonNode,
    LessonStatus, ProblemFilter, RecommendedItem, ResetCodeResult, SaveCodeRequest, SettingsPatch,
    StartJudgeRequest, TaskPhase, TutorialProgressResult, TutorialProgressUpdate, UserContext,
    UserSettings, boot_context, bootstrap, check_toolchain, load_content, repo_content_dir,
    tokio_spawner,
};
use common::{MockExecutor, MockProgram, by_name};
use content::ProblemType;
use judge_core::OperationErrorCode;
use judge_core::protocol::{CaseStatus, JudgeEvent, JudgeMode, TaskStatus};
use judge_core::service::{EventCollector, JudgeService, ToolchainConfig};
use serde_json::json;
use storage::{Completion, NewSubmission};

/// 小单元 `input-arithmetic` 的练习：读两个整数输出其和。
const PROBLEM: &str = "sum-two-numbers";
const CORRECT_C: &str = "#include <stdio.h>\n\nint main(void) {\n    int a, b;\n    if (scanf(\"%d %d\", &a, &b) != 2) return 1;\n    printf(\"%d\\n\", a + b);\n    return 0;\n}\n";

fn repo_content() -> Arc<content::ContentPack> {
    Arc::new(load_content(&repo_content_dir()).expect("仓库内容包应能加载"))
}

async fn boot(root: &Path) -> Arc<AppServices> {
    Arc::new(
        bootstrap(root.to_path_buf(), repo_content(), tokio_spawner())
            .await
            .expect("bootstrap 应成功"),
    )
}

async fn create_user(services: &AppServices) -> UserContext {
    let user = services.users.create("测试用户").await.expect("建档应成功");
    UserContext {
        user_id: user.user_id,
        session_id: services.session_id(),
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

/// 按输入计算 a + b 的 mock 学生程序（与 `sum-two-numbers` 期望一致）。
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

async fn judge_to_completion(
    services: &Arc<AppServices>,
    ctx: &UserContext,
    source: &str,
    mode: JudgeMode,
    generation: i64,
    revision: i64,
) -> (String, judge_core::protocol::JudgeReport) {
    let started = services
        .judges
        .start(
            ctx,
            start_req(source, mode, generation, revision),
            Arc::new(EventCollector::new()),
        )
        .await
        .expect("启动判题");
    let report = wait_idle(services, ctx).await;
    (started.task_id, report)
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
    assert_eq!(context.content_version, "2026.12.1");
    assert_eq!(
        context.toolchain.state,
        application::ToolchainState::Checking
    );
    assert_eq!(context.data_dir, temp.path().to_string_lossy());

    // camelCase 形状是前端手写镜像的依据；题面 / 题目 ID 不再随 BootContext 下发。
    let json = serde_json::to_value(&context).expect("序列化");
    assert!(json.get("needsProfile").is_some());
    assert!(json.get("sessionId").is_some());
    assert!(json.get("contentVersion").is_some());
    assert!(json.get("problemIds").is_none());

    let ctx = create_user(&services).await;
    let context = boot_context(&services, "0.1.0")
        .await
        .expect("boot_context");
    assert!(!context.needs_profile);
    assert_eq!(
        context.user.map(|u| u.display_name),
        Some("测试用户".to_string())
    );

    // 没有保存过：返回模板，generation=1、revision=0；题面不随 load_code 下发。
    let snapshot = services.code.load(&ctx, PROBLEM).await.expect("load_code");
    assert_eq!(snapshot.problem_id, PROBLEM);
    assert_eq!(snapshot.generation, 1);
    assert_eq!(snapshot.revision, 0);
    assert_eq!(
        snapshot.source,
        services.content.problem(PROBLEM).unwrap().template
    );
    let json = serde_json::to_value(&snapshot).expect("序列化");
    assert!(json.get("problem").is_none(), "CodeSnapshot 只含代码三元组");
    assert!(json.get("problemId").is_some());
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

// ------------------------------------------------------------------ 保存与重置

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
    assert_eq!(saved.content_version, "2026.12.1");
    mark_shutdown(&services.storage, true)
        .await
        .expect("写关闭标记");

    // 模拟重启：同一数据目录重新 bootstrap，session 变化但用户与代码保留（DAT-002）。
    let services = boot(temp.path()).await;
    assert_eq!(services.startup.last_shutdown_clean, Some(true));
    assert_ne!(services.session_id(), ctx.session_id);
    let user = services
        .users
        .current()
        .await
        .expect("current")
        .expect("应有当前用户");
    assert_eq!(user.user_id, ctx.user_id);
    let ctx = UserContext {
        user_id: user.user_id,
        session_id: services.session_id(),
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
    let err = services
        .problems
        .get(&stranger, PROBLEM)
        .await
        .expect_err("查询服务同样校验身份");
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

#[tokio::test]
async fn reset_code_restores_template_bumps_generation_and_keeps_completion() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;
    install_mock(&services, |_| sum_program());
    let template = services.content.problem(PROBLEM).unwrap().template.clone();

    // 先完成一次提交，确保重置不碰完成事实（RST-008）。
    let (_, report) =
        judge_to_completion(&services, &ctx, CORRECT_C, JudgeMode::Submit, 1, 0).await;
    assert_eq!(report.status, TaskStatus::Ac);

    let ResetCodeResult {
        row,
        template: returned,
    } = services.code.reset(&ctx, PROBLEM, 1).await.expect("重置");
    assert_eq!(returned, template);
    assert_eq!((row.generation, row.revision), (2, 1));
    assert_eq!(
        std::fs::read_to_string(code_file(temp.path(), &ctx.user_id)).unwrap(),
        template
    );

    // 仍以为 generation=1 的旧页面：保存、判题、再次重置都被拒绝，文件不变。
    let err = services
        .code
        .save(&ctx, &save_req("// old page\n", 1, 1))
        .await
        .expect_err("旧 generation 保存应被拒绝");
    assert_eq!(err.code, OperationErrorCode::StaleGeneration);
    assert_eq!(err.detail["expectedGeneration"], 2);
    let err = services
        .judges
        .start(
            &ctx,
            start_req(CORRECT_C, JudgeMode::Run, 1, 1),
            Arc::new(EventCollector::new()),
        )
        .await
        .expect_err("旧 generation 判题应被拒绝");
    assert_eq!(err.code, OperationErrorCode::StaleGeneration);
    let err = services
        .code
        .reset(&ctx, PROBLEM, 1)
        .await
        .expect_err("旧 generation 重置应被拒绝");
    assert_eq!(err.code, OperationErrorCode::StaleGeneration);

    let progress = services.storage.progress_rows(&ctx.user_id).await.unwrap();
    assert_eq!(progress.len(), 1);
    assert!(progress[0].completed_at.is_some());
    assert_eq!(
        progress[0].completed_content_version.as_deref(),
        Some("2026.12.1")
    );

    // 新 generation 上一切照常。
    let saved = services
        .code
        .save(&ctx, &save_req("// new page\n", 2, 1))
        .await
        .expect("新 generation 保存");
    assert_eq!((saved.generation, saved.revision), (2, 2));
    let err = services
        .code
        .reset(&ctx, "no-such-problem", 2)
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
    assert_eq!(report.content_version, "2026.12.1");
    let problem = services.content.problem(PROBLEM).unwrap();
    assert_eq!(
        report.case_results.len(),
        problem.public_cases.len() + problem.hidden_cases.len()
    );
    assert!(
        report
            .case_results
            .iter()
            .all(|c| c.status == CaseStatus::Passed)
    );
    assert!(report.persisted, "摘要落库成功后置位");

    // 事件：序号严格递增，终结事件携带同一份报告（含 persisted=true），且恰好一条 JudgeFinished。
    let all = events.as_ref().clone().into_events();
    assert!(matches!(all[0], JudgeEvent::JudgeStarted { .. }));
    let sequences: Vec<u64> = all.iter().map(JudgeEvent::sequence).collect();
    assert!(sequences.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(
        all.iter()
            .filter(|e| matches!(e, JudgeEvent::JudgeFinished { .. }))
            .count(),
        1
    );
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
    assert_eq!(
        report.case_results[..problem.public_cases.len()]
            .iter()
            .filter(|c| c.is_public)
            .count(),
        problem.public_cases.len()
    );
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
    assert!(!services.judges.is_idle().await);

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
    assert!(services.judges.is_idle().await);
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

    let err = services
        .judges
        .start(
            &ctx,
            StartJudgeRequest {
                problem_id: "no-such-problem".to_string(),
                ..start_req(CORRECT_C, JudgeMode::Run, 1, 0)
            },
            Arc::new(EventCollector::new()),
        )
        .await
        .expect_err("未知题目");
    assert_eq!(err.code, OperationErrorCode::ContentNotFound);
}

// ------------------------------------------------------------------ 摘要落库与结果查询

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn submission_summaries_are_recorded_and_completion_only_for_submit_ac() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;
    install_mock(&services, |_| sum_program());

    // RUN 全通过：有摘要，但没有完成事实（JDG-009）。
    let (run_task, run_report) =
        judge_to_completion(&services, &ctx, CORRECT_C, JudgeMode::Run, 1, 0).await;
    assert_eq!(run_report.status, TaskStatus::PublicPassed);
    assert!(run_report.persisted);
    let progress = services.storage.progress_rows(&ctx.user_id).await.unwrap();
    assert_eq!(progress[0].completed_at, None);
    assert_eq!(progress[0].last_task_id.as_deref(), Some(run_task.as_str()));

    // SUBMIT AC：完成事实写入，last_task_id 跟随最新任务。
    let (submit_task, submit_report) =
        judge_to_completion(&services, &ctx, CORRECT_C, JudgeMode::Submit, 1, 1).await;
    assert_eq!(submit_report.status, TaskStatus::Ac);
    let progress = services.storage.progress_rows(&ctx.user_id).await.unwrap();
    assert_eq!(
        progress[0].last_task_id.as_deref(),
        Some(submit_task.as_str())
    );
    assert!(progress[0].completed_at.is_some());
    assert_eq!(
        progress[0].completed_content_version.as_deref(),
        Some("2026.12.1")
    );

    // 摘要是任务级的：只有状态、失败号、限制时刻、耗时；绝无用例 I/O。
    let summaries = services
        .storage
        .list_submissions(&ctx.user_id, PROBLEM)
        .await
        .unwrap();
    assert_eq!(summaries.len(), 2);
    assert_eq!(summaries[0].task_id, submit_task);
    assert_eq!(summaries[0].status, TaskStatus::Ac);
    assert_eq!(summaries[1].task_id, run_task);
    assert_eq!(summaries[1].mode, JudgeMode::Run);
    let json = serde_json::to_string(&summaries).unwrap();
    for key in ["caseResults", "expected", "stdout", "input", "source"] {
        assert!(
            !json.contains(&format!("\"{key}\"")),
            "{key} 不得出现在摘要里"
        );
    }
}

/// 先 RUN 一次再 SUBMIT 一次（都通过），返回两个任务 ID。
async fn run_then_submit(services: &Arc<AppServices>, ctx: &UserContext) -> (String, String) {
    let (run_task, run_report) =
        judge_to_completion(services, ctx, CORRECT_C, JudgeMode::Run, 1, 0).await;
    let (submit_task, submit_report) =
        judge_to_completion(services, ctx, CORRECT_C, JudgeMode::Submit, 1, 1).await;
    assert_eq!(run_report.status, TaskStatus::PublicPassed);
    assert_eq!(submit_report.status, TaskStatus::Ac);
    (run_task, submit_task)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn get_judge_result_gives_report_for_latest_summary_for_older_and_none_for_strangers() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;
    install_mock(&services, |_| sum_program());
    let (run_task, submit_task) = run_then_submit(&services, &ctx).await;

    // 最近任务给完整报告 + 摘要；较早任务只有摘要；陌生人 None。
    let recent = services
        .judges
        .result(&ctx, &submit_task)
        .await
        .unwrap()
        .expect("最近任务应有结果");
    assert_eq!(recent.problem_id, PROBLEM);
    assert_eq!(
        recent.report.as_ref().map(|r| r.task_id.as_str()),
        Some(submit_task.as_str())
    );
    assert_eq!(
        recent.summary.as_ref().map(|s| s.task_id.as_str()),
        Some(submit_task.as_str())
    );

    let older = services
        .judges
        .result(&ctx, &run_task)
        .await
        .unwrap()
        .expect("较早任务应返回摘要");
    assert!(older.report.is_none(), "只有最近一次任务保留完整报告");
    assert_eq!(
        older.summary.map(|s| s.status),
        Some(TaskStatus::PublicPassed)
    );

    let other = create_user(&services).await;
    assert!(
        services
            .judges
            .result(&other, &submit_task)
            .await
            .unwrap()
            .is_none(),
        "他人任务不可见"
    );
    assert!(
        services
            .judges
            .result(&ctx, "judge-nope")
            .await
            .unwrap()
            .is_none()
    );

    // 重启后：内存报告消失，摘要仍可查（架构 §8.1）。
    // （刚才建档 `other` 已把当前用户切走，所以这里按原 userId 构造上下文。）
    let services = boot(temp.path()).await;
    let ctx = UserContext {
        user_id: ctx.user_id.clone(),
        session_id: services.session_id(),
    };
    let after_restart = services
        .judges
        .result(&ctx, &submit_task)
        .await
        .unwrap()
        .expect("重启后仍有摘要");
    assert!(after_restart.report.is_none());
    assert_eq!(
        after_restart.summary.map(|s| s.status),
        Some(TaskStatus::Ac)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn active_task_reports_empty_result_and_storage_failure_keeps_report_with_persisted_false() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;
    install_mock(&services, |_| MockProgram::hangs());
    let events = Arc::new(EventCollector::new());

    let started = services
        .judges
        .start(
            &ctx,
            start_req(CORRECT_C, JudgeMode::Run, 1, 0),
            events.clone(),
        )
        .await
        .expect("启动判题");
    wait_phase(&services, &ctx, TaskPhase::Running).await;
    let active = services
        .judges
        .result(&ctx, &started.task_id)
        .await
        .unwrap()
        .expect("活动任务应可查询");
    assert!(active.report.is_none() && active.summary.is_none());
    assert_eq!(active.problem_id, PROBLEM);

    // 判题进行中把数据库关掉：摘要写不进去，但结果照常下发且 persisted=false（架构 §8.3）。
    // 关闭流程不查身份（只碰内存状态），所以用 begin_shutdown 触发取消。
    services.storage.pool().close().await;
    let shutdown = begin_shutdown(&services).await;
    assert_eq!(
        shutdown.cancelled_task_id.as_deref(),
        Some(started.task_id.as_str())
    );
    assert!(!shutdown.timed_out);

    let deadline = Instant::now() + Duration::from_secs(10);
    let report = loop {
        let all = events.as_ref().clone().into_events();
        if let Some(JudgeEvent::JudgeFinished { final_report, .. }) = all.last() {
            break final_report.clone();
        }
        assert!(Instant::now() < deadline, "等待收尾超时");
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(report.status, TaskStatus::Cancelled);
    assert!(
        !report.persisted,
        "摘要写不进去时结果仍下发，只是标 persisted=false"
    );
}

// ------------------------------------------------------------------ 练习查询

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn problem_list_filters_by_lesson_type_and_completion() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;
    install_mock(&services, |_| sum_program());

    let all = services
        .problems
        .list(&ctx, &ProblemFilter::default())
        .await
        .unwrap();
    assert_eq!(all.len(), services.content.ordered_problem_ids().len());
    assert_eq!(all[0].problem_id, "hello-clearner", "按学习路径顺序");
    assert!(
        all.iter()
            .all(|item| !item.completed && !item.content_updated)
    );
    assert_eq!(all.iter().filter(|i| i.lesson_id.is_none()).count(), 12);

    let lesson = services
        .problems
        .list(
            &ctx,
            &ProblemFilter {
                lesson_id: Some("input-arithmetic".to_string()),
                ..ProblemFilter::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        lesson
            .iter()
            .map(|i| i.problem_id.as_str())
            .collect::<Vec<_>>(),
        vec![PROBLEM]
    );

    let comprehensive = services
        .problems
        .list(
            &ctx,
            &ProblemFilter {
                problem_type: Some(ProblemType::UnitComprehensive),
                ..ProblemFilter::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(comprehensive.len(), 12);
    assert!(comprehensive.iter().all(|i| i.lesson_id.is_none()));

    let err = services
        .problems
        .list(
            &ctx,
            &ProblemFilter {
                unit_id: Some("no-unit".to_string()),
                ..ProblemFilter::default()
            },
        )
        .await
        .expect_err("未知 unitId 不是空列表");
    assert_eq!(err.code, OperationErrorCode::ContentNotFound);

    // 完成一道题后，状态筛选生效，且列表项带完成标记。
    judge_to_completion(&services, &ctx, CORRECT_C, JudgeMode::Submit, 1, 0).await;
    let completed = services
        .problems
        .list(
            &ctx,
            &ProblemFilter {
                status: Some(CompletionFilter::Completed),
                ..ProblemFilter::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        completed
            .iter()
            .map(|i| i.problem_id.as_str())
            .collect::<Vec<_>>(),
        vec![PROBLEM]
    );
    assert!(completed[0].completed);
    let not_completed = services
        .problems
        .list(
            &ctx,
            &ProblemFilter {
                status: Some(CompletionFilter::NotCompleted),
                ..ProblemFilter::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(not_completed.len(), all.len() - 1);
}

#[tokio::test]
async fn content_reorganization_preserves_old_code_and_completion() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;
    let old_problems = [
        "hello-again",
        "sum-two-numbers",
        "pass-or-fail",
        "arithmetic-expression",
        "mini-calculator",
        "bmi-report",
    ];

    // 用存储层公开接口构造扩充前的数据副本：六个 problemId 不变，内容版本仍为 2026.12。
    for problem_id in old_problems {
        services
            .storage
            .save_code(
                &ctx.user_id,
                problem_id,
                &format!("// old {problem_id}\n"),
                1,
                1,
                "2026.12",
            )
            .await
            .expect("写入旧代码");
    }
    services
        .storage
        .record_submission(
            &ctx.user_id,
            &NewSubmission {
                task_id: "old-mini-calculator-ac".to_string(),
                problem_id: "mini-calculator".to_string(),
                content_version: "2026.12".to_string(),
                mode: JudgeMode::Submit,
                status: TaskStatus::Ac,
                failed_case_number: None,
                limit_event_at_ms: None,
                duration_ms: 12,
            },
            Some(&Completion {
                completed_at: "2026-12-28T00:00:00Z".to_string(),
                content_version: "2026.12".to_string(),
            }),
        )
        .await
        .expect("写入旧完成事实");
    drop(services);

    // 重排单元、升级内容版本并重启后，代码逐字保留；旧 AC 只显示内容已更新。
    let services = boot(temp.path()).await;
    let user = services.users.current().await.unwrap().expect("旧用户仍在");
    let ctx = UserContext {
        user_id: user.user_id,
        session_id: services.session_id(),
    };
    for problem_id in old_problems {
        let snapshot = services
            .code
            .load(&ctx, problem_id)
            .await
            .expect("读取旧代码");
        assert_eq!(snapshot.source, format!("// old {problem_id}\n"));
        assert_eq!((snapshot.generation, snapshot.revision), (1, 1));
        let row = services
            .storage
            .load_code_row(&ctx.user_id, problem_id)
            .await
            .unwrap()
            .expect("旧代码行仍在");
        assert_eq!(row.content_version, "2026.12");
    }

    let list = services
        .problems
        .list(&ctx, &ProblemFilter::default())
        .await
        .unwrap();
    let mini = list
        .iter()
        .find(|item| item.problem_id == "mini-calculator")
        .expect("旧综合题已改为 switch 小课练习");
    assert_eq!(mini.lesson_id.as_deref(), Some("switch-branch"));
    assert!(mini.completed, "改为 LESSON 不得撤销旧 AC");
    assert!(mini.content_updated);
    assert_eq!(list.iter().filter(|item| item.completed).count(), 1);
    assert_eq!(list.iter().filter(|item| item.content_updated).count(), 1);
    let progress = services.storage.progress_rows(&ctx.user_id).await.unwrap();
    let mini = progress
        .iter()
        .find(|row| row.problem_id == "mini-calculator")
        .expect("旧进度行仍在");
    assert_eq!(mini.completed_at.as_deref(), Some("2026-12-28T00:00:00Z"));
    assert_eq!(mini.completed_content_version.as_deref(), Some("2026.12"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn problem_detail_never_leaks_hidden_cases_or_solution() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;
    install_mock(&services, |_| sum_program());
    judge_to_completion(&services, &ctx, CORRECT_C, JudgeMode::Submit, 1, 0).await;

    // 题面：公开用例 + 提示 + 模板；序列化里没有隐藏用例与解答。
    let detail = services.problems.get(&ctx, PROBLEM).await.unwrap();
    let problem = services.content.problem(PROBLEM).unwrap();
    assert_eq!(detail.public_cases.len(), problem.public_cases.len());
    assert_eq!(detail.hints, problem.hints);
    assert!(detail.statement.contains("## "));
    assert!(detail.completed);
    assert_eq!(detail.memory_limit_mib, 256);
    let json = serde_json::to_value(&detail).unwrap();
    assert!(json.get("hiddenCases").is_none());
    assert!(json.get("solution").is_none());
    let text = json.to_string();
    for hidden in &problem.hidden_cases {
        assert!(!text.contains(&serde_json::to_string(hidden).unwrap()));
    }

    // 解答单独请求；不改变任何状态。
    let solution = services.problems.solution(&ctx, PROBLEM).await.unwrap();
    assert_eq!(solution.problem_id, PROBLEM);
    assert!(solution.solution.contains("int main"));
    assert_ne!(solution.explanation, "");
    let progress = services.storage.progress_rows(&ctx.user_id).await.unwrap();
    assert_eq!(progress.len(), 1, "查看解答不写进度");

    let err = services
        .problems
        .get(&ctx, "no-such-problem")
        .await
        .expect_err("未知题目");
    assert_eq!(err.code, OperationErrorCode::ContentNotFound);
    let err = services
        .problems
        .solution(&ctx, "no-such-problem")
        .await
        .expect_err("未知题目");
    assert_eq!(err.code, OperationErrorCode::ContentNotFound);
}

#[tokio::test]
async fn content_directory_must_be_intact_to_boot() {
    let temp = tempfile::tempdir().expect("临时目录");
    std::fs::write(
        temp.path().join("manifest.json"),
        "{ \"contentVersion\": \"x\", \"units\": [\"u\"] }",
    )
    .unwrap();
    let err = load_content(temp.path()).expect_err("缺 unit.json 的内容包不得加载");
    assert_eq!(err.code, OperationErrorCode::ContentCorrupt);
    assert!(err.detail["reason"].as_str().unwrap().contains("缺少文件"));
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
        .code
        .reset(&ctx, PROBLEM, 1)
        .await
        .expect_err("关闭中不得重置");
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
async fn real_toolchain_judges_sum_two_numbers() {
    let Some(dir) = real_toolchain_dir() else {
        eprintln!(
            "跳过：未找到 .toolchain/ucrt64 且未设置 CLEARNER_TOOLCHAIN_DIR（跳过不等于通过）"
        );
        return;
    };
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;

    // INS-003 三段：(a) 级定位 + 清单 + 关键文件 → 全新数据目录没有缓存，停在 Checking；
    // (b) 级全量 SHA-256 通过后 Ready（真实工具链 1910 个文件 / 163 MiB，release 下约 1 s，debug 更久）。
    let status = check_toolchain(&services, "test").await;
    assert_eq!(
        status.state,
        application::ToolchainState::Checking,
        "{}",
        status.summary
    );
    let started = Instant::now();
    let status = application::verify_toolchain(&services, "test", &|_| {}).await;
    eprintln!(
        "(b) 级全量校验耗时 {} ms，{} 个文件",
        started.elapsed().as_millis(),
        status.verified.as_ref().map_or(0, |r| r.file_count)
    );
    assert_eq!(
        status.state,
        application::ToolchainState::Ready,
        "{}",
        status.summary
    );
    let record = status.verified.clone().expect("就绪时应有校验记录");
    assert!(record.file_count > 1000);
    assert_eq!(record.app_version, "test");
    assert_eq!(record.lock_sha256.len(), 64);
    let located = PathBuf::from(status.dir.expect("就绪时应给出目录"));
    assert!(located.to_string_lossy().contains("ucrt64"));
    assert_eq!(
        std::path::absolute(&located).unwrap(),
        std::path::absolute(&dir).unwrap()
    );

    // 内容包里的参考解答必须全 AC；模板不得是 CE（content-lint 的同款断言，这里是真实工具链复核）。
    let template = services.content.problem(PROBLEM).unwrap().template.clone();
    let solution = services.content.problem_solution(PROBLEM).unwrap();
    let (_, report) =
        judge_to_completion(&services, &ctx, &solution, JudgeMode::Submit, 1, 0).await;
    assert_eq!(report.status, TaskStatus::Ac, "{report:?}");
    assert!(report.persisted);
    let (_, report) = judge_to_completion(&services, &ctx, &template, JudgeMode::Run, 1, 1).await;
    assert_ne!(report.status, TaskStatus::Ce, "模板不得编译失败");

    let wrong = CORRECT_C.replace("a + b", "a * b");
    let (_, report) = judge_to_completion(&services, &ctx, &wrong, JudgeMode::Submit, 1, 2).await;
    assert_eq!(report.status, TaskStatus::Wa);
    assert_eq!(report.failed_case_number, Some(1));

    let broken = "int main(void) { return 0;\n";
    let (_, report) = judge_to_completion(&services, &ctx, broken, JudgeMode::Run, 1, 3).await;
    assert_eq!(report.status, TaskStatus::Ce);
    assert_ne!(report.compile_diagnostics, [] as [_; 0]);

    // 任务目录在判题结束后已被清理。
    let task_root = services.storage.tmp_root(&ctx.user_id);
    let leftovers: Vec<_> = std::fs::read_dir(&task_root)
        .map(|entries| entries.filter_map(Result::ok).collect())
        .unwrap_or_default();
    assert!(leftovers.is_empty(), "任务目录应已清理：{leftovers:?}");

    // 缓存命中：同版本再查直接 Ready；应用版本变了缓存失效，回到 Checking。
    let again = check_toolchain(&services, "test").await;
    assert_eq!(
        again.state,
        application::ToolchainState::Ready,
        "{}",
        again.summary
    );
    assert_eq!(again.verified, Some(record));
    let upgraded = check_toolchain(&services, "test-next").await;
    assert_eq!(upgraded.state, application::ToolchainState::Checking);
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
            progress: None,
            verified: None,
            detail: None,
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

// ------------------------------------------------------------------ 学习路径 / 教程阅读 / 设置（阶段 1b）

/// 小单元 `input-arithmetic` 的教程（大单元 `formatted-io`），练习即 [`PROBLEM`]。
const TUTORIAL: &str = "scanf-and-arithmetic";
const LESSON: &str = "input-arithmetic";

fn lesson<'a>(path: &'a application::LearningPath, lesson_id: &str) -> &'a LessonNode {
    path.units
        .iter()
        .flat_map(|u| u.lessons.iter())
        .find(|l| l.lesson_id == lesson_id)
        .unwrap_or_else(|| panic!("路径里没有小单元 {lesson_id}"))
}

#[tokio::test]
async fn learning_path_reflects_tutorial_reading_and_submit_ac() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;
    install_mock(&services, |_| sum_program());

    // 空进度：推荐第一个大单元的首个小单元（LRN-014）；input-arithmetic 尚未开始。
    let path = services.learning.path(&ctx).await.expect("learning path");
    assert!(!path.all_completed);
    assert_eq!(
        path.recommended_item,
        Some(RecommendedItem::Lesson {
            lesson_id: "first-program".to_string()
        })
    );
    let input = lesson(&path, LESSON);
    assert_eq!(input.status, LessonStatus::NotStarted);
    assert_eq!(input.tutorial.tutorial_id, TUTORIAL);
    assert!(!input.tutorial.read);
    assert_eq!(input.problems[0].problem_id, PROBLEM);
    assert!(!input.problems[0].completed);
    // 线上形状：推荐项按 type 打标签；尚无成绩的测验节点未通过、成绩为 null。
    let json = serde_json::to_value(&path).expect("序列化");
    assert_eq!(json["recommendedItem"]["type"], "LESSON");
    assert_eq!(json["recommendedItem"]["lessonId"], "first-program");
    let unit = path
        .units
        .iter()
        .find(|u| u.unit_id == "formatted-io")
        .unwrap();
    assert_eq!(unit.status, application::UnitStatus::NotStarted);
    assert_eq!(
        serde_json::to_value(&unit.quiz).unwrap(),
        json!({
            "quizId": "formatted-io-quiz",
            "title": unit.quiz.title,
            "status": "NOT_PASSED",
            "lastScore": null,
            "bestScore": null,
            "totalScore": unit.quiz.total_score,
            "passingScore": unit.quiz.passing_score,
        })
    );

    // 只读教程（LRN-012 的一侧）：小单元 IN_PROGRESS，路径带已读与最近锚点。
    services
        .tutorials
        .update_progress(
            &ctx,
            TUTORIAL,
            &TutorialProgressUpdate {
                read_state: true,
                anchor_id: Some("scanf-basic".to_string()),
            },
        )
        .await
        .expect("标记已读");
    let path = services.learning.path(&ctx).await.expect("learning path");
    let input = lesson(&path, LESSON);
    assert_eq!(input.status, LessonStatus::InProgress);
    assert!(input.tutorial.read);
    assert_eq!(input.tutorial.last_anchor.as_deref(), Some("scanf-basic"));
    assert!(!input.problems[0].completed);

    // SUBMIT + AC（JDG-009）：练习完成 → 小单元 COMPLETED；推荐仍留在本大单元内。
    judge_to_completion(&services, &ctx, CORRECT_C, JudgeMode::Submit, 1, 0).await;
    let path = services.learning.path(&ctx).await.expect("learning path");
    let input = lesson(&path, LESSON);
    assert_eq!(input.status, LessonStatus::Completed);
    assert!(input.problems[0].completed);
    assert!(!input.problems[0].content_updated);
    let unit = path
        .units
        .iter()
        .find(|u| u.unit_id == "formatted-io")
        .unwrap();
    assert_eq!(unit.status, application::UnitStatus::InProgress);
    assert!(matches!(
        path.recommended_item,
        Some(RecommendedItem::Lesson { .. } | RecommendedItem::ComprehensiveProblem { .. })
    ));
}

#[tokio::test]
async fn tutorial_detail_has_headings_markdown_and_lesson_problems() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;

    let record = services.content.tutorial(TUTORIAL).unwrap();
    let detail = services
        .tutorials
        .get(&ctx, TUTORIAL)
        .await
        .expect("tutorial");
    assert_eq!(detail.title, record.meta.title);
    assert_eq!(detail.lesson_id, LESSON);
    assert_eq!(detail.unit_id, "formatted-io");
    assert_eq!(detail.reading_minutes, 7);
    assert!(!detail.read);
    assert_eq!(detail.last_anchor, None);
    assert_eq!(
        detail.markdown,
        services.content.tutorial_markdown(TUTORIAL).unwrap()
    );
    assert_eq!(
        detail
            .headings
            .iter()
            .map(|h| h.anchor.as_str())
            .collect::<Vec<_>>(),
        record.anchors
    );
    assert_eq!(detail.problems.len(), 1);
    assert_eq!(detail.problems[0].problem_id, PROBLEM);
    assert_eq!(detail.content_version, "2026.12.1");
    // 目录 DTO 不带行号，`{#id}` 已从标题文字剥离；教程页不下发解答与隐藏用例。
    let json = serde_json::to_value(&detail).expect("序列化");
    assert!(json["headings"][0].get("line").is_none());
    assert!(!json["headings"][0]["text"].as_str().unwrap().contains("{#"));
    assert!(json.get("solution").is_none() && json.get("hiddenCases").is_none());
    assert!(json.get("lastAnchor").unwrap().is_null());
}

#[tokio::test]
async fn tutorial_progress_round_trip_rejects_unknown_anchor_and_missing_tutorial() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;

    // 只存位置不标已读；回读的是合并后的整行。
    let saved = services
        .tutorials
        .update_progress(
            &ctx,
            TUTORIAL,
            &TutorialProgressUpdate {
                read_state: false,
                anchor_id: Some("types".to_string()),
            },
        )
        .await
        .expect("保存阅读位置");
    assert_eq!(
        saved,
        TutorialProgressResult {
            tutorial_id: TUTORIAL.to_string(),
            read: false,
            last_anchor: Some("types".to_string()),
        }
    );
    // 标记已读但不带锚点：已读升级、位置不动。
    let saved = services
        .tutorials
        .update_progress(
            &ctx,
            TUTORIAL,
            &TutorialProgressUpdate {
                read_state: true,
                anchor_id: None,
            },
        )
        .await
        .expect("标记已读");
    assert!(saved.read);
    assert_eq!(saved.last_anchor.as_deref(), Some("types"));
    let detail = services
        .tutorials
        .get(&ctx, TUTORIAL)
        .await
        .expect("tutorial");
    assert!(detail.read);
    assert_eq!(detail.last_anchor.as_deref(), Some("types"));

    // 未知锚点：内容与请求对不上 → CONTENT_CORRUPT，且不写入。
    let err = services
        .tutorials
        .update_progress(
            &ctx,
            TUTORIAL,
            &TutorialProgressUpdate {
                read_state: false,
                anchor_id: Some("no-such-heading".to_string()),
            },
        )
        .await
        .expect_err("未知锚点");
    assert_eq!(err.code, OperationErrorCode::ContentCorrupt);
    assert_eq!(err.detail["reason"], "unknown-anchor");
    assert_eq!(err.detail["anchorId"], "no-such-heading");
    let detail = services
        .tutorials
        .get(&ctx, TUTORIAL)
        .await
        .expect("tutorial");
    assert_eq!(detail.last_anchor.as_deref(), Some("types"));

    // 不存在的教程是调用方的 bug：CONTENT_NOT_FOUND{field}，不借错误码。
    for err in [
        services
            .tutorials
            .get(&ctx, "no-such-tutorial")
            .await
            .expect_err("不存在"),
        services
            .tutorials
            .update_progress(&ctx, "no-such-tutorial", &TutorialProgressUpdate::default())
            .await
            .expect_err("不存在"),
    ] {
        assert_eq!(err.code, OperationErrorCode::ContentNotFound);
        assert_eq!(err.detail["field"], "tutorialId");
    }
}

#[tokio::test]
async fn learning_progress_and_settings_are_per_user_and_reject_stale_sessions() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let alice = create_user(&services).await;
    let bob_row = services.users.create("第二用户").await.expect("建档");
    let bob = UserContext {
        user_id: bob_row.user_id,
        session_id: services.session_id(),
    };

    services
        .tutorials
        .update_progress(
            &alice,
            TUTORIAL,
            &TutorialProgressUpdate {
                read_state: true,
                anchor_id: None,
            },
        )
        .await
        .expect("标记已读");
    services
        .settings
        .update(
            &alice,
            &SettingsPatch {
                font_size: Some(20),
            },
        )
        .await
        .expect("设置字号");

    // 按用户隔离（DAT-001/008）。
    let path = services.learning.path(&bob).await.expect("bob 的路径");
    assert!(!lesson(&path, LESSON).tutorial.read);
    assert!(!services.tutorials.get(&bob, TUTORIAL).await.unwrap().read);
    assert_eq!(
        services.settings.get(&bob).await.unwrap(),
        UserSettings {
            font_size: FONT_SIZE_DEFAULT
        }
    );

    // 旧 session 的请求一律 SESSION_EXPIRED（架构 §7.3）。
    let stale = UserContext {
        user_id: alice.user_id.clone(),
        session_id: "previous-process".to_string(),
    };
    let err = services
        .learning
        .path(&stale)
        .await
        .expect_err("旧 session");
    assert_eq!(err.code, OperationErrorCode::SessionExpired);
    let err = services
        .tutorials
        .update_progress(&stale, TUTORIAL, &TutorialProgressUpdate::default())
        .await
        .expect_err("旧 session");
    assert_eq!(err.code, OperationErrorCode::SessionExpired);
    let err = services
        .settings
        .update(
            &stale,
            &SettingsPatch {
                font_size: Some(16),
            },
        )
        .await
        .expect_err("旧 session");
    assert_eq!(err.code, OperationErrorCode::SessionExpired);

    // 重开（新 session）：进度与设置都还在。
    drop(services);
    let services = boot(temp.path()).await;
    let alice_again = UserContext {
        user_id: alice.user_id,
        session_id: services.session_id(),
    };
    let path = services
        .learning
        .path(&alice_again)
        .await
        .expect("重开后的路径");
    assert!(lesson(&path, LESSON).tutorial.read);
    assert_eq!(
        services.settings.get(&alice_again).await.unwrap(),
        UserSettings { font_size: 20 }
    );
}

#[tokio::test]
async fn settings_round_trip_validate_range_and_ignore_untouched_keys() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;

    assert_eq!(
        services.settings.get(&ctx).await.unwrap(),
        UserSettings {
            font_size: FONT_SIZE_DEFAULT
        }
    );
    // 空 patch：不改。
    let untouched = services
        .settings
        .update(&ctx, &SettingsPatch::default())
        .await
        .unwrap();
    assert_eq!(untouched.font_size, FONT_SIZE_DEFAULT);

    let out = services
        .settings
        .update(
            &ctx,
            &SettingsPatch {
                font_size: Some(FONT_SIZE_MAX),
            },
        )
        .await
        .unwrap();
    assert_eq!(out.font_size, FONT_SIZE_MAX);
    assert_eq!(serde_json::to_value(out).unwrap(), json!({"fontSize": 28}));

    // 越界（EDT-003 的 12–28）：INTERNAL_ERROR 带 reason，且不写入。
    for bad in [FONT_SIZE_MIN - 1, FONT_SIZE_MAX + 1] {
        let err = services
            .settings
            .update(
                &ctx,
                &SettingsPatch {
                    font_size: Some(bad),
                },
            )
            .await
            .expect_err("越界字号");
        assert_eq!(err.code, OperationErrorCode::InternalError);
        assert_eq!(err.detail["reason"], "invalid-font-size");
        assert_eq!(err.detail["value"], bad);
        assert_eq!(
            services.settings.get(&ctx).await.unwrap().font_size,
            FONT_SIZE_MAX
        );
    }
}

#[tokio::test]
async fn tutorial_progress_write_is_rejected_after_shutdown_begins() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services).await;
    begin_shutdown(&services).await;

    let err = services
        .tutorials
        .update_progress(&ctx, TUTORIAL, &TutorialProgressUpdate::default())
        .await
        .expect_err("关闭中不得写进度");
    assert_eq!(err.detail["reason"], "shutting-down");
    // 只读查询不受闸门影响：关闭握手期间前端仍可渲染。
    services
        .tutorials
        .get(&ctx, TUTORIAL)
        .await
        .expect("读不受闸门限制");
    services.learning.path(&ctx).await.expect("读不受闸门限制");
}
