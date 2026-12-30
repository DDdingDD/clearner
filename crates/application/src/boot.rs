//! 启动编排（架构 §9.2 启动流程、§11.4 工具链自检；INS-003）。
//!
//! [`bootstrap`] 只做首屏前必须完成的事：打开存储 → 启动期清扫 → 组装服务。
//! 内容包由调用方先经 [`crate::content_source::load_default_content`] 定位并加载：内容损坏时
//! 不组装服务（`CONTENT_CORRUPT`），不会带着半套内容启动。工具链自检分两步由桌面层在后台串联：
//! [`check_toolchain`]（定位 + 清单 + 关键文件 + 缓存比对，毫秒级）→ 未命中缓存再
//! [`verify_toolchain`]（全量 SHA-256，`spawn_blocking`，进度经回调推送），都不阻塞首屏。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use content::ContentPack;
use judge_core::OperationError;
use serde::Serialize;
use storage::{OpenOptions, RecoveryReport, Storage};
use tokio::sync::mpsc;

use crate::clock::now_rfc3339;
use crate::code::CodeService;
use crate::content_source::ContentTemplates;
use crate::judge::{JudgeManager, Spawner, ToolchainState, ToolchainStatus};
use crate::learning::LearningService;
use crate::problems::ProblemService;
use crate::quiz::QuizService;
use crate::session::{Coordination, SessionRing, new_coordination};
use crate::settings::SettingsService;
use crate::shutdown::ShutdownGate;
use crate::toolchain::{
    self, FullVerify, IntegrityRecord, ToolchainFiles, ToolchainIntegrityDetail,
};
use crate::tutorials::TutorialService;
use crate::user::{UserService, UserSummary};

/// 组装完成的应用服务；桌面层把它放进 Tauri state。
pub struct AppServices {
    pub root: PathBuf,
    /// 本进程会话：前端每个请求都要原样带回 `sessionId`（架构 §7.3）；切换用户 / 清空进度时轮换。
    pub session: SessionRing,
    /// 应用级协调区：所有写命令取读锁，切换用户 / 清空进度取写锁（架构 §9.3）。
    pub coordination: Coordination,
    pub storage: Arc<Storage>,
    /// 只读内容包：题目、教程、测验的唯一来源（架构 §13）。
    pub content: Arc<ContentPack>,
    pub users: Arc<UserService>,
    pub code: Arc<CodeService>,
    pub problems: Arc<ProblemService>,
    pub learning: Arc<LearningService>,
    pub tutorials: Arc<TutorialService>,
    pub settings: Arc<SettingsService>,
    pub quizzes: Arc<QuizService>,
    pub judges: Arc<JudgeManager>,
    pub gate: Arc<ShutdownGate>,
    pub startup: StartupReport,
}

impl AppServices {
    /// 当前会话 ID 的副本。
    pub fn session_id(&self) -> String {
        self.session.get()
    }
}

/// 启动期清扫结果（§9.2）；异常只记警告，不阻止启动。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupReport {
    /// 上次关闭是否正常；`None` = 从未写入（首次启动）。
    pub last_shutdown_clean: Option<bool>,
    pub pending_cleanup_handled: u32,
    pub tmp_dirs_removed: u32,
    pub recovery: RecoveryReport,
    pub warnings: Vec<String>,
}

/// `get_boot_context` 的返回：前端据此决定建档页 / 工作区。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootContext {
    pub session_id: String,
    pub user: Option<UserSummary>,
    pub needs_profile: bool,
    pub data_dir: String,
    pub app_version: String,
    pub content_version: String,
    pub toolchain: ToolchainStatus,
    pub last_shutdown_clean: Option<bool>,
    pub startup_warnings: Vec<String>,
}

/// 打开数据目录并组装全部服务。
pub async fn bootstrap(
    root: PathBuf,
    content: Arc<ContentPack>,
    spawner: Spawner,
) -> Result<AppServices, OperationError> {
    let storage = Arc::new(Storage::open(&OpenOptions { root: root.clone() }).await?);
    let startup = startup_sweep(&storage, content.as_ref()).await?;
    let session = SessionRing::new();
    let coordination = new_coordination();
    let gate = ShutdownGate::new();
    let users = Arc::new(UserService::new(
        storage.clone(),
        session.clone(),
        coordination.clone(),
    ));
    let code = Arc::new(CodeService::new(
        storage.clone(),
        users.clone(),
        content.clone(),
        gate.clone(),
        coordination.clone(),
    ));
    let problems = Arc::new(ProblemService::new(
        storage.clone(),
        users.clone(),
        content.clone(),
    ));
    let learning = Arc::new(LearningService::new(
        storage.clone(),
        users.clone(),
        content.clone(),
    ));
    let tutorials = Arc::new(TutorialService::new(
        storage.clone(),
        users.clone(),
        content.clone(),
        gate.clone(),
        coordination.clone(),
    ));
    let settings = Arc::new(SettingsService::new(
        storage.clone(),
        users.clone(),
        coordination.clone(),
    ));
    let quizzes = Arc::new(QuizService::new(
        storage.clone(),
        users.clone(),
        content.clone(),
        gate.clone(),
        coordination.clone(),
    ));
    let judges = Arc::new(JudgeManager::new(
        storage.clone(),
        code.clone(),
        content.clone(),
        gate.clone(),
        coordination.clone(),
        spawner,
    ));
    Ok(AppServices {
        root,
        session,
        coordination,
        storage,
        content,
        users,
        code,
        problems,
        learning,
        tutorials,
        settings,
        quizzes,
        judges,
        gate,
        startup,
    })
}

/// 启动期清扫（§9.2）：读关闭标记 → 消费 `pending_cleanup` → 清空 `tmp/*` → 三条崩溃规则修复代码目录。
async fn startup_sweep(
    storage: &Storage,
    content: &ContentPack,
) -> Result<StartupReport, OperationError> {
    let last_shutdown_clean = storage.take_shutdown_marker().await?;
    let tmp_root = storage.root().join("tmp");
    let pending = storage.drain_pending_cleanup().await?;
    let mut warnings = Vec::new();
    for row in &pending {
        let path = Path::new(&row.path);
        // 只删数据根 `tmp/` 之下的目录：即使库被改写，启动清扫也不会删到别处。
        if !path.starts_with(&tmp_root) {
            warnings.push(format!(
                "pending_cleanup 路径不在 tmp 下，已忽略：{}",
                row.path
            ));
            continue;
        }
        if path.exists()
            && let Err(err) = tokio::fs::remove_dir_all(path).await
        {
            warnings.push(format!("待清理目录删除失败（{}）：{err}", row.path));
        }
    }
    let tmp_dirs_removed = storage.sweep_tmp_dirs().await?.len();
    let recovery = storage
        .recover_code_dirs(&ContentTemplates(content))
        .await?;
    Ok(StartupReport {
        last_shutdown_clean,
        pending_cleanup_handled: count(pending.len()),
        tmp_dirs_removed: count(tmp_dirs_removed),
        recovery,
        warnings,
    })
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// 进度推送的最小间隔（架构 §11.4：进度事件 ≥ 100 ms 节流）。
pub const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// 启动自检 (a) 级（INS-003；架构 §11.4）：定位 → 读 `files.json` → 关键文件存在与大小 →
/// 与缓存的校验记录比对。缓存命中（应用版本 + lock 哈希 + 指纹三者相同）直接 `Ready`；
/// 否则停在 `Checking` 等调用方接着跑 [`verify_toolchain`]。任何失败只更新状态
/// （运行 / 提交按钮禁用并提示），不影响首屏。
pub async fn check_toolchain(services: &AppServices, app_version: &str) -> ToolchainStatus {
    check_toolchain_with(services, app_version, toolchain::locate()).await
}

/// 与 [`check_toolchain`] 相同，但定位结果由调用方注入（测试用临时副本；桌面层走 [`toolchain::locate`]）。
pub async fn check_toolchain_with(
    services: &AppServices,
    app_version: &str,
    located: Result<PathBuf, OperationError>,
) -> ToolchainStatus {
    let dir = match located {
        Ok(dir) => dir,
        Err(err) => {
            tracing::warn!(code = %err.code, detail = %err.detail, "{}", err.message);
            let status = ToolchainStatus {
                state: ToolchainState::Missing,
                summary: err.message,
                dir: None,
                progress: None,
                verified: None,
                detail: None,
            };
            services.judges.set_toolchain_missing(status.clone());
            return status;
        }
    };
    let files = match ToolchainFiles::read(&dir) {
        Ok(files) => files,
        Err(detail) => return corrupt(services, &dir, detail),
    };
    if let Err(detail) = toolchain::check_key_files(&dir, &files) {
        return corrupt(services, &dir, detail);
    }
    tracing::debug!(
        dir = %dir.display(),
        profile = %files.profile,
        generated_at = %files.generated_at,
        file_count = files.file_count,
        "工具链清单与关键文件正常"
    );
    if let Some(record) = cached_record(services, app_version, &files).await {
        services.judges.set_toolchain_ready(&dir, record);
        tracing::info!(dir = %dir.display(), "GCC 工具链就绪（校验缓存命中）");
    } else {
        services.judges.set_toolchain_pending(&dir);
        tracing::info!(dir = %dir.display(), "GCC 工具链已定位，等待完整性校验");
    }
    services.judges.toolchain_status()
}

fn corrupt(
    services: &AppServices,
    dir: &Path,
    detail: ToolchainIntegrityDetail,
) -> ToolchainStatus {
    tracing::warn!(
        dir = %dir.display(),
        stage = %detail.stage,
        reason = ?detail.reason,
        problems = detail.problem_count(),
        "GCC 工具链自检未通过"
    );
    services.judges.set_toolchain_corrupt(dir, detail);
    services.judges.toolchain_status()
}

/// 缓存记录存在且三元组一致才算命中。
async fn cached_record(
    services: &AppServices,
    app_version: &str,
    files: &ToolchainFiles,
) -> Option<IntegrityRecord> {
    let raw = services.storage.toolchain_integrity().await.ok()??;
    let record: IntegrityRecord = serde_json::from_str(&raw).ok()?;
    record.matches(app_version, files).then_some(record)
}

/// (b) 级完整性校验（INS-003；架构 §11.4）：全量 SHA-256，在 `spawn_blocking` 里跑，
/// 字节进度按 ≥ [`PROGRESS_INTERVAL`] 节流后经 `on_progress` 推送（推送的是整份状态，`state` 仍为
/// `Checking` 并带 `progress`）。通过 → 写缓存并 `Ready`；不符 → `Corrupt` 带明细；关闸 → 中止、
/// 不写缓存也不改状态。状态为 `Missing` 时先重新定位一次（用户装好工具链后手动触发）。
pub async fn verify_toolchain(
    services: &AppServices,
    app_version: &str,
    on_progress: &(dyn Fn(&ToolchainStatus) + Sync),
) -> ToolchainStatus {
    verify_toolchain_with(services, app_version, toolchain::locate(), on_progress).await
}

/// 与 [`verify_toolchain`] 相同，但状态为 `Missing` 时用调用方注入的定位结果重新检查。
pub async fn verify_toolchain_with(
    services: &AppServices,
    app_version: &str,
    located: Result<PathBuf, OperationError>,
    on_progress: &(dyn Fn(&ToolchainStatus) + Sync),
) -> ToolchainStatus {
    let _guard = services.judges.verify_lock().lock().await;
    if services.judges.toolchain_status().dir.is_none() {
        let status = check_toolchain_with(services, app_version, located).await;
        if status.dir.is_none() {
            return status;
        }
    }
    let status = services.judges.toolchain_status();
    let Some(dir) = status.dir.clone() else {
        return status;
    };
    let dir = PathBuf::from(dir);
    let files = match ToolchainFiles::read(&dir) {
        Ok(files) => files,
        Err(detail) => return corrupt(services, &dir, detail),
    };
    if let Err(detail) = toolchain::check_key_files(&dir, &files) {
        return corrupt(services, &dir, detail);
    }
    // 手动触发时状态可能已是 Ready：校验期间回到 Checking，完成后再置 Ready。
    if status.state != ToolchainState::Checking {
        services.judges.set_toolchain_pending(&dir);
    }
    services.judges.set_toolchain_progress(0, files.total_bytes);
    let initial = services.judges.toolchain_status();
    on_progress(&initial);

    let started = Instant::now();
    let (tx, mut rx) = mpsc::unbounded_channel::<(u64, u64)>();
    let gate = services.gate.clone();
    let total_bytes = files.total_bytes;
    let files_for_blocking = files.clone();
    let dir_for_blocking = dir.clone();
    let mut handle = tokio::task::spawn_blocking(move || {
        toolchain::verify_full(
            &dir_for_blocking,
            &files_for_blocking,
            &|| gate.is_shutting_down(),
            &mut move |done, total| {
                let _ = tx.send((done, total));
            },
        )
    });
    let mut last_emit: Option<Instant> = None;
    let outcome = loop {
        tokio::select! {
            result = &mut handle => break result,
            Some((done, total)) = rx.recv() => {
                if last_emit.is_none_or(|at| at.elapsed() >= PROGRESS_INTERVAL) {
                    services.judges.set_toolchain_progress(done, total);
                    on_progress(&services.judges.toolchain_status());
                    last_emit = Some(Instant::now());
                }
            }
        }
    };
    drop(rx);
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match outcome {
        Ok(FullVerify::Intact) => {
            let record = IntegrityRecord::from_files(app_version, &files, now_rfc3339());
            if let Err(err) = services
                .storage
                .set_toolchain_integrity(&serde_json::to_string(&record).unwrap_or_default())
                .await
            {
                // 写不进缓存只影响下次启动要重算，不影响本次可用。
                tracing::warn!(error = %err, "写入工具链校验缓存失败");
            }
            services.judges.set_toolchain_ready(&dir, record);
            tracing::info!(dir = %dir.display(), file_count = files.file_count, total_bytes, elapsed_ms, "GCC 工具链完整性校验通过");
        }
        Ok(FullVerify::Damaged(detail)) => {
            tracing::warn!(dir = %dir.display(), elapsed_ms, stage = %detail.stage, problems = detail.problem_count(), truncated = detail.truncated, "GCC 工具链完整性校验未通过");
            services.judges.set_toolchain_corrupt(&dir, detail);
        }
        Ok(FullVerify::Aborted) => {
            tracing::info!(dir = %dir.display(), elapsed_ms, "工具链校验因关闭而中止");
            return services.judges.toolchain_status();
        }
        Err(err) => {
            tracing::error!(dir = %dir.display(), error = %err, "工具链校验任务异常");
            services.judges.set_toolchain_corrupt(
                &dir,
                toolchain::ToolchainIntegrityDetail::stage("internal"),
            );
        }
    }
    let final_status = services.judges.toolchain_status();
    on_progress(&final_status);
    final_status
}

pub async fn boot_context(
    services: &AppServices,
    app_version: &str,
) -> Result<BootContext, OperationError> {
    let user = services.users.current().await?;
    Ok(BootContext {
        session_id: services.session_id(),
        needs_profile: user.is_none(),
        user,
        data_dir: services.root.to_string_lossy().to_string(),
        app_version: app_version.to_string(),
        content_version: services.content.content_version().to_string(),
        toolchain: services.judges.toolchain_status(),
        last_shutdown_clean: services.startup.last_shutdown_clean,
        startup_warnings: services.startup.warnings.clone(),
    })
}
