//! 教程阅读（SRS LRN-002～004、LRN-010/011；架构 §7.1、§8.1 `getTutorial` / `updateTutorialProgress`）。
//!
//! 标题与正文来自内容包，`index.md` 只在 [`TutorialService::get`] 读盘；已读状态与最近阅读锚点
//! 落 `tutorial_progress`（已读只升不降、无锚点不动位置，见 storage）。锚点必须是该教程
//! `parse_headings` 得到的 ID 之一：对不上说明前端与内容包不一致，按 `CONTENT_CORRUPT` 拒绝且不写入。

use std::collections::HashMap;
use std::sync::Arc;

use content::ContentPack;
use judge_core::{OperationError, OperationErrorCode};
use serde::Serialize;
use storage::{NewTutorialProgress, Storage, TutorialProgressRow};

use crate::code::UserContext;
use crate::problems::{ProblemListItem, lesson_problems, not_found, progress_map};
use crate::session::Coordination;
use crate::shutdown::ShutdownGate;
use crate::user::UserService;

/// 目录项：来自 `parse_headings`，`{#id}` 已从 `text` 剥离。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeadingDto {
    pub level: u8,
    pub text: String,
    pub anchor: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TutorialDetail {
    pub tutorial_id: String,
    pub lesson_id: String,
    pub unit_id: String,
    pub title: String,
    pub reading_minutes: u32,
    pub markdown: String,
    pub headings: Vec<HeadingDto>,
    pub read: bool,
    pub last_anchor: Option<String>,
    /// 该小单元的 LESSON 练习入口（LRN-007）。
    pub problems: Vec<ProblemListItem>,
    pub content_version: String,
}

/// 一次进度写入：`read_state` 只升不降；`anchor_id` 为 `None` 表示这次不改变已有位置。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TutorialProgressUpdate {
    pub read_state: bool,
    pub anchor_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TutorialProgressResult {
    pub tutorial_id: String,
    pub read: bool,
    pub last_anchor: Option<String>,
}

/// 当前用户全部教程进度，按 `tutorial_id` 索引；学习路径派生恒定一次查询。
pub(crate) async fn tutorial_map(
    storage: &Storage,
    user_id: &str,
) -> Result<HashMap<String, TutorialProgressRow>, OperationError> {
    Ok(storage
        .tutorial_progress_rows(user_id)
        .await?
        .into_iter()
        .map(|row| (row.tutorial_id.clone(), row))
        .collect())
}

#[derive(Debug, Clone)]
pub struct TutorialService {
    storage: Arc<Storage>,
    users: Arc<UserService>,
    content: Arc<ContentPack>,
    gate: Arc<ShutdownGate>,
    coordination: Coordination,
}

impl TutorialService {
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
        }
    }

    pub async fn get(
        &self,
        ctx: &UserContext,
        tutorial_id: &str,
    ) -> Result<TutorialDetail, OperationError> {
        self.users.check_session(ctx).await?;
        let Some(record) = self.content.tutorial(tutorial_id) else {
            return Err(not_found("tutorialId", tutorial_id));
        };
        let markdown = self.content.tutorial_markdown(tutorial_id)?;
        let version = self.content.content_version();
        let progress = progress_map(&self.storage, &ctx.user_id).await?;
        let problems = lesson_problems(&self.content, &record.meta.lesson_id, version, &progress);
        let row = self
            .storage
            .tutorial_progress_row(&ctx.user_id, tutorial_id)
            .await?;
        Ok(TutorialDetail {
            tutorial_id: tutorial_id.to_string(),
            lesson_id: record.meta.lesson_id.clone(),
            unit_id: self
                .content
                .lesson(&record.meta.lesson_id)
                .map(|lesson| lesson.unit_id.clone())
                .unwrap_or_default(),
            title: record.meta.title.clone(),
            reading_minutes: record.meta.reading_minutes,
            markdown,
            headings: record
                .headings
                .iter()
                .map(|h| HeadingDto {
                    level: h.level,
                    text: h.text.clone(),
                    anchor: h.anchor.clone().unwrap_or_default(),
                })
                .collect(),
            read: row.as_ref().is_some_and(|r| r.read_state),
            last_anchor: row.and_then(|r| r.last_anchor),
            problems,
            content_version: version.to_string(),
        })
    }

    /// 写入阅读进度。关闸后拒写（与 `code.rs` 一致），写前取协调区读锁；锚点不属于该教程 →
    /// `CONTENT_CORRUPT` 且不落库。
    pub async fn update_progress(
        &self,
        ctx: &UserContext,
        tutorial_id: &str,
        update: &TutorialProgressUpdate,
    ) -> Result<TutorialProgressResult, OperationError> {
        self.gate.check()?;
        let _coordination = self.coordination.read().await;
        self.users.check_session(ctx).await?;
        let Some(record) = self.content.tutorial(tutorial_id) else {
            return Err(not_found("tutorialId", tutorial_id));
        };
        if let Some(anchor) = update.anchor_id.as_deref()
            && !record.anchors.iter().any(|a| a == anchor)
        {
            return Err(
                OperationError::from_code(OperationErrorCode::ContentCorrupt).with_detail(
                    serde_json::json!({
                        "reason": "unknown-anchor",
                        "tutorialId": tutorial_id,
                        "anchorId": anchor,
                    }),
                ),
            );
        }
        let row = self
            .storage
            .upsert_tutorial_progress(
                &ctx.user_id,
                &NewTutorialProgress {
                    tutorial_id: tutorial_id.to_string(),
                    lesson_id: record.meta.lesson_id.clone(),
                    read_state: update.read_state,
                    last_anchor: update.anchor_id.clone(),
                },
            )
            .await?;
        Ok(TutorialProgressResult {
            tutorial_id: row.tutorial_id,
            read: row.read_state,
            last_anchor: row.last_anchor,
        })
    }
}
