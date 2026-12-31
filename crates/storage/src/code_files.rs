//! 代码文件与 `problem_progress` 行（架构 §12.1 布局、§12.3 文件一致性）。
//!
//! 保存顺序固定为：**写同目录临时文件 → fsync → 原子替换 `main.c` → 提交数据库推进 revision**。
//! 原子替换只防止「文件写了一半」；陈旧写防护由应用层按 `(userId, problemId)` 临界区内的
//! generation/revision 规则负责，本模块只做兜底校验（必须在替换文件之前，因为文件替换无法回滚）。

use std::path::{Path, PathBuf};

use serde::Serialize;
use sqlx::FromRow;

use crate::error::StorageError;
use crate::sqlite::{Storage, now_rfc3339};

pub const CODE_FILE_NAME: &str = "main.c";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct CodeRow {
    pub problem_id: String,
    pub generation: i64,
    pub revision: i64,
    pub code_path: String,
    pub content_version: String,
    pub updated_at: String,
}

/// 一题的持久化状态 + 文件内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredCode {
    pub row: CodeRow,
    pub source: String,
}

impl Storage {
    /// `%LOCALAPPDATA%\com.clearner.desktop\users\<userId>\code\<problemId>\main.c`：路径只由后端根据已验证的 ID 生成（§12.3 第 1 条）。
    pub fn code_path(&self, user_id: &str, problem_id: &str) -> PathBuf {
        self.root()
            .join("users")
            .join(user_id)
            .join("code")
            .join(problem_id)
            .join(CODE_FILE_NAME)
    }

    /// 判题临时根目录 `%LOCALAPPDATA%\com.clearner.desktop\tmp\<userId>`：必须含 `userId` 段（§12.1）。
    /// `JudgeService` 会在其下创建 `<taskId>/`，任务 ID 形如 `judge-<uuid>`。
    pub fn tmp_root(&self, user_id: &str) -> PathBuf {
        self.root().join("tmp").join(user_id)
    }

    /// 用户目录 `%LOCALAPPDATA%\com.clearner.desktop\users\<userId>`：删除档案时整目录移除（USR-006）。
    pub fn user_root(&self, user_id: &str) -> PathBuf {
        self.root().join("users").join(user_id)
    }

    pub async fn load_code_row(
        &self,
        user_id: &str,
        problem_id: &str,
    ) -> Result<Option<CodeRow>, StorageError> {
        sqlx::query_as::<_, CodeRow>(
            "SELECT problem_id, generation, revision, code_path, content_version, updated_at \
             FROM problem_progress WHERE user_id = ? AND problem_id = ?",
        )
        .bind(user_id)
        .bind(problem_id)
        .fetch_optional(self.pool())
        .await
        .map_err(Into::into)
    }

    /// 读行 + 读文件。行存在但文件缺失返回 `Ok(None)`：启动期恢复（`recovery`）应已重建，这里只是不让读失败炸掉。
    /// 文件位置按 ID 重新派生，不信任行里的 `code_path`（§12.3 第 1 条）。
    pub async fn load_code(
        &self,
        user_id: &str,
        problem_id: &str,
    ) -> Result<Option<StoredCode>, StorageError> {
        let Some(row) = self.load_code_row(user_id, problem_id).await? else {
            return Ok(None);
        };
        let path = self.code_path(user_id, problem_id);
        if !path.is_file() {
            tracing::warn!(problem_id, user_id, path = %path.display(), "problem_progress 有行但代码文件缺失");
            return Ok(None);
        }
        let source = read_text(&path).await?;
        Ok(Some(StoredCode { row, source }))
    }

    /// 全部进度行（含 `user_id`），供启动期恢复遍历（`recovery`）。
    pub async fn list_progress_rows(&self) -> Result<Vec<ProgressRow>, StorageError> {
        sqlx::query_as::<_, ProgressRow>(
            "SELECT user_id, problem_id, generation, revision, code_path, content_version, updated_at, \
                    completed_at, completed_content_version, last_task_id \
             FROM problem_progress ORDER BY user_id, problem_id",
        )
        .fetch_all(self.pool())
        .await
        .map_err(Into::into)
    }

    /// 某用户的全部进度行：练习列表与学习路径据此派生完成状态 / 内容版本提示（恒定一次查询）。
    pub async fn progress_rows(&self, user_id: &str) -> Result<Vec<ProgressRow>, StorageError> {
        sqlx::query_as::<_, ProgressRow>(
            "SELECT user_id, problem_id, generation, revision, code_path, content_version, updated_at, \
                    completed_at, completed_content_version, last_task_id \
             FROM problem_progress WHERE user_id = ? ORDER BY problem_id",
        )
        .bind(user_id)
        .fetch_all(self.pool())
        .await
        .map_err(Into::into)
    }

    /// 按 §12.3 固定顺序保存；`generation/revision` 由调用方（应用层临界区）保证单调。
    pub async fn save_code(
        &self,
        user_id: &str,
        problem_id: &str,
        source: &str,
        generation: i64,
        revision: i64,
        content_version: &str,
    ) -> Result<CodeRow, StorageError> {
        let path = self.code_path(user_id, problem_id);
        let dir = path.parent().ok_or_else(|| {
            StorageError::Internal(format!("代码路径没有父目录: {}", path.display()))
        })?;
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| StorageError::io(dir, e))?;

        // 兜底校验（应用层已校验）：必须在替换文件之前完成。
        let current = self.load_code_row(user_id, problem_id).await?;
        check_stale(current.as_ref(), generation, revision)?;

        // 写同目录临时文件 → fsync → 原子替换（Windows 上 std::fs::rename 即 MoveFileExW REPLACE_EXISTING）。
        let tmp = dir.join(format!("{CODE_FILE_NAME}.{revision}.tmp"));
        write_synced(&tmp, source.as_bytes()).await?;
        tokio::fs::rename(&tmp, &path)
            .await
            .map_err(|e| StorageError::io(&path, e))?;

        // 提交数据库推进 revision。WHERE 守卫为 0 行说明应用层临界区被绕过：文件已是新内容，必须记错误。
        let updated_at = now_rfc3339();
        let result = sqlx::query(
            "INSERT INTO problem_progress \
                 (user_id, problem_id, code_path, generation, revision, content_version, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(user_id, problem_id) DO UPDATE SET \
                 code_path = excluded.code_path, generation = excluded.generation, \
                 revision = excluded.revision, content_version = excluded.content_version, \
                 updated_at = excluded.updated_at \
             WHERE excluded.revision > problem_progress.revision",
        )
        .bind(user_id)
        .bind(problem_id)
        .bind(path.to_string_lossy().to_string())
        .bind(generation)
        .bind(revision)
        .bind(content_version)
        .bind(&updated_at)
        .execute(self.pool())
        .await?;
        if result.rows_affected() == 0 {
            return Err(StorageError::Internal(format!(
                "revision 守卫拒绝写入: user={user_id} problem={problem_id} requested revision={revision}"
            )));
        }
        Ok(CodeRow {
            problem_id: problem_id.to_string(),
            generation,
            revision,
            code_path: path.to_string_lossy().to_string(),
            content_version: content_version.to_string(),
            updated_at,
        })
    }

    /// 恢复模板（SAV-005 / RST-001～005）：generation + 1、revision 归 1、文件换成当前模板，
    /// 不触碰 `completed_at`（RST-008）。
    ///
    /// 与 `save_code` 的顺序相反，这里**先提交数据库再替换文件**：重置是破坏性操作，
    /// 若文件替换失败，用户至少还能从磁盘上找回旧代码（行已指向新 generation，再重置一次即可）；
    /// 反过来先换文件会在提交失败时让旧代码无迹可寻。`save_code` 的 revision 守卫会拒绝
    /// 「revision 归 1」，所以这里用独立的 `generation = old_generation` 守卫。
    pub async fn reset_code(
        &self,
        user_id: &str,
        problem_id: &str,
        template: &str,
        old_generation: i64,
        content_version: &str,
    ) -> Result<CodeRow, StorageError> {
        let current = self.load_code_row(user_id, problem_id).await?;
        let generation = match &current {
            // 尚未保存过：编辑器本来就在模板上，首次重置直接落模板行。
            None if old_generation == 1 => 1,
            None => {
                return Err(StorageError::StaleGeneration {
                    current: 1,
                    requested: old_generation,
                });
            }
            Some(row) if row.generation == old_generation => old_generation + 1,
            Some(row) => {
                return Err(StorageError::StaleGeneration {
                    current: row.generation,
                    requested: old_generation,
                });
            }
        };

        let path = self.code_path(user_id, problem_id);
        let updated_at = now_rfc3339();
        let result = sqlx::query(
            "INSERT INTO problem_progress \
                 (user_id, problem_id, code_path, generation, revision, content_version, updated_at) \
             VALUES (?, ?, ?, ?, 1, ?, ?) \
             ON CONFLICT(user_id, problem_id) DO UPDATE SET \
                 code_path = excluded.code_path, generation = excluded.generation, revision = 1, \
                 content_version = excluded.content_version, updated_at = excluded.updated_at \
             WHERE problem_progress.generation = ?",
        )
        .bind(user_id)
        .bind(problem_id)
        .bind(path.to_string_lossy().to_string())
        .bind(generation)
        .bind(content_version)
        .bind(&updated_at)
        .bind(old_generation)
        .execute(self.pool())
        .await?;
        if result.rows_affected() == 0 {
            return Err(StorageError::Internal(format!(
                "generation 守卫拒绝重置: user={user_id} problem={problem_id} requested generation={old_generation}"
            )));
        }

        let dir = path.parent().ok_or_else(|| {
            StorageError::Internal(format!("代码路径没有父目录: {}", path.display()))
        })?;
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| StorageError::io(dir, e))?;
        let tmp = dir.join(format!("{CODE_FILE_NAME}.reset.tmp"));
        write_synced(&tmp, template.as_bytes()).await?;
        tokio::fs::rename(&tmp, &path)
            .await
            .map_err(|e| StorageError::io(&path, e))?;

        Ok(CodeRow {
            problem_id: problem_id.to_string(),
            generation,
            revision: 1,
            code_path: path.to_string_lossy().to_string(),
            content_version: content_version.to_string(),
            updated_at,
        })
    }
}

/// 带归属用户的进度行；只在后端内部（恢复流程、测试断言）使用，不进 DTO。
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ProgressRow {
    pub user_id: String,
    pub problem_id: String,
    pub generation: i64,
    pub revision: i64,
    pub code_path: String,
    pub content_version: String,
    pub updated_at: String,
    /// SUBMIT + AC 的时间（JDG-009）；`None` = 尚未完成。
    pub completed_at: Option<String>,
    pub completed_content_version: Option<String>,
    pub last_task_id: Option<String>,
}

/// 应用层已校验过；这里是最后一道闸。无行时只接受 generation == 1 的首次保存。
fn check_stale(
    current: Option<&CodeRow>,
    generation: i64,
    revision: i64,
) -> Result<(), StorageError> {
    match current {
        None => {
            if generation != 1 || revision < 1 {
                return Err(StorageError::StaleGeneration {
                    current: 1,
                    requested: generation,
                });
            }
        }
        Some(row) => {
            if row.generation != generation {
                return Err(StorageError::StaleGeneration {
                    current: row.generation,
                    requested: generation,
                });
            }
            if revision <= row.revision {
                return Err(StorageError::StaleRevision {
                    current: row.revision,
                    requested: revision,
                });
            }
        }
    }
    Ok(())
}

async fn read_text(path: &Path) -> Result<String, StorageError> {
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|e| StorageError::io(path, e))?;
    String::from_utf8(bytes).map_err(|e| {
        StorageError::Internal(format!("代码文件不是 UTF-8（{}）: {e}", path.display()))
    })
}

/// 写满后 `sync_all`，确保后续原子替换看到的都是完整内容（§12.3 第 3 条）。
pub(crate) async fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    use tokio::io::AsyncWriteExt;
    let mut file = tokio::fs::File::create(path)
        .await
        .map_err(|e| StorageError::io(path, e))?;
    file.write_all(bytes)
        .await
        .map_err(|e| StorageError::io(path, e))?;
    file.sync_all()
        .await
        .map_err(|e| StorageError::io(path, e))?;
    Ok(())
}

/// 原子替换目标文件（供恢复流程复用同一套写法）。
pub(crate) async fn replace_file(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    let dir = path
        .parent()
        .ok_or_else(|| StorageError::Internal(format!("路径没有父目录: {}", path.display())))?;
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|e| StorageError::io(dir, e))?;
    let tmp = dir.join(format!(
        "{}.recovery.tmp",
        path.file_name().map_or_else(
            || CODE_FILE_NAME.to_string(),
            |n| n.to_string_lossy().to_string()
        )
    ));
    write_synced(&tmp, bytes).await?;
    tokio::fs::rename(&tmp, path)
        .await
        .map_err(|e| StorageError::io(path, e))
}
