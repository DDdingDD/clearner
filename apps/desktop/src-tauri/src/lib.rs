//! Tauri 桌面壳（架构 §6、§8、§9）：参数转换、事件转发与窗口生命周期。
//! 判题决策全在 `judge-core`，用例编排在 `application`；这里不写任何分类逻辑。

pub mod commands;
pub mod dto;
pub mod events;
pub mod logging;
pub mod state;
pub mod window;

use std::sync::Arc;
use std::time::Instant;

use application::TaskFuture;
use tauri::{Builder, Manager, WindowEvent};

use crate::state::AppState;

/// 判题任务由 Tauri 的 tokio 运行时派发（R4）；测试侧用 `application::tokio_spawner`。
fn spawner() -> application::Spawner {
    Arc::new(|future: TaskFuture| {
        tauri::async_runtime::spawn(future);
    })
}

pub fn run() {
    let app_started = Instant::now();
    Builder::default()
        // ① 必须是第一个插件：第二实例在插件初始化阶段就退出，不进入 setup，不碰数据库（INS-007）。
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            window::focus_main(app);
        }))
        .setup(move |app| {
            let root = application::data_root()
                .map_err(|err| format!("数据目录不可用：{}", err.message))?;
            let verbose = cfg!(debug_assertions) || std::env::var_os("CLEARNER_TRACE").is_some();
            let log_guard = logging::init(&root, verbose)?;
            tracing::info!(
                version = env!("CARGO_PKG_VERSION"),
                data_dir = %root.display(),
                elapsed_ms = app_started.elapsed().as_millis(),
                "Clearner 启动"
            );

            // 内容包是只读磁盘目录，先于数据库打开：内容损坏时不带着半套内容启动（架构 §16.1）。
            let content = application::load_default_content()
                .map_err(|err| format!("内容包不可用：{} ({:?})", err.message, err.code))?;
            let services =
                tauri::async_runtime::block_on(application::bootstrap(root, content, spawner()))
                    .map_err(|err| format!("初始化数据目录失败：{}", err.message))?;
            if !services.startup.warnings.is_empty() {
                tracing::warn!(warnings = ?services.startup.warnings, "启动期清扫有告警");
            }
            if services.startup.last_shutdown_clean == Some(false) {
                tracing::warn!("上次未正常退出");
            }
            let services = Arc::new(services);
            app.manage(AppState::new(Arc::clone(&services), log_guard, app_started));
            tracing::info!(elapsed_ms = app_started.elapsed().as_millis(), "setup 完成");

            // ② 工具链自检异步执行，不阻塞首屏（INS-003、架构 §11.4）：(a) 级定位 + 清单 + 关键文件
            //    + 缓存比对；缓存未命中（首启 / 升级 / 工具链变更）接着跑 (b) 级全量校验。
            //    两者都经 `toolchain-status` 事件推送（进度 ≥ 100 ms 节流）。
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let status =
                    application::check_toolchain(&services, env!("CARGO_PKG_VERSION")).await;
                events::emit_toolchain_status(&handle, &status);
                if status.state == application::ToolchainState::Checking {
                    let emit_handle = handle.clone();
                    application::verify_toolchain(
                        &services,
                        env!("CARGO_PKG_VERSION"),
                        &|progress| events::emit_toolchain_status(&emit_handle, progress),
                    )
                    .await;
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_boot_context,
            commands::create_user,
            commands::list_users,
            commands::switch_user,
            commands::rename_user,
            commands::delete_user,
            commands::clear_progress,
            commands::get_third_party_notices,
            commands::get_license_text,
            commands::verify_toolchain,
            commands::list_problems,
            commands::get_problem,
            commands::get_solution,
            commands::get_learning_path,
            commands::get_tutorial,
            commands::update_tutorial_progress,
            commands::get_settings,
            commands::set_settings,
            commands::load_code,
            commands::save_code,
            commands::reset_code,
            commands::start_judge,
            commands::cancel_judge,
            commands::get_current_judge,
            commands::get_judge_result,
            commands::get_quiz,
            commands::submit_quiz,
            commands::get_quiz_history,
            commands::get_quiz_result,
            commands::save_quiz_draft,
            commands::confirm_close,
            commands::cancel_close,
            commands::report_startup,
        ])
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                window::begin_close(window.app_handle());
            }
        })
        .run(tauri::generate_context!())
        .expect("Tauri 应用异常退出");
}
