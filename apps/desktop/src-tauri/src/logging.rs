//! 日志初始化（架构 §11.3）：`logs/clearner.log.<date>` 按天轮转、保留 7 份；
//! `CLEARNER_TRACE=1` 或 debug 构建同时输出到 stderr。

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::{EnvFilter, Layer};

/// 返回的 `WorkerGuard` 必须被持有到退出，否则缓冲中的日志会被截断。
pub fn init(root: &Path, verbose: bool) -> Result<WorkerGuard, String> {
    let dir = application::log_dir(root);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("创建日志目录失败（{}）：{e}", dir.display()))?;
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("clearner.log")
        .max_log_files(7)
        .build(&dir)
        .map_err(|e| format!("初始化日志轮转失败：{e}"))?;
    let (writer, guard) = tracing_appender::non_blocking(appender);

    let default_level = if verbose { "debug" } else { "info" };
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_level));

    let file_layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(writer)
        .with_filter(filter.clone());
    let installed = if verbose {
        let stderr_layer = tracing_subscriber::fmt::layer()
            .with_writer(std::io::stderr)
            .with_filter(filter);
        tracing::subscriber::set_global_default(
            tracing_subscriber::registry()
                .with(file_layer)
                .with(stderr_layer),
        )
    } else {
        tracing::subscriber::set_global_default(tracing_subscriber::registry().with(file_layer))
    };
    installed.map_err(|e| format!("安装 tracing subscriber 失败：{e}"))?;
    Ok(guard)
}
