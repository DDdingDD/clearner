//! INS-003 三段自检（架构 §11.4）：用共享夹具 `tests/fixtures/toolchain-files/minimal/` 的临时副本
//! 走完整状态机 `Checking → Ready / Corrupt`、缓存键三元组、判题前置检查与关闸中止。
//! 工具链目录经 `check_toolchain_with` 注入，不改进程环境变量。

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use application::shutdown::abort_shutdown;
use application::{
    AppServices, StartJudgeRequest, ToolchainState, boot_context, bootstrap, check_toolchain_with,
    load_content, repo_content_dir, tokio_spawner, verify_toolchain_with,
};
use common::{MockExecutor, MockProgram, by_name};
use judge_core::protocol::{JudgeMode, JudgeReport, TaskStatus};
use judge_core::service::{EventCollector, JudgeService, ToolchainConfig};
use judge_core::{OperationError, OperationErrorCode};
use serde_json::json;

/// 任意真实题目：这里只校验工具链门禁与启动顺序，判题本身走 mock 执行器。
const PROBLEM: &str = "sum-two-numbers";
/// 夹具清单指纹（fetch-toolchain 与 application 两侧共用同一向量）。
const FIXTURE_FINGERPRINT: &str =
    "bb30c934aee66599163cf57834809728d79afb8d806855422712838e2cf7c87d";
/// 夹具里空文件 `lib/libc.a` 的哈希（空输入的 SHA-256）。
const EMPTY_SHA: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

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

async fn create_user(services: &AppServices) -> application::UserContext {
    let user = services.users.create("测试用户").await.expect("建档应成功");
    application::UserContext {
        user_id: user.user_id,
        session_id: services.session_id(),
    }
}

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("toolchain-files")
        .join("minimal")
}

/// 把夹具（`files.json` + `ucrt64/`）复制到临时目录，返回可变形的工具链目录。
fn fixture_copy() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().expect("临时目录");
    let src = fixture_root();
    std::fs::copy(src.join("files.json"), temp.path().join("files.json")).expect("复制清单");
    let dir = temp.path().join("ucrt64");
    copy_tree(&src.join("ucrt64"), &dir);
    (temp, dir)
}

fn copy_tree(src: &Path, dest: &Path) {
    std::fs::create_dir_all(dest).expect("创建目录");
    for entry in std::fs::read_dir(src).expect("读目录") {
        let entry = entry.expect("目录项");
        let target = dest.join(entry.file_name());
        if entry.file_type().expect("类型").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("复制文件");
        }
    }
}

/// 定位失败时的注入值（与 `locate` 的错误同形：`TOOLCHAIN_UNAVAILABLE` + 说明）。
fn not_found() -> Result<PathBuf, OperationError> {
    Err(
        OperationError::from_code(OperationErrorCode::ToolchainUnavailable)
            .with_detail(json!({ "source": "none" })),
    )
}

async fn start_judge(
    services: &AppServices,
    ctx: &application::UserContext,
) -> Result<application::StartJudgeResult, OperationError> {
    services
        .judges
        .start(
            ctx,
            StartJudgeRequest {
                problem_id: PROBLEM.to_string(),
                mode: JudgeMode::Run,
                source: "int main(void) { return 0; }\n".to_string(),
                generation: 1,
                revision: 0,
            },
            Arc::new(EventCollector::new()),
        )
        .await
}

/// 把工厂换成 mock 执行器（与 `tests/application.rs` 同构）：`gcc.exe` 编译成功，学生程序输出 `0\n`。
/// 只换工厂、不动 Ready 状态与校验记录。
fn swap_in_mock(services: &AppServices) {
    let gcc = services
        .root
        .join("mock-toolchain")
        .join("bin")
        .join("gcc.exe");
    std::fs::create_dir_all(gcc.parent().expect("父目录")).expect("创建 mock 工具链目录");
    std::fs::write(&gcc, b"").expect("创建 mock gcc.exe");
    let executor = MockExecutor::new(by_name(MockProgram::compile_ok, |_| {
        MockProgram::computed(|input| {
            let nums: Vec<i64> = String::from_utf8_lossy(input)
                .split_whitespace()
                .filter_map(|t| t.parse().ok())
                .collect();
            let sum = nums.first().copied().unwrap_or(0) + nums.get(1).copied().unwrap_or(0);
            format!("{sum}\n")
        })
    }));
    let storage = services.storage.clone();
    let factory: application::ServiceFactory = Arc::new(move |user_id: &str| {
        Ok(Arc::new(JudgeService::new(
            Arc::new(executor.clone()),
            ToolchainConfig::with_default_flags(gcc.clone(), application::toolchain::base_env()),
            storage.tmp_root(user_id),
        )))
    });
    services.judges.swap_factory(factory);
}

async fn wait_idle(services: &AppServices, ctx: &application::UserContext) -> JudgeReport {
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

async fn cached(services: &AppServices) -> Option<String> {
    services
        .storage
        .toolchain_integrity()
        .await
        .expect("读缓存")
}

// ------------------------------------------------------------------ (a) → (b) → 缓存

#[tokio::test]
async fn first_start_checks_then_verifies_ready_and_reopen_hits_cache() {
    let (_temp, dir) = fixture_copy();
    let data = tempfile::tempdir().expect("数据目录");
    let services = boot(data.path()).await;
    let ctx = create_user(&services).await;

    // (a) 级：清单可读、关键文件大小相符；没有缓存 → 停在 Checking，判题被 TOOLCHAIN_UNAVAILABLE{verifying} 挡住。
    let status = check_toolchain_with(&services, "1.0.0", Ok(dir.clone())).await;
    assert_eq!(status.state, ToolchainState::Checking, "{}", status.summary);
    assert_eq!(status.dir, Some(dir.to_string_lossy().to_string()));
    assert!(status.progress.is_none() && status.verified.is_none() && status.detail.is_none());
    let err = start_judge(&services, &ctx)
        .await
        .expect_err("校验未完成不得判题");
    assert_eq!(err.code, OperationErrorCode::ToolchainUnavailable);
    assert_eq!(err.detail, json!({ "state": "verifying" }));
    assert!(!err.retryable);

    // (b) 级：进度回调先看到 Checking（带进度），最后看到 Ready。
    let seen = Mutex::new(Vec::new());
    let status = verify_toolchain_with(&services, "1.0.0", not_found(), &|s| {
        seen.lock().expect("锁").push((s.state, s.progress));
    })
    .await;
    let seen = seen.into_inner().expect("锁");
    assert_eq!(
        seen.first().map(|(s, _)| *s),
        Some(ToolchainState::Checking)
    );
    assert_eq!(seen.last().map(|(s, _)| *s), Some(ToolchainState::Ready));
    assert_eq!(status.state, ToolchainState::Ready, "{}", status.summary);
    assert!(status.progress.is_none() && status.detail.is_none());
    let record = status.verified.clone().expect("就绪时应有校验记录");
    assert_eq!(record.fingerprint, FIXTURE_FINGERPRINT);
    assert_eq!(record.file_count, 4);
    assert_eq!(record.total_bytes, 62);
    assert_eq!(record.app_version, "1.0.0");
    assert_eq!(record.lock_sha256, "a".repeat(64));
    assert!(
        cached(&services).await.is_some(),
        "(b) 级通过后应写入校验缓存"
    );

    // 重开：同版本直接命中缓存 → Ready 且记录相同；应用版本变了 → 回到 Checking。
    let reopened = boot(data.path()).await;
    let again = check_toolchain_with(&reopened, "1.0.0", Ok(dir.clone())).await;
    assert_eq!(again.state, ToolchainState::Ready, "{}", again.summary);
    assert_eq!(again.verified, Some(record));
    let upgraded = check_toolchain_with(&reopened, "1.0.1", Ok(dir)).await;
    assert_eq!(upgraded.state, ToolchainState::Checking);
}

// ------------------------------------------------------------------ 损坏路径

/// 同大小篡改只被 (b) 级抓到：(a) 级看不出 → 全量哈希 Corrupt → `start_judge` 报
/// `TOOLCHAIN_INTEGRITY_FAILED`（不可重试）→ 修复后手动再校验恢复 Ready。
#[tokio::test]
async fn same_size_tamper_is_caught_by_full_verify_and_blocks_judging() {
    let (_temp, dir) = fixture_copy();
    std::fs::write(dir.join("bin/cc1.exe"), "0".repeat(56)).expect("同大小篡改关键文件");
    let data = tempfile::tempdir().expect("数据目录");
    let services = boot(data.path()).await;
    let ctx = create_user(&services).await;

    let status = check_toolchain_with(&services, "1.0.0", Ok(dir.clone())).await;
    assert_eq!(
        status.state,
        ToolchainState::Checking,
        "(a) 级只看大小，同大小篡改应放行到 (b) 级"
    );

    let status = verify_toolchain_with(&services, "1.0.0", not_found(), &|_| {}).await;
    assert_eq!(status.state, ToolchainState::Corrupt, "{}", status.summary);
    assert!(status.progress.is_none() && status.verified.is_none());
    let detail = status.detail.expect("Corrupt 应带明细");
    assert_eq!(detail.stage, "full");
    assert_eq!(detail.hash_mismatch, vec!["bin/cc1.exe".to_string()]);
    assert!(!detail.truncated);

    let err = start_judge(&services, &ctx)
        .await
        .expect_err("损坏时不得判题");
    assert_eq!(err.code, OperationErrorCode::ToolchainIntegrityFailed);
    assert!(!err.retryable);
    assert_eq!(err.detail.get("stage"), Some(&json!("full")));
    assert!(cached(&services).await.is_none(), "失败不写缓存");

    // 修复后手动校验：状态是 Corrupt 但目录仍在 → 不重新定位，直接重跑 (b) 级 → Ready。
    copy_tree(&fixture_root().join("ucrt64").join("bin"), &dir.join("bin"));
    let status = verify_toolchain_with(&services, "1.0.0", not_found(), &|_| {}).await;
    assert_eq!(status.state, ToolchainState::Ready, "{}", status.summary);
}

/// 关键文件大小不符在 (a) 级就判 Corrupt（毫秒级，不等全量）；手动触发同样在 (a) 级就停下。
#[tokio::test]
async fn key_file_damage_is_corrupt_at_startup() {
    let (_temp, dir) = fixture_copy();
    std::fs::write(dir.join("bin/gcc.exe"), b"ab").expect("截短关键文件");
    let data = tempfile::tempdir().expect("数据目录");
    let services = boot(data.path()).await;
    let ctx = create_user(&services).await;

    let status = check_toolchain_with(&services, "1.0.0", Ok(dir.clone())).await;
    assert_eq!(status.state, ToolchainState::Corrupt, "{}", status.summary);
    // Corrupt 保留目录：设置页能显示路径，手动重新校验不必再定位。
    assert_eq!(status.dir, Some(dir.to_string_lossy().to_string()));
    let detail = status.detail.expect("Corrupt 应带明细");
    assert_eq!(detail.stage, "key-files");
    assert_eq!(detail.size_mismatch.len(), 1);
    assert_eq!(detail.size_mismatch[0].path, "bin/gcc.exe");
    assert_eq!(detail.size_mismatch[0].expected_bytes, 3);
    assert_eq!(detail.size_mismatch[0].actual_bytes, 2);

    let status = verify_toolchain_with(&services, "1.0.0", not_found(), &|_| {}).await;
    assert_eq!(status.state, ToolchainState::Corrupt);
    assert_eq!(status.detail.expect("明细").stage, "key-files");
    let err = start_judge(&services, &ctx)
        .await
        .expect_err("损坏时不得判题");
    assert_eq!(err.code, OperationErrorCode::ToolchainIntegrityFailed);
}

/// 清单缺失 / 损坏都是 `stage: manifest`（`reason` 细分）；定位失败（没有目录）才是
/// `Missing` + `TOOLCHAIN_UNAVAILABLE{state: missing}`，手动触发也救不回来。
#[tokio::test]
async fn missing_or_invalid_manifest_is_corrupt_with_stage_manifest() {
    let data = tempfile::tempdir().expect("数据目录");
    let services = boot(data.path()).await;
    let ctx = create_user(&services).await;

    // 缺清单。
    let (temp, dir) = fixture_copy();
    std::fs::remove_file(temp.path().join("files.json")).expect("删清单");
    let status = check_toolchain_with(&services, "1.0.0", Ok(dir.clone())).await;
    assert_eq!(status.state, ToolchainState::Corrupt);
    let detail = status.detail.expect("明细");
    assert_eq!(
        (detail.stage.as_str(), detail.reason.as_deref()),
        ("manifest", Some("missing"))
    );

    // 坏清单。
    std::fs::write(temp.path().join("files.json"), b"{ not json").expect("写坏清单");
    let status = check_toolchain_with(&services, "1.0.0", Ok(dir)).await;
    assert_eq!(
        status.detail.expect("明细").reason.as_deref(),
        Some("invalid")
    );
    let err = start_judge(&services, &ctx)
        .await
        .expect_err("损坏时不得判题");
    assert_eq!(err.code, OperationErrorCode::ToolchainIntegrityFailed);
    assert_eq!(err.detail.get("stage"), Some(&json!("manifest")));

    // 没找到目录：Missing；手动触发仍失败则保持 Missing，不写缓存、不 panic。
    let status = check_toolchain_with(&services, "1.0.0", not_found()).await;
    assert_eq!(status.state, ToolchainState::Missing);
    assert!(status.dir.is_none() && status.detail.is_none());
    let err = start_judge(&services, &ctx)
        .await
        .expect_err("缺失时不得判题");
    assert_eq!(err.code, OperationErrorCode::ToolchainUnavailable);
    assert_eq!(err.detail, json!({ "state": "missing" }));
    let status = verify_toolchain_with(&services, "1.0.0", not_found(), &|_| {}).await;
    assert_eq!(status.state, ToolchainState::Missing);
    assert!(cached(&services).await.is_none());
}

/// Ready 后清单变了（重新 fetch 或被改写）：`start_judge` 的前置检查发现指纹不符 →
/// `manifest-changed`，状态转 Corrupt；再全量校验按新清单比对 → 文件不符 → `full`。
#[tokio::test]
async fn manifest_change_after_ready_is_detected_before_judging() {
    let (temp, dir) = fixture_copy();
    let data = tempfile::tempdir().expect("数据目录");
    let services = boot(data.path()).await;
    let ctx = create_user(&services).await;

    check_toolchain_with(&services, "1.0.0", Ok(dir.clone())).await;
    let status = verify_toolchain_with(&services, "1.0.0", not_found(), &|_| {}).await;
    assert_eq!(status.state, ToolchainState::Ready, "{}", status.summary);

    // 清单里换一个哈希：指纹变。
    let path = temp.path().join("files.json");
    let text = std::fs::read_to_string(&path)
        .expect("读清单")
        .replace(EMPTY_SHA, &"0".repeat(64));
    std::fs::write(&path, text).expect("改写清单");
    let err = start_judge(&services, &ctx)
        .await
        .expect_err("清单变了不得判题");
    assert_eq!(err.code, OperationErrorCode::ToolchainIntegrityFailed);
    assert_eq!(err.detail.get("stage"), Some(&json!("manifest-changed")));
    let status = services.judges.toolchain_status();
    assert_eq!(status.state, ToolchainState::Corrupt);
    assert_eq!(status.detail.expect("明细").stage, "manifest-changed");

    let status = verify_toolchain_with(&services, "1.0.0", not_found(), &|_| {}).await;
    assert_eq!(status.state, ToolchainState::Corrupt);
    let detail = status.detail.expect("明细");
    assert_eq!(detail.stage, "full");
    assert_eq!(detail.hash_mismatch, vec!["lib/libc.a".to_string()]);
}

/// 关闸中触发校验：`verify_full` 立即中止，状态保持 Checking、不写缓存；中止关闭后可再校验通过。
#[tokio::test]
async fn shutdown_gate_aborts_full_verify_without_writing_cache() {
    let (_temp, dir) = fixture_copy();
    let data = tempfile::tempdir().expect("数据目录");
    let services = boot(data.path()).await;
    let _ctx = create_user(&services).await;

    check_toolchain_with(&services, "1.0.0", Ok(dir)).await;
    application::shutdown::begin_shutdown(&services).await;
    let status = verify_toolchain_with(&services, "1.0.0", not_found(), &|_| {}).await;
    assert_eq!(status.state, ToolchainState::Checking, "中止不应改状态");
    assert!(cached(&services).await.is_none(), "中止不写缓存");

    abort_shutdown(&services);
    let status = verify_toolchain_with(&services, "1.0.0", not_found(), &|_| {}).await;
    assert_eq!(status.state, ToolchainState::Ready, "{}", status.summary);
}

/// Ready 后 `start_judge` 过前置检查并真正启动（mock 执行器）：门禁通过才轮到单任务 / 保存 / 派发。
#[tokio::test]
async fn ready_toolchain_passes_precheck_and_starts_judging() {
    let (_temp, dir) = fixture_copy();
    let data = tempfile::tempdir().expect("数据目录");
    let services = boot(data.path()).await;
    let ctx = create_user(&services).await;

    check_toolchain_with(&services, "1.0.0", Ok(dir.clone())).await;
    let status = verify_toolchain_with(&services, "1.0.0", not_found(), &|_| {}).await;
    assert_eq!(status.state, ToolchainState::Ready, "{}", status.summary);
    // 就绪时装的是指向夹具目录的真实工厂（3 字节的 gcc.exe 跑不起来）；换成 mock 只为走完后续链路。
    swap_in_mock(&services);

    let started = start_judge(&services, &ctx)
        .await
        .expect("就绪时应能启动判题");
    assert!(!started.task_id.is_empty());
    assert_eq!(started.code.revision, 1, "判题前保存应推进 revision");
    let report = wait_idle(&services, &ctx).await;
    // RUN 模式的任务状态是 PUBLIC_PASSED（不是用例级的 PASSED，也不是 AC）。
    assert_eq!(report.status, TaskStatus::PublicPassed, "{report:?}");
}

// ------------------------------------------------------------------ 启动上下文

/// `BootContext.toolchain` 是当前状态快照。
#[tokio::test]
async fn boot_context_carries_current_toolchain_snapshot() {
    let (_temp, dir) = fixture_copy();
    let data = tempfile::tempdir().expect("数据目录");
    let services = boot(data.path()).await;
    let status = check_toolchain_with(&services, "1.0.0", Ok(dir)).await;
    let context = boot_context(&services, "1.0.0")
        .await
        .expect("boot_context");
    assert_eq!(context.toolchain, status);
}
