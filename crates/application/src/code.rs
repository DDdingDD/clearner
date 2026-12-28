//! 代码保存与加载（架构 §7.3、§9.4、§12.3）。
//!
//! 每个 `(userId, problemId)` 一把异步临界区：保存 / 判题前保存在临界区内做
//! sessionId → generation → revision 校验并写盘，串行化同一题的所有写入。
//! 陈旧写一律拒绝（`STALE_GENERATION` / `STALE_REVISION`），文件保持最后一次成功保存的内容。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use judge_core::{OperationError, OperationErrorCode, ResourceLimits};
use serde::{Deserialize, Serialize};
use storage::{CodeRow, Storage};

use crate::builtin_problem::{BuiltinProblems, CONTENT_VERSION, ProblemSummary};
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

/// `load_code` 的返回：题面 + 源码 + 版本三元组。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeSnapshot {
    pub problem: ProblemSummary,
    pub source: String,
    pub generation: i64,
    pub revision: i64,
}

type ProblemLock = Arc<tokio::sync::Mutex<()>>;

#[derive(Debug, Clone)]
pub struct CodeService {
    storage: Arc<Storage>,
    users: Arc<UserService>,
    problems: Arc<BuiltinProblems>,
    session_id: String,
    gate: Arc<ShutdownGate>,
    locks: Arc<Mutex<HashMap<(String, String), ProblemLock>>>,
}

impl CodeService {
    pub fn new(
        storage: Arc<Storage>,
        users: Arc<UserService>,
        problems: Arc<BuiltinProblems>,
        session_id: String,
        gate: Arc<ShutdownGate>,
    ) -> Self {
        Self {
            storage,
            users,
            problems,
            session_id,
            gate,
            locks: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// 只校验身份（判题管理器在进入单任务临界区之前调用）。
    pub async fn check_session(&self, ctx: &UserContext) -> Result<(), OperationError> {
        self.check_context(ctx).await
    }

    /// 读题面与源码；没有行也没有文件时返回模板（generation=1、revision=0）。
    pub async fn load(
        &self,
        ctx: &UserContext,
        problem_id: &str,
    ) -> Result<CodeSnapshot, OperationError> {
        self.check_context(ctx).await?;
        let Some(problem) = self.problems.get(problem_id) else {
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
            problem: problem.summary(),
            source,
            generation,
            revision,
        })
    }

    /// 保存：关闸检查 → 身份 → 题目 → 大小 → 临界区内校验版本并写盘。
    pub async fn save(
        &self,
        ctx: &UserContext,
        req: &SaveCodeRequest,
    ) -> Result<CodeRow, OperationError> {
        self.gate.check()?;
        self.check_context(ctx).await?;
        if self.problems.get(&req.problem_id).is_none() {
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
                CONTENT_VERSION,
            )
            .await
            .map_err(Into::into)
    }

    /// sessionId 与档案都得有效。
    async fn check_context(&self, ctx: &UserContext) -> Result<(), OperationError> {
        if ctx.session_id != self.session_id {
            return Err(OperationError::from_code(
                OperationErrorCode::SessionExpired,
            ));
        }
        if !self.users.exists(&ctx.user_id).await? {
            return Err(
                OperationError::from_code(OperationErrorCode::SessionExpired)
                    .with_detail(serde_json::json!({ "reason": "user-not-found" })),
            );
        }
        Ok(())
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
