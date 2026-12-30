//! 日志初始化（架构 §11.3、§14.3）：`logs/clearner.log.<date>` 按天轮转、最多 7 份，
//! 启动时清扫到总量 ≤ 32 MiB；`CLEARNER_TRACE=1` 或 debug 构建同时输出到 stderr。
//!
//! 总量上限只能靠启动期清扫：`tracing-appender` 0.2 没有按大小轮转，只在轮转时按份数清理。
//! 清扫必须在构建 appender 之前——它会立刻打开当天文件，之后再删会因句柄占用失败。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::{EnvFilter, Layer};

/// 轮转保留的最大份数（tracing-appender 在轮转时清理，启动期清扫用同一常量）。
pub const MAX_LOG_FILES: usize = 7;
/// 全部日志文件的总大小上限。
pub const MAX_LOG_TOTAL_BYTES: u64 = 32 * 1024 * 1024;
/// 轮转文件名：`clearner.log.YYYY-MM-DD`。
const LOG_PREFIX: &str = "clearner.log.";

/// 启动期清扫结果（只用于日志）。
#[derive(Debug, Default)]
struct SweepReport {
    removed: Vec<PathBuf>,
    removed_bytes: u64,
    kept_files: usize,
    kept_bytes: u64,
}

/// 返回的 `WorkerGuard` 必须被持有到退出，否则缓冲中的日志会被截断。
pub fn init(root: &Path, verbose: bool) -> Result<WorkerGuard, String> {
    let dir = application::log_dir(root);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("创建日志目录失败（{}）：{e}", dir.display()))?;
    let sweep = sweep_logs(&dir, MAX_LOG_FILES, MAX_LOG_TOTAL_BYTES);
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("clearner.log")
        .max_log_files(MAX_LOG_FILES)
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
    match sweep {
        Ok(report) if !report.removed.is_empty() => tracing::info!(
            removed = report.removed.len(),
            removed_bytes = report.removed_bytes,
            kept_files = report.kept_files,
            kept_bytes = report.kept_bytes,
            "日志清扫"
        ),
        Ok(_) => {}
        Err(err) => {
            tracing::warn!(error = %err, dir = %dir.display(), "日志清扫失败（不阻止启动）");
        }
    }
    Ok(guard)
}

/// 从最旧开始删，直到「份数 ≤ `max_files` 且总量 ≤ `max_total_bytes`」。
/// 只认 `clearner.log.YYYY-MM-DD` 普通文件；其它文件与子目录不碰。删除失败即返回错误，不跳过旧文件去删新的。
fn sweep_logs(dir: &Path, max_files: usize, max_total_bytes: u64) -> io::Result<SweepReport> {
    let files = list_log_files(dir)?;
    let mut total: u64 = files.iter().map(|(_, len)| *len).sum();
    let mut keep_from = 0;
    while keep_from < files.len()
        && (files.len() - keep_from > max_files || total > max_total_bytes)
    {
        total = total.saturating_sub(files[keep_from].1);
        keep_from += 1;
    }
    let mut report = SweepReport {
        kept_files: files.len() - keep_from,
        kept_bytes: total,
        ..SweepReport::default()
    };
    for (path, len) in &files[..keep_from] {
        fs::remove_file(path)?;
        report.removed.push(path.clone());
        report.removed_bytes += len;
    }
    Ok(report)
}

/// 目录下形如 `clearner.log.YYYY-MM-DD` 的普通文件，按文件名字典序（即日期序，最旧在前）。
fn list_log_files(dir: &Path) -> io::Result<Vec<(PathBuf, u64)>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Some(rest) = name.strip_prefix(LOG_PREFIX) else {
            continue;
        };
        if !is_date(rest) {
            continue;
        }
        let meta = entry.metadata()?;
        if meta.is_file() {
            files.push((entry.path(), meta.len()));
        }
    }
    files.sort_by(|a, b| a.0.file_name().cmp(&b.0.file_name()));
    Ok(files)
}

/// `YYYY-MM-DD`（只看形状，不校验月份 / 日期范围）。
fn is_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 10
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..].iter().all(u8::is_ascii_digit)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_log(dir: &Path, date: &str, bytes: usize) -> PathBuf {
        let path = dir.join(format!("{LOG_PREFIX}{date}"));
        fs::write(&path, vec![0u8; bytes]).expect("写日志文件");
        path
    }

    #[test]
    fn sweep_keeps_newest_files_up_to_max() {
        let temp = tempfile::tempdir().expect("临时目录");
        for day in 1..=10 {
            write_log(temp.path(), &format!("2026-01-{day:02}"), 100);
        }
        let report = sweep_logs(temp.path(), 7, u64::MAX).expect("清扫");
        assert_eq!(report.removed.len(), 3);
        assert_eq!(report.removed_bytes, 300);
        assert_eq!(report.kept_files, 7);
        assert_eq!(report.kept_bytes, 700);
        assert!(!temp.path().join("clearner.log.2026-01-03").exists());
        assert!(temp.path().join("clearner.log.2026-01-04").exists());
        assert!(temp.path().join("clearner.log.2026-01-10").exists());
    }

    #[test]
    fn sweep_enforces_total_cap_oldest_first() {
        let temp = tempfile::tempdir().expect("临时目录");
        // 三份各 10 MiB，上限 25 MiB → 删最旧一份，剩 20 MiB。
        let mib: u64 = 1024 * 1024;
        for day in 1..=3 {
            write_log(
                temp.path(),
                &format!("2026-02-{day:02}"),
                usize::try_from(10 * mib).expect("usize"),
            );
        }
        let report = sweep_logs(temp.path(), 7, 25 * mib).expect("清扫");
        assert_eq!(report.removed.len(), 1);
        assert_eq!(report.removed_bytes, 10 * mib);
        assert_eq!(report.kept_files, 2);
        assert_eq!(report.kept_bytes, 20 * mib);
        assert!(!temp.path().join("clearner.log.2026-02-01").exists());
        assert!(temp.path().join("clearner.log.2026-02-03").exists());
    }

    #[test]
    fn sweep_ignores_foreign_files_and_dirs() {
        let temp = tempfile::tempdir().expect("临时目录");
        fs::write(temp.path().join("clearner.log"), b"x").expect("无日期");
        fs::write(temp.path().join("clearner.log.2026-1-1"), b"x").expect("日期格式不对");
        fs::write(temp.path().join("other.log.2026-01-01"), b"x").expect("别的前缀");
        fs::create_dir(temp.path().join("clearner.log.2026-01-02")).expect("同名目录");
        write_log(temp.path(), "2026-01-03", 10);
        // 上限 0 → 唯一合法文件也会被删，其余原样不动。
        let report = sweep_logs(temp.path(), 7, 0).expect("清扫");
        assert_eq!(report.removed.len(), 1);
        assert!(report.removed[0].ends_with("clearner.log.2026-01-03"));
        assert_eq!(report.kept_files, 0);
        assert!(temp.path().join("clearner.log").exists());
        assert!(temp.path().join("clearner.log.2026-1-1").exists());
        assert!(temp.path().join("other.log.2026-01-01").exists());
        assert!(temp.path().join("clearner.log.2026-01-02").is_dir());
    }

    #[test]
    fn sweep_on_missing_dir_is_error() {
        let temp = tempfile::tempdir().expect("临时目录");
        let err = sweep_logs(&temp.path().join("nope"), 7, 0).expect_err("目录不存在");
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }
}
