//! `judge-cli run`：读入源码与用例 → `JudgeService` → 输出 `JudgeReport` JSON。
//!
//! `cases.json`：
//! ```json
//! { "problemId": "sum", "mode": "SUBMIT",
//!   "cases": [ { "number": 1, "isPublic": true, "input": "1 2\n", "expectedStdout": "3\n" } ],
//!   "limits": { "caseTimeoutMs": 2000 } }
//! ```
//! 判题源码只来自 `--source` 文件的字节（ADR-017 的 CLI 等价物：桌面端是编辑器文本）。

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, bail};
use judge_core::ResourceLimits;
use judge_core::error::OperationError;
use judge_core::protocol::{JudgeEvent, JudgeMode, JudgeReport, JudgeRequest, PROTOCOL_VERSION};
use judge_core::service::{EventCollector, JudgeService};
use serde::{Deserialize, Serialize};

use crate::fixtures::FixtureCase;

/// `--cases` 文件。
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CasesFile {
    #[serde(default)]
    pub problem_id: String,
    #[serde(default)]
    pub content_version: String,
    #[serde(default)]
    pub user_id: String,
    pub cases: Vec<FixtureCase>,
    #[serde(default)]
    pub limits: Option<ResourceLimits>,
    #[serde(default = "default_mode")]
    pub mode: JudgeMode,
}

fn default_mode() -> JudgeMode {
    JudgeMode::Submit
}

pub fn load_cases(path: &Path) -> anyhow::Result<CasesFile> {
    serde_json::from_slice(
        &std::fs::read(path).with_context(|| format!("读取 {}", path.display()))?,
    )
    .with_context(|| format!("解析 {}", path.display()))
}

/// 读入源码并构造请求。命令行 `--mode` 优先于文件里的 `mode`。
pub fn build_request(
    source_path: &Path,
    cases: &CasesFile,
    mode: Option<JudgeMode>,
    limits: Option<&Path>,
) -> anyhow::Result<JudgeRequest> {
    let source = std::fs::read_to_string(source_path)
        .with_context(|| format!("读取源码 {}", source_path.display()))?;
    let file_limits = match limits {
        Some(path) => Some(
            serde_json::from_slice::<ResourceLimits>(&std::fs::read(path)?)
                .with_context(|| format!("解析 {}", path.display()))?,
        ),
        None => cases.limits.clone(),
    };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    Ok(JudgeRequest {
        protocol_version: PROTOCOL_VERSION,
        task_id: format!("run-{stamp}"),
        user_id: if cases.user_id.is_empty() {
            "cli".to_string()
        } else {
            cases.user_id.clone()
        },
        problem_id: if cases.problem_id.is_empty() {
            "adhoc".to_string()
        } else {
            cases.problem_id.clone()
        },
        content_version: if cases.content_version.is_empty() {
            "cli".to_string()
        } else {
            cases.content_version.clone()
        },
        mode: mode.unwrap_or(cases.mode),
        source,
        test_cases: cases
            .cases
            .iter()
            .map(|c| judge_core::TestCase {
                number: c.number,
                is_public: c.is_public,
                input: c.input.clone(),
                expected_stdout: c.expected(),
            })
            .collect(),
        limits: file_limits.unwrap_or_default(),
    })
}

/// 一次运行的结果：要么报告，要么进入判题前的操作错误。
pub struct Outcome {
    pub report: Option<JudgeReport>,
    pub error: Option<OperationError>,
    pub events: Vec<JudgeEvent>,
}

pub async fn judge(service: &JudgeService, request: &JudgeRequest) -> Outcome {
    let collector = EventCollector::new();
    let result = service
        .run(
            request,
            tokio_util::sync::CancellationToken::new(),
            &collector,
        )
        .await;
    let events = collector.into_events();
    match result {
        Ok(report) => Outcome {
            report: Some(report),
            error: None,
            events,
        },
        Err(error) => Outcome {
            report: None,
            error: Some(error),
            events,
        },
    }
}

/// 确保路径都存在，给出比 panic 更好的错误。
pub fn ensure_files(source: &Path, cases: &Path) -> anyhow::Result<()> {
    if !source.is_file() {
        bail!("源码文件不存在: {}", source.display());
    }
    if !cases.is_file() {
        bail!("用例文件不存在: {}", cases.display());
    }
    Ok(())
}
