//! 代码保存、加载与重置（架构 §7.3、§9.4、§12.3）。
//!
//! 每个 `(userId, problemId)` 一把异步临界区：保存 / 判题前保存 / 重置在临界区内做
//! sessionId → generation → revision 校验并写盘，串行化同一题的所有写入。
//! 陈旧写一律拒绝（`STALE_GENERATION` / `STALE_REVISION`），文件保持最后一次成功保存的内容。
//! 写入口都先取应用级协调区读锁（与切换用户 / 清空进度的写锁互斥，见 [`crate::session`]）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use content::ContentPack;
use judge_core::{OperationError, OperationErrorCode, ResourceLimits};
use serde::{Deserialize, Serialize};
use storage::{CodeRow, Storage};

use crate::session::Coordination;
use crate::shutdown::ShutdownGate;
use crate::user::UserService;

/// 前端在每个请求里携带的身份：`userId` 决定目录归属，`sessionId` 绑定本次应用进程（架构 §7.3）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserContext {
    pub user_id: String,
    pub session_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveCodeRequest {
    pub problem_id: String,
    pub source: String,
    /// 前端看到的 generation；与后端不一致即 `STALE_GENERATION`。
    pub generation: i64,
    /// 前端看到的 revision（If-Match 语义）；与后端当前值不一致即 `STALE_REVISION`，一致则写入 `revision + 1`。
    /// 没有行时视为 0。
    pub revision: i64,
}

/// `load_code` 的返回：源码 + 版本三元组。题面与用例走 `get_problem`（架构 §7.4）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeSnapshot {
    pub problem_id: String,
    pub source: String,
    pub generation: i64,
    pub revision: i64,
}

/// `reset_code` 的返回：推进后的行 + 模板全文，前端据此重新绑定编辑器（RST-007）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResetCodeResult {
    pub row: CodeRow,
    pub template: String,
}

type ProblemLock = Arc<tokio::sync::Mutex<()>>;

#[derive(Debug, Clone)]
pub struct CodeService {
    storage: Arc<Storage>,
    users: Arc<UserService>,
    content: Arc<ContentPack>,
    gate: Arc<ShutdownGate>,
    coordination: Coordination,
    locks: Arc<Mutex<HashMap<(String, String), ProblemLock>>>,
}

impl CodeService {
    pub fn new(
        storage: Arc<Storage>,
        users: Arc<UserService>,
        content: Arc<ContentPack>,
        gate: Arc<ShutdownGate>,
        coordination: Coordination,
    ) -> Self {
        Self {
            storage,
            users,
            content,
            gate,
            coordination,
            locks: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// 只校验身份（判题管理器在进入单任务临界区之前调用）。
    pub async fn check_session(&self, ctx: &UserContext) -> Result<(), OperationError> {
        self.users.check_session(ctx).await
    }

    /// 读源码；没有行也没有文件时返回模板（generation=1、revision=0）。
    pub async fn load(
        &self,
        ctx: &UserContext,
        problem_id: &str,
    ) -> Result<CodeSnapshot, OperationError> {
        self.check_session(ctx).await?;
        let Some(problem) = self.content.problem(problem_id) else {
            return Err(content_not_found(problem_id));
        };
        let lock = self.lock_for(&ctx.user_id, problem_id);
        let _guard = lock.lock().await;

        let stored = self.storage.load_code(&ctx.user_id, problem_id).await?;
        let (source, generation, revision) = match stored {
            Some(stored) => (stored.source, stored.row.generation, stored.row.revision),
            // 行在文件不在（恢复流程应已修复）：沿用行的 gen/rev，下一次保存推进 revision。
            None => match self.storage.load_code_row(&ctx.user_id, problem_id).await? {
                Some(row) => (problem.template.clone(), row.generation, row.revision),
                None => (problem.template.clone(), 1, 0),
            },
        };
        Ok(CodeSnapshot {
            problem_id: problem_id.to_string(),
            source,
            generation,
            revision,
        })
    }

    /// 保存：协调区读锁 → [`Self::save_locked`]。
    pub async fn save(
        &self,
        ctx: &UserContext,
        req: &SaveCodeRequest,
    ) -> Result<CodeRow, OperationError> {
        let _coordination = self.coordination.read().await;
        self.save_locked(ctx, req).await
    }

    /// 关闸检查 → 身份 → 题目 → 大小 → 临界区内校验版本并写盘。
    /// 调用方必须已持有协调区读锁（[`Self::save`] 或判题管理器的 `start`）；不要再在这里取锁，
    /// 否则与排队中的写锁互相等待。
    pub(crate) async fn save_locked(
        &self,
        ctx: &UserContext,
        req: &SaveCodeRequest,
    ) -> Result<CodeRow, OperationError> {
        self.gate.check()?;
        self.check_session(ctx).await?;
        if self.content.problem(&req.problem_id).is_none() {
            return Err(content_not_found(&req.problem_id));
        }
        let limit = ResourceLimits::default().source_save_limit_bytes;
        let bytes = req.source.len() as u64;
        if bytes > limit {
            return Err(
                OperationError::from_code(OperationErrorCode::SourceTooLarge)
                    .with_detail(serde_json::json!({ "actualBytes": bytes, "limitBytes": limit })),
            );
        }

        let lock = self.lock_for(&ctx.user_id, &req.problem_id);
        let _guard = lock.lock().await;
        let current = self
            .storage
            .load_code_row(&ctx.user_id, &req.problem_id)
            .await?;
        let expected_generation = current.as_ref().map_or(1, |row| row.generation);
        let expected_revision = current.as_ref().map_or(0, |row| row.revision);
        if req.generation != expected_generation {
            return Err(
                OperationError::from_code(OperationErrorCode::StaleGeneration).with_detail(
                    serde_json::json!({
                        "expectedGeneration": expected_generation,
                        "actualGeneration": req.generation,
                    }),
                ),
            );
        }
        if req.revision != expected_revision {
            return Err(
                OperationError::from_code(OperationErrorCode::StaleRevision).with_detail(
                    serde_json::json!({
                        "expectedRevision": expected_revision,
                        "actualRevision": req.revision,
                    }),
                ),
            );
        }
        // 校验的是前端看到的版本；落盘的是推进后的版本（§12.3）。
        let next_revision = req.revision + 1;
        self.storage
            .save_code(
                &ctx.user_id,
                &req.problem_id,
                &req.source,
                req.generation,
                next_revision,
                self.content.content_version(),
            )
            .await
            .map_err(Into::into)
    }

    /// 恢复模板（RST-007、SAV-005）：与保存共用临界区；只接受前端当前看到的 generation，
    /// 成功后 generation + 1、revision 归 1，旧页面的保存 / 判题随即得到 `STALE_GENERATION`。
    /// 不触碰完成状态。
    pub async fn reset(
        &self,
        ctx: &UserContext,
        problem_id: &str,
        generation: i64,
    ) -> Result<ResetCodeResult, OperationError> {
        self.gate.check()?;
        let _coordination = self.coordination.read().await;
        self.check_session(ctx).await?;
        let Some(problem) = self.content.problem(problem_id) else {
            return Err(content_not_found(problem_id));
        };
        let lock = self.lock_for(&ctx.user_id, problem_id);
        let _guard = lock.lock().await;
        let row = self
            .storage
            .reset_code(
                &ctx.user_id,
                problem_id,
                &problem.template,
                generation,
                self.content.content_version(),
            )
            .await?;
        Ok(ResetCodeResult {
            row,
            template: problem.template.clone(),
        })
    }

    fn lock_for(&self, user_id: &str, problem_id: &str) -> ProblemLock {
        let mut locks = self.locks.lock().expect("锁表被毒化");
        locks
            .entry((user_id.to_string(), problem_id.to_string()))
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }
}

fn content_not_found(problem_id: &str) -> OperationError {
    OperationError::from_code(OperationErrorCode::ContentNotFound)
        .with_detail(serde_json::json!({ "problemId": problem_id }))
}
