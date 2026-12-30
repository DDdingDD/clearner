//! 启动编排（架构 §9.2 启动流程、§11.4 工具链自检；INS-003）。
//!
//! [`bootstrap`] 只做首屏前必须完成的事：打开存储 → 启动期清扫 → 组装服务。
//! 内容包由调用方先经 [`crate::content_source::load_default_content`] 定位并加载：内容损坏时
//! 不组装服务（`CONTENT_CORRUPT`），不会带着半套内容启动。工具链定位由 [`check_toolchain`]
//! 单独提供，桌面层在后台执行并推送 `toolchain-status` 事件，不阻塞首屏。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use content::ContentPack;
use judge_core::OperationError;
use serde::Serialize;
use storage::{OpenOptions, RecoveryReport, Storage};

use crate::code::CodeService;
use crate::content_source::ContentTemplates;
use crate::judge::{JudgeManager, Spawner, ToolchainState, ToolchainStatus};
use crate::learning::LearningService;
use crate::problems::ProblemService;
use crate::quiz::QuizService;
use crate::session::{Coordination, SessionRing, new_coordination};
use crate::settings::SettingsService;
use crate::shutdown::ShutdownGate;
use crate::toolchain;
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

/// 定位工具链并安装到判题管理器。失败只更新状态（INS-003：运行/提交按钮禁用并提示），
/// 不影响首屏。
pub fn check_toolchain(services: &AppServices) -> ToolchainStatus {
    match toolchain::locate() {
        Ok(dir) => {
            services.judges.set_toolchain(&dir);
            tracing::info!(dir = %dir.display(), "GCC 工具链就绪");
            services.judges.toolchain_status()
        }
        Err(err) => {
            tracing::warn!(code = %err.code, detail = %err.detail, "{}", err.message);
            let status = ToolchainStatus {
                state: ToolchainState::Missing,
                summary: err.message,
                dir: None,
            };
            services.judges.set_toolchain_missing(status.clone());
            status
        }
    }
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
