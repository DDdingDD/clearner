//! 练习查询（SRS PRB-001～007、RST-008；架构 §7.4 `listProblems` / `getProblem` / `getSolution`）。
//!
//! 只读服务：题目、题面、提示与公开用例全部来自内容包；完成状态来自 `problem_progress`
//! （恒定一次查询取回当前用户全部进度行）。隐藏用例与参考解答永不出现在 `get` 的返回里，
//! 解答只在用户明确请求后由 [`ProblemService::solution`] 单独给出。
//! [`progress_map`] / [`list_item`] / [`lesson_problems`] 是练习、教程与学习路径共用的拼装件。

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
    /// 最近一次判题任务（任意模式）；前端据此经 `get_judge_result` 取重启后的历史摘要（JDG-011）。
    pub last_task_id: Option<String>,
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
}

impl ProblemService {
    pub fn new(storage: Arc<Storage>, users: Arc<UserService>, content: Arc<ContentPack>) -> Self {
        Self {
            storage,
            users,
            content,
        }
    }

    /// 按学习路径顺序列出练习（LRN-006：大单元 → 小单元 → 综合练习）。
    /// `unitId` / `lessonId` 不在内容包里是调用方的 bug：`CONTENT_NOT_FOUND`，而不是空列表。
    pub async fn list(
        &self,
        ctx: &UserContext,
        filter: &ProblemFilter,
    ) -> Result<Vec<ProblemListItem>, OperationError> {
        self.users.check_session(ctx).await?;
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
        let progress = progress_map(&self.storage, &ctx.user_id).await?;
        let mut items = Vec::new();
        for problem_id in self.content.ordered_problem_ids() {
            let Some(record) = self.content.problem(&problem_id) else {
                continue;
            };
            let meta = &record.meta;
            let (completed, _) = completion_of(progress.get(&problem_id), version);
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
            items.push(list_item(
                &problem_id,
                record,
                version,
                progress.get(&problem_id),
            ));
        }
        Ok(items)
    }

    pub async fn get(
        &self,
        ctx: &UserContext,
        problem_id: &str,
    ) -> Result<ProblemDetail, OperationError> {
        self.users.check_session(ctx).await?;
        let Some(record) = self.content.problem(problem_id) else {
            return Err(not_found("problemId", problem_id));
        };
        let statement = self.content.problem_statement(problem_id)?;
        let version = self.content.content_version();
        let progress = progress_map(&self.storage, &ctx.user_id).await?;
        let (completed, content_updated) = completion_of(progress.get(problem_id), version);
        let last_task_id = progress
            .get(problem_id)
            .and_then(|row| row.last_task_id.clone());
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
            last_task_id,
        })
    }

    pub async fn solution(
        &self,
        ctx: &UserContext,
        problem_id: &str,
    ) -> Result<Solution, OperationError> {
        self.users.check_session(ctx).await?;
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
}

/// 当前用户全部 `problem_progress` 行，按 `problem_id` 索引；练习列表、题面、教程与学习路径共用
/// 这一恒定一次的查询（NFR-PERF-004）。
pub(crate) async fn progress_map(
    storage: &Storage,
    user_id: &str,
) -> Result<HashMap<String, ProgressRow>, OperationError> {
    Ok(storage
        .progress_rows(user_id)
        .await?
        .into_iter()
        .map(|row| (row.problem_id.clone(), row))
        .collect())
}

/// 由内容记录与进度行拼出列表项；`row` 为 `None` 即未开始。
pub(crate) fn list_item(
    problem_id: &str,
    record: &content::ProblemRecord,
    version: &str,
    row: Option<&ProgressRow>,
) -> ProblemListItem {
    let (completed, content_updated) = completion_of(row, version);
    ProblemListItem {
        problem_id: problem_id.to_string(),
        title: record.meta.title.clone(),
        unit_id: record.meta.unit_id.clone(),
        lesson_id: record.meta.lesson_id.clone(),
        problem_type: record.meta.problem_type,
        difficulty: record.meta.difficulty,
        completed,
        content_updated,
        content_version: version.to_string(),
    }
}

/// 某小单元的 LESSON 练习列表项（按内容包顺序）；学习路径与教程页共用。
pub(crate) fn lesson_problems(
    content: &ContentPack,
    lesson_id: &str,
    version: &str,
    progress: &HashMap<String, ProgressRow>,
) -> Vec<ProblemListItem> {
    content
        .lesson(lesson_id)
        .into_iter()
        .flat_map(|lesson| lesson.problems.iter())
        .filter_map(|problem_id| {
            content
                .problem(problem_id)
                .map(|record| list_item(problem_id, record, version, progress.get(problem_id)))
        })
        .collect()
}

/// `(completed, content_updated)`：完成事实只看 `completed_at`（JDG-009），版本不同只提示。
pub(crate) fn completion_of(row: Option<&ProgressRow>, version: &str) -> (bool, bool) {
    match row {
        Some(row) if row.completed_at.is_some() => (
            true,
            row.completed_content_version.as_deref() != Some(version),
        ),
        _ => (false, false),
    }
}

/// `CONTENT_NOT_FOUND{field, value}`：路径参数指向内容包里不存在的 ID，是调用方的 bug，不是空结果。
pub(crate) fn not_found(field: &str, value: &str) -> OperationError {
    OperationError::from_code(OperationErrorCode::ContentNotFound)
        .with_detail(serde_json::json!({ "field": field, "value": value }))
}
