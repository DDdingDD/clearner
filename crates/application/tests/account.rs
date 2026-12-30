//! 切换用户、清空学习进度、重命名与删除档案的集成测试（SRS USR-005/006、DAT-003/004；
//! 架构 §7.3、§8.1、§9.3、§12.3 #7）：会话轮换、旧上下文失效、判题进行中拒绝、清空后的去重基准与保留项、
//! 删除的级联与目录清理。

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use application::account::{clear_progress, delete_user, rename_user, switch_user};
use application::{
    AppServices, LessonStatus, SaveCodeRequest, SettingsPatch, StartJudgeRequest, TaskPhase,
    TutorialProgressUpdate, UserContext, UserSettings, boot_context, bootstrap, load_content,
    repo_content_dir, tokio_spawner,
};
use common::{MockExecutor, MockProgram, by_name};
use judge_core::OperationErrorCode;
use judge_core::protocol::{JudgeMode, TaskStatus};
use judge_core::service::{EventCollector, JudgeService, ToolchainConfig};
use serde_json::json;

/// 小单元 `input-arithmetic` 的练习与教程。
const PROBLEM: &str = "sum-two-numbers";
const TUTORIAL: &str = "scanf-and-arithmetic";
const LESSON: &str = "input-arithmetic";
const CORRECT_C: &str = "#include <stdio.h>\n\nint main(void) {\n    int a, b;\n    if (scanf(\"%d %d\", &a, &b) != 2) return 1;\n    printf(\"%d\\n\", a + b);\n    return 0;\n}\n";

async fn boot(root: &Path) -> Arc<AppServices> {
    let content = Arc::new(load_content(&repo_content_dir()).expect("仓库内容包应能加载"));
    Arc::new(
        bootstrap(root.to_path_buf(), content, tokio_spawner())
            .await
            .expect("bootstrap 应成功"),
    )
}

fn ctx_of(services: &AppServices, user_id: &str) -> UserContext {
    UserContext {
        user_id: user_id.to_string(),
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

/// 按输入计算 a + b 的 mock 学生程序。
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

/// 安装 mock 执行器：`gcc.exe` 编译成功，学生程序按 `run` 脚本（与 `tests/application.rs` 同构）。
fn install_mock(
    services: &AppServices,
    run: impl Fn(usize) -> MockProgram + Send + Sync + 'static,
) {
    let gcc = services
        .root
        .join("mock-toolchain")
        .join("bin")
        .join("gcc.exe");
    std::fs::create_dir_all(gcc.parent().expect("父目录")).expect("创建 mock 工具链目录");
    std::fs::write(&gcc, b"").expect("创建 mock gcc.exe");

    let executor = MockExecutor::new(by_name(MockProgram::compile_ok, run));
    let storage = services.storage.clone();
    let factory: application::ServiceFactory = Arc::new(move |user_id: &str| {
        Ok(Arc::new(JudgeService::new(
            Arc::new(executor.clone()),
            ToolchainConfig::with_default_flags(gcc.clone(), application::toolchain::base_env()),
            storage.tmp_root(user_id),
        )))
    });
    services.judges.install_factory(factory, "mock 工具链");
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

// ------------------------------------------------------------------ 切换用户

#[tokio::test]
async fn switch_user_rotates_session_and_rejects_old_context_without_writing() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let alice_row = services.users.create("甲").await.expect("建档");
    let alice_old = ctx_of(&services, &alice_row.user_id);
    services
        .code
        .save(&alice_old, &save_req("// alice\n", 1, 0))
        .await
        .expect("甲保存代码");

    // 建档即切为当前用户；乙拿着与甲相同的进程会话 S0。
    let bob_row = services.users.create("乙").await.expect("建档");
    let bob = ctx_of(&services, &bob_row.user_id);
    assert_eq!(bob.session_id, alice_old.session_id);

    let boot = switch_user(&services, &bob, &alice_row.user_id, "0.1.0")
        .await
        .expect("乙切回甲");
    assert_eq!(boot.session_id, services.session_id());
    assert_ne!(boot.session_id, bob.session_id, "切换后会话必须轮换");
    assert_eq!(
        boot.user.as_ref().map(|u| u.user_id.as_str()),
        Some(alice_row.user_id.as_str())
    );

    // 两个旧上下文都失效：读与写一律 SESSION_EXPIRED，旧页面排队的保存不得落盘（架构 §7.3）。
    for stale in [&bob, &alice_old] {
        let err = services
            .code
            .load(stale, PROBLEM)
            .await
            .expect_err("旧会话读应被拒");
        assert_eq!(err.code, OperationErrorCode::SessionExpired);
        let err = services
            .code
            .save(stale, &save_req("// late\n", 1, 0))
            .await
            .expect_err("旧会话写应被拒");
        assert_eq!(err.code, OperationErrorCode::SessionExpired);
    }
    assert!(
        !code_file(temp.path(), &bob_row.user_id).exists(),
        "被拒绝的保存不得落盘"
    );

    // 带旧会话的切换请求同样被拒，当前用户与会话不变。
    let err = switch_user(&services, &bob, &bob_row.user_id, "0.1.0")
        .await
        .expect_err("旧会话切换应被拒");
    assert_eq!(err.code, OperationErrorCode::SessionExpired);
    assert_eq!(services.session_id(), boot.session_id);

    // 新上下文可用；甲的代码还在。
    let alice = UserContext {
        user_id: alice_row.user_id.clone(),
        session_id: boot.session_id,
    };
    let snapshot = services.code.load(&alice, PROBLEM).await.expect("新会话读");
    assert_eq!(snapshot.source, "// alice\n");
    assert_eq!((snapshot.generation, snapshot.revision), (1, 1));

    // 档案列表按建档顺序。
    let users = services.users.list(&alice).await.expect("列表");
    assert_eq!(
        users
            .iter()
            .map(|u| u.display_name.as_str())
            .collect::<Vec<_>>(),
        ["甲", "乙"]
    );
}

#[tokio::test]
async fn switch_user_returns_full_boot_context_for_new_user() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let alice = services.users.create("甲").await.expect("建档");
    let bob = services.users.create("乙").await.expect("建档");

    let boot = switch_user(
        &services,
        &ctx_of(&services, &bob.user_id),
        &alice.user_id,
        "0.1.0",
    )
    .await
    .expect("切换");
    assert!(!boot.needs_profile);
    assert_eq!(boot.app_version, "0.1.0");
    assert_eq!(boot.data_dir, temp.path().to_string_lossy());
    assert_eq!(boot.content_version, services.content.content_version());
    assert_eq!(boot.session_id, services.session_id());
    assert_eq!(
        boot.user.as_ref().map(|u| u.display_name.as_str()),
        Some("甲")
    );
    // 与 get_boot_context 同一份形状：前端共用 applyBootContext。
    let direct = boot_context(&services, "0.1.0")
        .await
        .expect("boot_context");
    assert_eq!(boot, direct);
    let json = serde_json::to_value(&boot).expect("序列化");
    assert_eq!(
        json["user"],
        json!({ "userId": alice.user_id, "displayName": "甲" })
    );
    assert!(json.get("sessionId").is_some() && json.get("needsProfile").is_some());
}

#[tokio::test]
async fn switch_user_unknown_user_is_content_not_found() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let alice = services.users.create("甲").await.expect("建档");
    let ctx = ctx_of(&services, &alice.user_id);

    let err = switch_user(&services, &ctx, "no-such-user", "0.1.0")
        .await
        .expect_err("不存在的用户");
    assert_eq!(err.code, OperationErrorCode::ContentNotFound);
    assert_eq!(err.detail["field"], "userId");
    assert_eq!(err.detail["value"], "no-such-user");

    // 当前用户与会话都不变。
    assert_eq!(services.session_id(), ctx.session_id);
    assert_eq!(
        services.users.current().await.unwrap().map(|u| u.user_id),
        Some(alice.user_id)
    );
    services
        .code
        .load(&ctx, PROBLEM)
        .await
        .expect("原上下文仍可用");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn switch_user_blocked_while_judge_active() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let alice = services.users.create("甲").await.expect("建档");
    let bob = services.users.create("乙").await.expect("建档");
    let boot = switch_user(
        &services,
        &ctx_of(&services, &bob.user_id),
        &alice.user_id,
        "0.1.0",
    )
    .await
    .expect("切到甲");
    let ctx = UserContext {
        user_id: alice.user_id.clone(),
        session_id: boot.session_id,
    };
    install_mock(&services, |_| MockProgram::hangs());
    let started = services
        .judges
        .start(
            &ctx,
            start_req(CORRECT_C, JudgeMode::Run, 1, 0),
            Arc::new(EventCollector::new()),
        )
        .await
        .expect("启动判题");
    wait_phase(&services, &ctx, TaskPhase::Running).await;

    let err = switch_user(&services, &ctx, &bob.user_id, "0.1.0")
        .await
        .expect_err("判题进行中不得切换");
    assert_eq!(err.code, OperationErrorCode::UserSwitchBlocked);
    assert_eq!(err.detail["reason"], "judge-active");
    // 原上下文照常可用；当前用户与会话不变。
    assert_eq!(services.session_id(), ctx.session_id);
    assert_eq!(
        services.users.current().await.unwrap().map(|u| u.user_id),
        Some(alice.user_id.clone())
    );
    services
        .code
        .load(&ctx, PROBLEM)
        .await
        .expect("原上下文仍可用");

    // 取消并等任务终态落库后才能切换（架构 §9.3 #4）。
    services
        .judges
        .cancel(&ctx, &started.task_id)
        .await
        .expect("取消");
    assert_eq!(
        wait_idle(&services, &ctx).await.status,
        TaskStatus::Cancelled
    );
    let boot = switch_user(&services, &ctx, &bob.user_id, "0.1.0")
        .await
        .expect("空闲后可切换");
    assert_eq!(
        boot.user.as_ref().map(|u| u.user_id.as_str()),
        Some(bob.user_id.as_str())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn switch_user_blocked_while_cancelling() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let alice = services.users.create("甲").await.expect("建档");
    let bob = services.users.create("乙").await.expect("建档");
    let boot = switch_user(
        &services,
        &ctx_of(&services, &bob.user_id),
        &alice.user_id,
        "0.1.0",
    )
    .await
    .expect("切到甲");
    let ctx = UserContext {
        user_id: alice.user_id.clone(),
        session_id: boot.session_id,
    };
    // 学生程序无视终止：取消后任务停在 Cancelling，直到 judge-core 的 TERMINATE_GRACE（3 s）到期收尾。
    install_mock(&services, |_| MockProgram::hangs_ignoring_cancel());
    let started = services
        .judges
        .start(
            &ctx,
            start_req(CORRECT_C, JudgeMode::Run, 1, 0),
            Arc::new(EventCollector::new()),
        )
        .await
        .expect("启动判题");
    wait_phase(&services, &ctx, TaskPhase::Running).await;
    services
        .judges
        .cancel(&ctx, &started.task_id)
        .await
        .expect("取消");
    wait_phase(&services, &ctx, TaskPhase::Cancelling).await;

    let err = switch_user(&services, &ctx, &bob.user_id, "0.1.0")
        .await
        .expect_err("取消中不得切换");
    assert_eq!(err.code, OperationErrorCode::UserSwitchBlocked);
    assert_eq!(services.session_id(), ctx.session_id, "被拒时不轮换会话");

    // 终态落库（Idle）之后才能切换（架构 §9.3 #4）。
    assert_eq!(
        wait_idle(&services, &ctx).await.status,
        TaskStatus::Cancelled
    );
    switch_user(&services, &ctx, &bob.user_id, "0.1.0")
        .await
        .expect("收尾后可切换");
}

// ------------------------------------------------------------------ 清空学习进度

/// 甲：保存并 SUBMIT AC 过 `PROBLEM`、教程已读、字号 20。
async fn seed_progress(services: &AppServices, ctx: &UserContext) -> String {
    install_mock(services, |_| sum_program());
    services
        .code
        .save(ctx, &save_req(CORRECT_C, 1, 0))
        .await
        .expect("保存");
    let started = services
        .judges
        .start(
            ctx,
            start_req(CORRECT_C, JudgeMode::Submit, 1, 1),
            Arc::new(EventCollector::new()),
        )
        .await
        .expect("提交");
    assert_eq!(wait_idle(services, ctx).await.status, TaskStatus::Ac);
    services
        .tutorials
        .update_progress(
            ctx,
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
            ctx,
            &SettingsPatch {
                font_size: Some(20),
            },
        )
        .await
        .expect("设置字号");
    started.task_id
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn clear_progress_resets_completion_and_keeps_code() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let alice = services.users.create("甲").await.expect("建档");
    let old = ctx_of(&services, &alice.user_id);
    let task_id = seed_progress(&services, &old).await;
    let path = services.learning.path(&old).await.expect("路径");
    assert_eq!(lesson_status(&path), LessonStatus::Completed);
    let before = progress_row(&services, &old.user_id).await;
    assert!(before.completed_at.is_some());

    let boot = clear_progress(&services, &old, "0.1.0")
        .await
        .expect("清空进度");
    // 当前用户不变、会话轮换。
    assert_eq!(
        boot.user.as_ref().map(|u| u.user_id.as_str()),
        Some(alice.user_id.as_str())
    );
    assert_ne!(boot.session_id, old.session_id);
    assert_eq!(boot.session_id, services.session_id());
    let ctx = UserContext {
        user_id: alice.user_id.clone(),
        session_id: boot.session_id,
    };

    // 代码文件与行保留，去重基准只增不减；完成事实清空（DAT-003）。
    let snapshot = services.code.load(&ctx, PROBLEM).await.expect("读代码");
    assert_eq!(snapshot.source, CORRECT_C);
    let row = progress_row(&services, &ctx.user_id).await;
    assert_eq!(
        (row.generation, row.revision),
        (before.generation + 1, before.revision + 1)
    );
    assert_eq!(row.completed_at, None);
    assert_eq!(row.completed_content_version, None);
    assert_eq!(row.last_task_id, None);

    // 摘要、教程进度清空；设置保留（DAT-004）。
    assert!(
        services
            .judges
            .result(&ctx, &task_id)
            .await
            .unwrap()
            .is_none(),
        "摘要已删除"
    );
    assert!(!services.tutorials.get(&ctx, TUTORIAL).await.unwrap().read);
    assert_eq!(
        services.settings.get(&ctx).await.unwrap(),
        UserSettings { font_size: 20 }
    );
    let path = services.learning.path(&ctx).await.expect("清空后的路径");
    assert_eq!(lesson_status(&path), LessonStatus::NotStarted);
    assert!(!path.all_completed);
    let detail = services.problems.get(&ctx, PROBLEM).await.expect("题面");
    assert!(!detail.completed);
}

fn lesson_status(path: &application::LearningPath) -> LessonStatus {
    path.units
        .iter()
        .flat_map(|u| u.lessons.iter())
        .find(|l| l.lesson_id == LESSON)
        .expect("路径里应有该小单元")
        .status
}

async fn progress_row(services: &AppServices, user_id: &str) -> storage::ProgressRow {
    services
        .storage
        .progress_rows(user_id)
        .await
        .unwrap()
        .into_iter()
        .find(|r| r.problem_id == PROBLEM)
        .expect("进度行应保留")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn clear_progress_rotates_session_and_bumps_generation() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let alice = services.users.create("甲").await.expect("建档");
    let old = ctx_of(&services, &alice.user_id);
    seed_progress(&services, &old).await;
    let before = progress_row(&services, &old.user_id).await;

    let boot = clear_progress(&services, &old, "0.1.0")
        .await
        .expect("清空进度");
    let ctx = UserContext {
        user_id: alice.user_id.clone(),
        session_id: boot.session_id,
    };
    let queued = save_req(
        "// queued-before-clear\n",
        before.generation,
        before.revision,
    );

    // 清空前排队的保存：带旧会话先被拒；即使拿到新会话，旧 generation / revision 也被拒。
    let err = services.code.save(&old, &queued).await.expect_err("旧会话");
    assert_eq!(err.code, OperationErrorCode::SessionExpired);
    let err = services
        .code
        .save(&ctx, &queued)
        .await
        .expect_err("旧 generation");
    assert_eq!(err.code, OperationErrorCode::StaleGeneration);
    let same_generation = save_req(
        "// queued-before-clear\n",
        before.generation + 1,
        before.revision,
    );
    let err = services
        .code
        .save(&ctx, &same_generation)
        .await
        .expect_err("旧 revision");
    assert_eq!(err.code, OperationErrorCode::StaleRevision);
    assert_eq!(
        std::fs::read_to_string(code_file(temp.path(), &ctx.user_id)).unwrap(),
        CORRECT_C
    );

    let fresh = services
        .code
        .save(
            &ctx,
            &save_req(
                "// after-clear\n",
                before.generation + 1,
                before.revision + 1,
            ),
        )
        .await
        .expect("清空后的新保存");
    assert_eq!(
        (fresh.generation, fresh.revision),
        (before.generation + 1, before.revision + 2)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn clear_progress_requires_idle_judge() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let alice = services.users.create("甲").await.expect("建档");
    let ctx = ctx_of(&services, &alice.user_id);
    install_mock(&services, |_| MockProgram::hangs());
    let started = services
        .judges
        .start(
            &ctx,
            start_req(CORRECT_C, JudgeMode::Run, 1, 0),
            Arc::new(EventCollector::new()),
        )
        .await
        .expect("启动判题");
    wait_phase(&services, &ctx, TaskPhase::Running).await;
    let before = progress_row(&services, &ctx.user_id).await;

    let err = clear_progress(&services, &ctx, "0.1.0")
        .await
        .expect_err("判题进行中不得清空");
    assert_eq!(err.code, OperationErrorCode::UserSwitchBlocked);
    assert_eq!(err.detail["reason"], "judge-active");
    assert_eq!(services.session_id(), ctx.session_id, "被拒时不轮换会话");
    let untouched = progress_row(&services, &ctx.user_id).await;
    assert_eq!(
        (untouched.generation, untouched.revision),
        (before.generation, before.revision),
        "被拒时不动任何数据"
    );

    services
        .judges
        .cancel(&ctx, &started.task_id)
        .await
        .expect("取消");
    wait_idle(&services, &ctx).await;
    let boot = clear_progress(&services, &ctx, "0.1.0")
        .await
        .expect("空闲后可清空");
    let after = progress_row(&services, &ctx.user_id).await;
    assert_eq!(
        (after.generation, after.revision),
        (before.generation + 1, before.revision + 1)
    );
    assert_ne!(boot.session_id, ctx.session_id);
}

// ------------------------------------------------------------------ 重命名档案

#[tokio::test]
async fn rename_user_keeps_id_session_and_order() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let alice = services.users.create("甲").await.expect("建档");
    let bob = services.users.create("乙").await.expect("建档");
    let ctx = ctx_of(&services, &bob.user_id);

    // 当前用户改名：userId、当前用户与会话都不变，头部只需换 displayName。
    let renamed = rename_user(&services, &ctx, &bob.user_id, "  乙·改  ")
        .await
        .expect("重命名当前用户");
    assert_eq!(renamed.user_id, bob.user_id);
    assert_eq!(renamed.display_name, "乙·改", "名称经 trim");
    assert_eq!(services.session_id(), ctx.session_id, "重命名不轮换会话");
    assert_eq!(
        services.users.current().await.unwrap().map(|u| u.user_id),
        Some(bob.user_id.clone())
    );

    // 非当前档案也能改名；列表顺序仍按建档时间。
    let renamed = rename_user(&services, &ctx, &alice.user_id, "丙")
        .await
        .expect("重命名非当前用户");
    assert_eq!(renamed.user_id, alice.user_id);
    let users = services.users.list(&ctx).await.expect("列表");
    assert_eq!(
        users
            .iter()
            .map(|u| (u.user_id.as_str(), u.display_name.as_str()))
            .collect::<Vec<_>>(),
        [
            (alice.user_id.as_str(), "丙"),
            (bob.user_id.as_str(), "乙·改")
        ]
    );
    // 同名不冲突（USR-007 无唯一性约束）。
    rename_user(&services, &ctx, &alice.user_id, "乙·改")
        .await
        .expect("同名");
    let users = services.users.list(&ctx).await.expect("列表");
    assert_eq!(
        users.iter().filter(|u| u.display_name == "乙·改").count(),
        2
    );

    // 旧会话的重命名被拒且不落库（切换后旧上下文失效）。
    let boot = switch_user(&services, &ctx, &alice.user_id, "0.1.0")
        .await
        .expect("切换");
    let err = rename_user(&services, &ctx, &alice.user_id, "丁")
        .await
        .expect_err("旧会话重命名应被拒");
    assert_eq!(err.code, OperationErrorCode::SessionExpired);
    let fresh = UserContext {
        user_id: alice.user_id.clone(),
        session_id: boot.session_id,
    };
    assert_eq!(
        services.users.list(&fresh).await.unwrap()[0].display_name,
        "乙·改"
    );
}

#[tokio::test]
async fn rename_user_rejects_invalid_name_without_writing() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let alice = services.users.create("甲").await.expect("建档");
    let ctx = ctx_of(&services, &alice.user_id);

    for (bad, count) in [("   ", 0), ("x".repeat(33).as_str(), 33)] {
        let err = rename_user(&services, &ctx, &alice.user_id, bad)
            .await
            .expect_err("非法名称");
        assert_eq!(err.code, OperationErrorCode::InternalError);
        assert_eq!(err.detail["reason"], "invalid-display-name");
        assert_eq!(err.detail["charCount"], count);
        assert_eq!(err.detail["maxChars"], application::DISPLAY_NAME_MAX_CHARS);
    }
    // 32 个字符（按字符计，不是字节）合法。
    let max = "字".repeat(application::DISPLAY_NAME_MAX_CHARS);
    let renamed = rename_user(&services, &ctx, &alice.user_id, &max)
        .await
        .expect("上限长度合法");
    assert_eq!(renamed.display_name, max);
}

#[tokio::test]
async fn rename_user_unknown_user_is_content_not_found() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let alice = services.users.create("甲").await.expect("建档");
    let ctx = ctx_of(&services, &alice.user_id);

    let err = rename_user(&services, &ctx, "no-such-user", "丁")
        .await
        .expect_err("不存在的用户");
    assert_eq!(err.code, OperationErrorCode::ContentNotFound);
    assert_eq!(err.detail["field"], "userId");
    assert_eq!(err.detail["value"], "no-such-user");
    assert_eq!(
        services.users.list(&ctx).await.unwrap()[0].display_name,
        "甲"
    );
}

// ------------------------------------------------------------------ 删除档案

/// 甲、乙两个档案，乙有进度与代码；当前切回甲，返回（甲的上下文, 乙的 id）。
async fn two_users_with_bob_progress(services: &AppServices) -> (UserContext, String, String) {
    let alice = services.users.create("甲").await.expect("建档");
    let bob = services.users.create("乙").await.expect("建档");
    let bob_ctx = ctx_of(services, &bob.user_id);
    let task_id = seed_progress(services, &bob_ctx).await;
    let boot = switch_user(services, &bob_ctx, &alice.user_id, "0.1.0")
        .await
        .expect("切回甲");
    let ctx = UserContext {
        user_id: alice.user_id,
        session_id: boot.session_id,
    };
    (ctx, bob.user_id, task_id)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn delete_user_removes_everything_and_keeps_current_session() {
    let temp = tempfile::tempdir().expect("临时目录");
    let root = temp.path().to_path_buf();
    let services = boot(&root).await;
    let (ctx, bob_id, _task_id) = two_users_with_bob_progress(&services).await;
    let bob_ctx = UserContext {
        user_id: bob_id.clone(),
        session_id: ctx.session_id.clone(),
    };
    assert!(code_file(&root, &bob_id).exists(), "删除前应有代码文件");
    assert!(
        services.storage.tmp_root(&bob_id).exists(),
        "判题后应有临时目录"
    );

    let remaining = delete_user(&services, &ctx, &bob_id).await.expect("删除乙");
    assert_eq!(
        remaining
            .iter()
            .map(|u| u.display_name.as_str())
            .collect::<Vec<_>>(),
        ["甲"]
    );
    // 当前用户与会话不变（删除不轮换）。
    assert_eq!(services.session_id(), ctx.session_id);
    assert_eq!(
        services.users.current().await.unwrap().map(|u| u.user_id),
        Some(ctx.user_id.clone())
    );
    services
        .code
        .load(&ctx, PROBLEM)
        .await
        .expect("甲的上下文仍可用");

    // 数据：进度 / 摘要 / 教程进度 / 设置 / 成绩全部随档案消失；磁盘目录一并清理。
    assert!(
        services
            .storage
            .progress_rows(&bob_id)
            .await
            .unwrap()
            .is_empty(),
        "进度行应删除（物理删除，不是清空）"
    );
    assert_eq!(
        services
            .storage
            .tutorial_progress_rows(&bob_id)
            .await
            .unwrap(),
        [] as [_; 0]
    );
    assert!(!code_file(&root, &bob_id).exists(), "代码目录应删除");
    assert!(
        !root.join("users").join(&bob_id).exists(),
        "用户根目录应删除"
    );
    assert!(
        !services.storage.tmp_root(&bob_id).exists(),
        "临时目录应删除"
    );

    // 被删档案的任何上下文一律 SESSION_EXPIRED（读写、判题查询都走 check_session）。
    let err = services
        .code
        .load(&bob_ctx, PROBLEM)
        .await
        .expect_err("被删档案读应被拒");
    assert_eq!(err.code, OperationErrorCode::SessionExpired);
    let err = services
        .code
        .save(&bob_ctx, &save_req("// ghost\n", 1, 0))
        .await
        .expect_err("被删档案写应被拒");
    assert_eq!(err.code, OperationErrorCode::SessionExpired);
    let err = services
        .judges
        .current(&bob_ctx)
        .await
        .expect_err("被删档案查判题应被拒");
    assert_eq!(err.code, OperationErrorCode::SessionExpired);
    let err = delete_user(&services, &bob_ctx, &ctx.user_id)
        .await
        .expect_err("被删档案发请求应被拒");
    assert_eq!(err.code, OperationErrorCode::SessionExpired);
    assert!(!code_file(&root, &bob_id).exists(), "被拒的保存不得落盘");

    // 再删一次：只剩甲一个档案，先命中「最后一个档案」（存在性检查在它之后）；甲还在。
    let err = delete_user(&services, &ctx, &bob_id)
        .await
        .expect_err("重复删除");
    assert_eq!(err.code, OperationErrorCode::UserDeleteBlocked);
    assert_eq!(err.detail["reason"], "last-profile");
    assert_eq!(services.users.list(&ctx).await.unwrap().len(), 1, "甲还在");
}

#[tokio::test]
async fn delete_user_blocked_for_current_or_last_profile_without_writing() {
    let temp = tempfile::tempdir().expect("临时目录");
    let root = temp.path().to_path_buf();
    let services = boot(&root).await;
    let alice = services.users.create("甲").await.expect("建档");
    let ctx = ctx_of(&services, &alice.user_id);
    seed_progress(&services, &ctx).await;
    let before = progress_row(&services, &ctx.user_id).await;

    // 只有一个档案：目标不是当前用户时先命中「最后一个档案」（存在性检查在它之后）；
    // 目标是当前用户则先命中 current-user（检查顺序：判题 → 当前 → 最后一个 → 存在）。
    let err = delete_user(&services, &ctx, "no-such-user")
        .await
        .expect_err("最后一个档案");
    assert_eq!(err.code, OperationErrorCode::UserDeleteBlocked);
    assert_eq!(err.detail["reason"], "last-profile");
    let err = delete_user(&services, &ctx, &alice.user_id)
        .await
        .expect_err("当前档案");
    assert_eq!(err.detail["reason"], "current-user");

    // 有了第二个档案后，当前档案仍不可删；非当前的不存在 → CONTENT_NOT_FOUND。
    let bob = services.users.create("乙").await.expect("建档");
    let err = delete_user(&services, &ctx_of(&services, &bob.user_id), &bob.user_id)
        .await
        .expect_err("当前档案");
    assert_eq!(err.code, OperationErrorCode::UserDeleteBlocked);
    assert_eq!(err.detail["reason"], "current-user");
    let err = delete_user(&services, &ctx_of(&services, &bob.user_id), "no-such-user")
        .await
        .expect_err("不存在");
    assert_eq!(err.code, OperationErrorCode::ContentNotFound);

    // 被拒时甲的数据一行不动。
    let after = progress_row(&services, &alice.user_id).await;
    assert_eq!(
        (
            after.generation,
            after.revision,
            after.completed_at.is_some()
        ),
        (
            before.generation,
            before.revision,
            before.completed_at.is_some()
        )
    );
    assert_eq!(
        services
            .users
            .list(&ctx_of(&services, &bob.user_id))
            .await
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn delete_user_blocked_while_judge_active() {
    let temp = tempfile::tempdir().expect("临时目录");
    let root = temp.path().to_path_buf();
    let services = boot(&root).await;
    let (ctx, bob_id, _) = two_users_with_bob_progress(&services).await;
    install_mock(&services, |_| MockProgram::hangs());
    let started = services
        .judges
        .start(
            &ctx,
            start_req(CORRECT_C, JudgeMode::Run, 1, 0),
            Arc::new(EventCollector::new()),
        )
        .await
        .expect("启动判题");
    wait_phase(&services, &ctx, TaskPhase::Running).await;

    // 判题进行中（即使跑在另一个档案名下也不能删）：复用 USER_SWITCH_BLOCKED，取消后可重试。
    let err = delete_user(&services, &ctx, &bob_id)
        .await
        .expect_err("判题进行中不得删除");
    assert_eq!(err.code, OperationErrorCode::UserSwitchBlocked);
    assert_eq!(err.detail["reason"], "judge-active");
    assert_eq!(services.session_id(), ctx.session_id, "被拒时不轮换会话");
    assert!(code_file(&root, &bob_id).exists(), "被拒时不动任何数据");

    services
        .judges
        .cancel(&ctx, &started.task_id)
        .await
        .expect("取消");
    wait_idle(&services, &ctx).await;
    let remaining = delete_user(&services, &ctx, &bob_id)
        .await
        .expect("空闲后可删除");
    assert_eq!(remaining.len(), 1);
    assert!(!code_file(&root, &bob_id).exists());
}
