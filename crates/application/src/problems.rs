//! 练习查询（SRS PRB-001～007、RST-008；架构 §7.4 `listProblems` / `getProblem` / `getSolution`）。
//!
//! 只读服务：题目、题面、提示与公开用例全部来自内容包；完成状态来自 `problem_progress`
//! （恒定一次查询取回当前用户全部进度行）。隐藏用例与参考解答永不出现在 `get` 的返回里，
//! 解答只在用户明确请求后由 [`ProblemService::solution`] 单独给出。

use std::collections::HashMap;
use std::sync::Arc;

use content::{CaseSpec, ContentPack, Difficulty, ProblemType};
use judge_core::{OperationError, OperationErrorCode, ResourceLimits};
use serde::{Deserialize, Serialize};
use storage::{ProgressRow, Storage};

use crate::code::UserContext;
use crate::judge::MEMORY_LIMIT_BYTES;
use crate::user::UserService;

/// 列表筛选（架构 §7.4）；全部可选，组合为「与」。
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProblemFilter {
    pub unit_id: Option<String>,
    /// 只选该小单元的 LESSON 练习；综合练习不属于任何小单元（PRB-001）。
    pub lesson_id: Option<String>,
    pub problem_type: Option<ProblemType>,
    pub difficulty: Option<Difficulty>,
    pub status: Option<CompletionFilter>,
}

/// 完成状态筛选（PRB-002）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CompletionFilter {
    Completed,
    NotCompleted,
}

/// 练习列表项（PRB-001）：不含题面与用例。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemListItem {
    pub problem_id: String,
    pub title: String,
    pub unit_id: String,
    pub lesson_id: Option<String>,
    pub problem_type: ProblemType,
    pub difficulty: Difficulty,
    pub completed: bool,
    /// 完成时的内容版本与当前不同：只提示「内容有更新」，不撤销完成状态（LRN-015）。
    pub content_updated: bool,
    pub content_version: String,
}

/// 题面（PRB-003 / PRB-005）：元数据 + Markdown 题面 + 模板 + 逐级提示 + 公开用例。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemDetail {
    pub problem_id: String,
    pub title: String,
    pub unit_id: String,
    pub lesson_id: Option<String>,
    pub problem_type: ProblemType,
    pub difficulty: Difficulty,
    pub statement: String,
    pub template: String,
    pub hints: Vec<String>,
    pub public_cases: Vec<CaseSpec>,
    pub case_timeout_ms: u64,
    /// 线上键名沿用架构 §7.4 的 `memoryLimitMiB`（serde 的 camelCase 会写成 `Mib`）。
    #[serde(rename = "memoryLimitMiB")]
    pub memory_limit_mib: u64,
    pub content_version: String,
    pub completed: bool,
    pub content_updated: bool,
}

/// 参考解答（RST-008）：只在用户请求后返回；不改变任何完成状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Solution {
    pub problem_id: String,
    pub solution: String,
    pub explanation: String,
    pub content_version: String,
}

#[derive(Debug, Clone)]
pub struct ProblemService {
    storage: Arc<Storage>,
    users: Arc<UserService>,
    content: Arc<ContentPack>,
    session_id: String,
}

impl ProblemService {
    pub fn new(
        storage: Arc<Storage>,
        users: Arc<UserService>,
        content: Arc<ContentPack>,
        session_id: String,
    ) -> Self {
        Self {
            storage,
            users,
            content,
            session_id,
        }
    }

    /// 按学习路径顺序列出练习（LRN-006：大单元 → 小单元 → 综合练习）。
    /// `unitId` / `lessonId` 不在内容包里是调用方的 bug：`CONTENT_NOT_FOUND`，而不是空列表。
    pub async fn list(
        &self,
        ctx: &UserContext,
        filter: &ProblemFilter,
    ) -> Result<Vec<ProblemListItem>, OperationError> {
        self.users.check_session(ctx, &self.session_id).await?;
        if let Some(unit_id) = &filter.unit_id
            && self.content.unit(unit_id).is_none()
        {
            return Err(not_found("unitId", unit_id));
        }
        if let Some(lesson_id) = &filter.lesson_id
            && self.content.lesson(lesson_id).is_none()
        {
            return Err(not_found("lessonId", lesson_id));
        }
        let version = self.content.content_version();
        let progress = self.progress(&ctx.user_id).await?;
        let mut items = Vec::new();
        for problem_id in self.content.ordered_problem_ids() {
            let Some(record) = self.content.problem(&problem_id) else {
                continue;
            };
            let meta = &record.meta;
            let row = progress.get(&problem_id);
            let (completed, content_updated) = completion_of(row, version);
            if filter
                .unit_id
                .as_deref()
                .is_some_and(|id| id != meta.unit_id)
                || filter
                    .lesson_id
                    .as_deref()
                    .is_some_and(|id| meta.lesson_id.as_deref() != Some(id))
                || filter.problem_type.is_some_and(|t| t != meta.problem_type)
                || filter.difficulty.is_some_and(|d| d != meta.difficulty)
            {
                continue;
            }
            match filter.status {
                Some(CompletionFilter::Completed) if !completed => continue,
                Some(CompletionFilter::NotCompleted) if completed => continue,
                _ => {}
            }
            items.push(ProblemListItem {
                problem_id,
                title: meta.title.clone(),
                unit_id: meta.unit_id.clone(),
                lesson_id: meta.lesson_id.clone(),
                problem_type: meta.problem_type,
                difficulty: meta.difficulty,
                completed,
                content_updated,
                content_version: version.to_string(),
            });
        }
        Ok(items)
    }

    pub async fn get(
        &self,
        ctx: &UserContext,
        problem_id: &str,
    ) -> Result<ProblemDetail, OperationError> {
        self.users.check_session(ctx, &self.session_id).await?;
        let Some(record) = self.content.problem(problem_id) else {
            return Err(not_found("problemId", problem_id));
        };
        let statement = self.content.problem_statement(problem_id)?;
        let version = self.content.content_version();
        let progress = self.progress(&ctx.user_id).await?;
        let (completed, content_updated) = completion_of(progress.get(problem_id), version);
        let limits = ResourceLimits::default();
        Ok(ProblemDetail {
            problem_id: problem_id.to_string(),
            title: record.meta.title.clone(),
            unit_id: record.meta.unit_id.clone(),
            lesson_id: record.meta.lesson_id.clone(),
            problem_type: record.meta.problem_type,
            difficulty: record.meta.difficulty,
            statement,
            template: record.template.clone(),
            hints: record.hints.clone(),
            public_cases: record.public_cases.clone(),
            case_timeout_ms: u64::try_from(limits.case_timeout.as_millis()).unwrap_or(u64::MAX),
            memory_limit_mib: MEMORY_LIMIT_BYTES >> 20,
            content_version: version.to_string(),
            completed,
            content_updated,
        })
    }

    pub async fn solution(
        &self,
        ctx: &UserContext,
        problem_id: &str,
    ) -> Result<Solution, OperationError> {
        self.users.check_session(ctx, &self.session_id).await?;
        if self.content.problem(problem_id).is_none() {
            return Err(not_found("problemId", problem_id));
        }
        Ok(Solution {
            problem_id: problem_id.to_string(),
            solution: self.content.problem_solution(problem_id)?,
            explanation: self.content.problem_explanation(problem_id)?,
            content_version: self.content.content_version().to_string(),
        })
    }

    async fn progress(
        &self,
        user_id: &str,
    ) -> Result<HashMap<String, ProgressRow>, OperationError> {
        Ok(self
            .storage
            .progress_rows(user_id)
            .await?
            .into_iter()
            .map(|row| (row.problem_id.clone(), row))
            .collect())
    }
}

/// `(completed, content_updated)`：完成事实只看 `completed_at`（JDG-009），版本不同只提示。
fn completion_of(row: Option<&ProgressRow>, version: &str) -> (bool, bool) {
    match row {
        Some(row) if row.completed_at.is_some() => (
            true,
            row.completed_content_version.as_deref() != Some(version),
        ),
        _ => (false, false),
    }
}

fn not_found(field: &str, value: &str) -> OperationError {
    OperationError::from_code(OperationErrorCode::ContentNotFound)
        .with_detail(serde_json::json!({ "field": field, "value": value }))
}
