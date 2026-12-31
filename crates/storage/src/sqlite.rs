//! `SQLite` 连接、`PRAGMA` 与迁移（架构 §12.2）。
//!
//! 启用 WAL 与 busy timeout 避免后台写入与读取互相阻塞；迁移由 `sqlx::migrate!` 承载，
//! 迁移失败时保留原数据库并报错，绝不删库重建。

use std::path::{Path, PathBuf};
use std::time::Duration;

use sqlx::SqlitePool;
use sqlx::sqlite::{
    SqliteConnectOptions, SqliteConnection, SqliteJournalMode, SqlitePoolOptions,
    SqliteQueryResult, SqliteSynchronous,
};

use crate::error::StorageError;

/// 打开存储所需的全部参数：数据根目录（架构 §12.1 的 `%LOCALAPPDATA%\com.clearner.desktop`）。
#[derive(Debug, Clone)]
pub struct OpenOptions {
    pub root: PathBuf,
}

/// 一个已打开、已迁移的存储实例；所有 SQL 都从这里的 `pool` 发出。
#[derive(Debug, Clone)]
pub struct Storage {
    pool: SqlitePool,
    root: PathBuf,
}

impl Storage {
    pub const DB_FILE_NAME: &str = "clearner.db";

    /// 建目录 → 连接（WAL / NORMAL / 外键 / `busy_timeout`）→ 运行迁移。
    pub async fn open(opts: &OpenOptions) -> Result<Self, StorageError> {
        tokio::fs::create_dir_all(&opts.root)
            .await
            .map_err(|e| StorageError::io(&opts.root, e))?;
        let db_path = opts.root.join(Self::DB_FILE_NAME);
        let options = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await
            .map_err(|e| classify_connect_error(&e))?;
        // 迁移失败保留原数据库并提示（架构 §12.2 实现要求）。
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .map_err(|e| {
                if is_not_a_database(&e.to_string()) {
                    StorageError::Corrupt(e.to_string())
                } else {
                    StorageError::Migration(e.to_string())
                }
            })?;
        Ok(Self {
            pool,
            root: opts.root.clone(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn db_path(&self) -> PathBuf {
        self.root.join(Self::DB_FILE_NAME)
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// 当前日志模式（测试断言 WAL 生效）。
    pub async fn journal_mode(&self) -> Result<String, StorageError> {
        let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(&self.pool)
            .await?;
        Ok(mode)
    }

    /// 外键约束是否开启（测试断言）。
    pub async fn foreign_keys_enabled(&self) -> Result<bool, StorageError> {
        let enabled: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&self.pool)
            .await?;
        Ok(enabled != 0)
    }

    /// 已应用的迁移数量（测试断言 `_sqlx_migrations` 承载版本）。
    pub async fn applied_migration_count(&self) -> Result<i64, StorageError> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
            .fetch_one(&self.pool)
            .await?;
        Ok(count)
    }
}

/// `SQLite` 对非数据库文件的报错文本（`SQLITE_NOTADB`），可能在连接期或首次迁移时出现。
fn is_not_a_database(text: &str) -> bool {
    text.contains("not a database") || text.contains("malformed")
}

fn classify_connect_error(error: &sqlx::Error) -> StorageError {
    let text = error.to_string();
    if is_not_a_database(&text) {
        StorageError::Corrupt(text)
    } else {
        StorageError::Connect(text)
    }
}

/// 当前 UTC 时间的 RFC 3339 文本（所有时间戳列统一格式）。
pub(crate) fn now_rfc3339() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

/// `rows_affected` 收窄为 `u32`（清空进度 / 删除档案的报告与测试断言用）。
pub(crate) fn affected(result: &SqliteQueryResult) -> u32 {
    u32::try_from(result.rows_affected()).unwrap_or(u32::MAX)
}

/// 事务内删除某用户在 `table` 的全部行并返回删除数。清空进度与删除档案共用；
/// 表名只能来自本 crate 的固定字面量，不是外部输入。
pub(crate) async fn delete_where_user(
    tx: &mut SqliteConnection,
    table: &str,
    user_id: &str,
) -> Result<u32, StorageError> {
    let result = sqlx::query(&format!("DELETE FROM {table} WHERE user_id = ?"))
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    Ok(affected(&result))
}
