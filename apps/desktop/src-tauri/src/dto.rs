//! 桌面层 DTO（架构 §8.3、§9.1）：只定义桌面自己的载荷；`judge-core` 的协议类型
//! （`JudgeReport`、`JudgeEvent`、`OperationError`、`JudgeMode`）原样透传，不复制。
//!
//! 全部 `camelCase`。前端 `gateways/types.ts` 是这些类型的手写镜像，改一处必改另一处。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// 测验答案的线上形状（架构 §8.3）：`{ "<questionId>": ["<optionId>", …] }`；未答的题可以缺席或为空数组。
/// 与 `quiz_core::Answers` / `application::SubmitQuizRequest.answers` 是同一类型，这里不另引 quiz-core。
pub type QuizAnswers = BTreeMap<String, Vec<String>>;

/// `close-requested` 事件载荷。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseRequestedPayload {
    pub attempt_id: String,
}

/// 前端启动打点（NFR-PERF-002）：`report_startup` 的参数。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupMetrics {
    /// 打点名称，如 `workspace-ready`。
    pub phase: String,
    /// 自页面 `performance.timeOrigin` 起的毫秒数。
    pub elapsed_ms: u64,
    #[serde(default)]
    pub detail: Option<String>,
}
