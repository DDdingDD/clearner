//! 启动期清扫与崩溃恢复（架构 §9.2、§12.3 三条规则）。
//!
//! 这些操作只在启动期、单实例互斥量已持有时运行一次，因此不考虑与其它写入并发。
//! 原则：**绝不删除用户代码**——能修的修（模板重建、认领孤儿文件），修不了的只告警。

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use sqlx::FromRow;

use crate::code_files::{CODE_FILE_NAME, replace_file};
use crate::error::StorageError;
use crate::sqlite::{Storage, now_rfc3339};

/// 恢复流程需要的题目信息。storage 不读内容仓库，由应用层用内置题 / 阶段 1 的内容包实现。
pub trait ProblemTemplates: Send + Sync {
    /// 题目模板源码；题目未知时返回 `None`。
    fn template(&self, problem_id: &str) -> Option<String>;
    /// 题目内容版本；题目未知时返回 `None`。
    fn content_version(&self, problem_id: &str) -> Option<String>;
}

/// 题目未知时写入 `content_version` 列的占位值。
pub const UNKNOWN_CONTENT_VERSION: &str = "unknown";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryReport {
    /// 已删除的残留 `main.c.<rev>.tmp` 数量。
    pub removed_tmp_files: u32,
    /// 行在文件不在、已用模板重建的 `<userId>/<problemId>`。
    pub rebuilt_from_template: Vec<String>,
    /// 文件在行不在、已按文件建行的 `<userId>/<problemId>`。
    pub adopted_orphan_files: Vec<String>,
    /// 不影响启动但必须进日志的问题。
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct PendingCleanupRow {
    pub path: String,
    pub pid: Option<i64>,
    pub created_at: String,
}

impl Storage {
    /// 登记 `pending_cleanup`（Cancelling 超时 / 异常关闭时调用，§9.2 规则 12）。
    pub async fn add_pending_cleanup(
        &self,
        path: &Path,
        pid: Option<u32>,
    ) -> Result<(), StorageError> {
        sqlx::query(
            "INSERT OR IGNORE INTO pending_cleanup (path, pid, created_at) VALUES (?, ?, ?)",
        )
        .bind(path.to_string_lossy().to_string())
        .bind(pid.map(i64::from))
        .bind(now_rfc3339())
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// 取出并清空 `pending_cleanup`；调用方负责删除目录并在失败时重新登记。
    pub async fn drain_pending_cleanup(&self) -> Result<Vec<PendingCleanupRow>, StorageError> {
        let rows: Vec<PendingCleanupRow> = sqlx::query_as(
            "SELECT path, pid, created_at FROM pending_cleanup ORDER BY created_at, path",
        )
        .fetch_all(self.pool())
        .await?;
        sqlx::query("DELETE FROM pending_cleanup")
            .execute(self.pool())
            .await?;
        Ok(rows)
    }

    /// 删除 `<root>\tmp\*`（上次运行遗留的判题任务目录）。`JudgeService` 会按需重建。
    pub async fn sweep_tmp_dirs(&self) -> Result<Vec<PathBuf>, StorageError> {
        let tmp_root = self.root().join("tmp");
        let mut removed = Vec::new();
        let mut entries = match tokio::fs::read_dir(&tmp_root).await {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(removed),
            Err(e) => return Err(StorageError::io(&tmp_root, e)),
        };
        while let Some(entry) = entry(&mut entries, &tmp_root).await? {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            tokio::fs::remove_dir_all(&path)
                .await
                .map_err(|e| StorageError::io(&path, e))?;
            removed.push(path);
        }
        Ok(removed)
    }

    /// 架构 §12.3 三条崩溃规则：
    /// 1. 行在文件不在 → 用模板重建，保留 generation/revision；
    /// 2. 文件在行不在 → 以文件为准建行（generation=1、revision=1）；
    /// 3. 残留 `*.tmp` → 删除。
    ///
    /// 只遍历 `users` 表里有行的用户；孤儿用户目录只告警不动。
    pub async fn recover_code_dirs(
        &self,
        problems: &dyn ProblemTemplates,
    ) -> Result<RecoveryReport, StorageError> {
        let mut report = RecoveryReport::default();
        let users = self.list_users().await?;
        let users_root = self.root().join("users");
        for user in &users {
            let code_dir = users_root.join(&user.user_id).join("code");
            self.recover_user_code_dir(&user.user_id, &code_dir, problems, &mut report)
                .await?;
        }
        if let Ok(mut entries) = tokio::fs::read_dir(&users_root).await {
            let known: HashSet<&str> = users.iter().map(|u| u.user_id.as_str()).collect();
            while let Some(entry) = entry(&mut entries, &users_root).await? {
                let is_unknown = entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| !known.contains(name));
                if is_unknown {
                    report.warnings.push(format!(
                        "users 目录没有对应的 users 行，已跳过: {}",
                        entry.path().display()
                    ));
                }
            }
        }
        Ok(report)
    }

    async fn recover_user_code_dir(
        &self,
        user_id: &str,
        code_dir: &Path,
        problems: &dyn ProblemTemplates,
        report: &mut RecoveryReport,
    ) -> Result<(), StorageError> {
        let mut entries = match tokio::fs::read_dir(code_dir).await {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(StorageError::io(code_dir, e)),
        };
        while let Some(entry) = entry(&mut entries, code_dir).await? {
            let problem_dir = entry.path();
            if !problem_dir.is_dir() {
                report.warnings.push(format!(
                    "code 目录下的非目录项已忽略: {}",
                    problem_dir.display()
                ));
                continue;
            }
            let Some(problem_id) = entry.file_name().into_string().ok() else {
                report.warnings.push(format!(
                    "题目目录名不是 UTF-8，已跳过: {}",
                    problem_dir.display()
                ));
                continue;
            };

            // 规则 3：临时文件可能在 rename 前崩溃时残留，一律删除。
            remove_tmp_files(&problem_dir, report).await?;

            let main = problem_dir.join(CODE_FILE_NAME);
            let row = self.load_code_row(user_id, &problem_id).await?;
            match (row, main.is_file()) {
                (Some(row), false) => {
                    // 规则 1：用户代码已丢失，但 revision 不能倒退，用模板重建并保留 gen/rev。
                    match problems.template(&problem_id) {
                        Some(template) => {
                            replace_file(&main, template.as_bytes()).await?;
                            report
                                .rebuilt_from_template
                                .push(format!("{user_id}/{problem_id}"));
                            report.warnings.push(format!(
                                "problem_progress 有行但 main.c 缺失，已用模板重建（generation={} revision={}）: {user_id}/{problem_id}",
                                row.generation, row.revision
                            ));
                        }
                        None => report
                            .warnings
                            .push(format!("题目 {problem_id} 未知，无法为 {user_id} 重建模板")),
                    }
                }
                (None, true) => {
                    // 规则 2：以文件为准建行。
                    let content_version =
                        problems.content_version(&problem_id).unwrap_or_else(|| {
                            report.warnings.push(format!(
                                "题目 {problem_id} 未知，孤儿文件以 content_version=unknown 认领"
                            ));
                            UNKNOWN_CONTENT_VERSION.to_string()
                        });
                    self.insert_adopted_row(user_id, &problem_id, &main, &content_version)
                        .await?;
                    report
                        .adopted_orphan_files
                        .push(format!("{user_id}/{problem_id}"));
                }
                // 行与文件一致，或空目录：无需处理。
                (Some(_), true) | (None, false) => {}
            }
        }
        Ok(())
    }

    async fn insert_adopted_row(
        &self,
        user_id: &str,
        problem_id: &str,
        main: &Path,
        content_version: &str,
    ) -> Result<(), StorageError> {
        // OR IGNORE：并发下已有行就以行为准，不覆盖。
        sqlx::query(
            "INSERT OR IGNORE INTO problem_progress \
                 (user_id, problem_id, code_path, generation, revision, content_version, updated_at) \
             VALUES (?, ?, ?, 1, 1, ?, ?)",
        )
        .bind(user_id)
        .bind(problem_id)
        .bind(main.to_string_lossy().to_string())
        .bind(content_version)
        .bind(now_rfc3339())
        .execute(self.pool())
        .await?;
        Ok(())
    }
}

async fn entry(
    entries: &mut tokio::fs::ReadDir,
    context: &Path,
) -> Result<Option<tokio::fs::DirEntry>, StorageError> {
    entries
        .next_entry()
        .await
        .map_err(|e| StorageError::io(context, e))
}

async fn remove_tmp_files(dir: &Path, report: &mut RecoveryReport) -> Result<(), StorageError> {
    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(StorageError::io(dir, e)),
    };
    while let Some(entry) = entry(&mut entries, dir).await? {
        let path = entry.path();
        let is_tmp = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("tmp"));
        if is_tmp && path.is_file() {
            tokio::fs::remove_file(&path)
                .await
                .map_err(|e| StorageError::io(&path, e))?;
            report.removed_tmp_files += 1;
        }
    }
    Ok(())
}
