//! 判题协议 DTO：请求、报告、事件，以及**两套互不混用**的状态枚举
//! （SRS 7.6，架构 8.2–8.5）。
//!
//! - `TaskStatus`：任务级状态（一次运行/提交的总体结论）。
//! - `CaseStatus`：用例级状态（单个测试用例的结论）。
//!
//! 所有字段按 camelCase 序列化，枚举值用 SRS 表中的字面量（`AC`、`PUBLIC_PASSED`、`TLE`…）。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::SystemErrorCode;
use crate::limits::ResourceLimits;
use crate::normalize::OutputDiff;

/// 当前协议版本；桌面端与未来 Web API 共用（架构 8.3）。
pub const PROTOCOL_VERSION: u32 = 1;

// ------------------------------------------------------------------ 枚举

/// 任务级状态（SRS 7.6「任务级状态」表）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskStatus {
    Ac,
    PublicPassed,
    Wa,
    Tle,
    Re,
    Ole,
    Mle,
    Ce,
    CompileTimeout,
    Cancelled,
    SystemError,
}

impl TaskStatus {
    pub const ALL: [TaskStatus; 11] = [
        TaskStatus::Ac,
        TaskStatus::PublicPassed,
        TaskStatus::Wa,
        TaskStatus::Tle,
        TaskStatus::Re,
        TaskStatus::Ole,
        TaskStatus::Mle,
        TaskStatus::Ce,
        TaskStatus::CompileTimeout,
        TaskStatus::Cancelled,
        TaskStatus::SystemError,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Ac => "AC",
            TaskStatus::PublicPassed => "PUBLIC_PASSED",
            TaskStatus::Wa => "WA",
            TaskStatus::Tle => "TLE",
            TaskStatus::Re => "RE",
            TaskStatus::Ole => "OLE",
            TaskStatus::Mle => "MLE",
            TaskStatus::Ce => "CE",
            TaskStatus::CompileTimeout => "COMPILE_TIMEOUT",
            TaskStatus::Cancelled => "CANCELLED",
            TaskStatus::SystemError => "SYSTEM_ERROR",
        }
    }

    /// SRS 7.6 表中的中文名称。
    pub fn name_zh(self) -> &'static str {
        match self {
            TaskStatus::Ac => "已通过",
            TaskStatus::PublicPassed => "公开用例通过",
            TaskStatus::Wa => "答案错误",
            TaskStatus::Tle => "时间超限",
            TaskStatus::Re => "运行错误",
            TaskStatus::Ole => "输出超限",
            TaskStatus::Mle => "内存超限",
            TaskStatus::Ce => "编译错误",
            TaskStatus::CompileTimeout => "编译超时",
            TaskStatus::Cancelled => "已取消",
            TaskStatus::SystemError => "判题系统错误",
        }
    }

    /// 用例级失败映射到任务级（SRS 7.6：任务级取值 = 首个失败用例的状态）。
    pub fn from_case_failure(case: CaseStatus) -> Option<TaskStatus> {
        match case {
            CaseStatus::Wa => Some(TaskStatus::Wa),
            CaseStatus::Tle => Some(TaskStatus::Tle),
            CaseStatus::Re => Some(TaskStatus::Re),
            CaseStatus::Ole => Some(TaskStatus::Ole),
            CaseStatus::Mle => Some(TaskStatus::Mle),
            CaseStatus::Passed | CaseStatus::Skipped => None,
        }
    }

    pub fn is_system_error(self) -> bool {
        self == TaskStatus::SystemError
    }
}

impl fmt::Display for TaskStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for TaskStatus {
    type Err = EnumParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|v| v.as_str() == s)
            .ok_or_else(|| EnumParseError::new("TaskStatus", s))
    }
}

/// 用例级状态（SRS 7.6「用例级状态」表）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CaseStatus {
    Passed,
    Wa,
    Tle,
    Re,
    Ole,
    Mle,
    Skipped,
}

impl CaseStatus {
    pub const ALL: [CaseStatus; 7] = [
        CaseStatus::Passed,
        CaseStatus::Wa,
        CaseStatus::Tle,
        CaseStatus::Re,
        CaseStatus::Ole,
        CaseStatus::Mle,
        CaseStatus::Skipped,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            CaseStatus::Passed => "PASSED",
            CaseStatus::Wa => "WA",
            CaseStatus::Tle => "TLE",
            CaseStatus::Re => "RE",
            CaseStatus::Ole => "OLE",
            CaseStatus::Mle => "MLE",
            CaseStatus::Skipped => "SKIPPED",
        }
    }

    pub fn name_zh(self) -> &'static str {
        match self {
            CaseStatus::Passed => "该用例通过",
            CaseStatus::Wa => "答案错误",
            CaseStatus::Tle => "时间超限",
            CaseStatus::Re => "运行错误",
            CaseStatus::Ole => "输出超限",
            CaseStatus::Mle => "内存超限",
            CaseStatus::Skipped => "未执行",
        }
    }

    pub fn is_failure(self) -> bool {
        !matches!(self, CaseStatus::Passed | CaseStatus::Skipped)
    }
}

impl fmt::Display for CaseStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CaseStatus {
    type Err = EnumParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|v| v.as_str() == s)
            .ok_or_else(|| EnumParseError::new("CaseStatus", s))
    }
}

/// 枚举字面量解析失败。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{enum_name} 没有取值 {value:?}")]
pub struct EnumParseError {
    enum_name: &'static str,
    value: String,
}

impl EnumParseError {
    fn new(enum_name: &'static str, value: &str) -> Self {
        Self {
            enum_name,
            value: value.to_string(),
        }
    }
}

/// 判题模式：`RUN` 跑全部公开用例；`SUBMIT` 跑全部用例，首个失败即停（SRS JDG-014）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JudgeMode {
    Run,
    Submit,
}

impl JudgeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            JudgeMode::Run => "RUN",
            JudgeMode::Submit => "SUBMIT",
        }
    }
}

impl fmt::Display for JudgeMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 判题阶段（架构 8.4 `JudgeStageChanged`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JudgeStage {
    Saving,
    Compiling,
    Running,
}

/// 限制事件类型：与用例级状态中的三个限制状态一一对应。
///
/// 变量顺序即同时间戳时的兜底优先级 `OLE > MLE > TLE`（SRS 7.6 判定要求 4），
/// `priority::select_limit_event` 直接利用派生的 `Ord`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LimitKind {
    Ole,
    Mle,
    Tle,
}

impl LimitKind {
    pub fn as_str(self) -> &'static str {
        match self {
            LimitKind::Ole => "OLE",
            LimitKind::Mle => "MLE",
            LimitKind::Tle => "TLE",
        }
    }

    pub fn case_status(self) -> CaseStatus {
        match self {
            LimitKind::Tle => CaseStatus::Tle,
            LimitKind::Ole => CaseStatus::Ole,
            LimitKind::Mle => CaseStatus::Mle,
        }
    }
}

/// 输出通道；OLE 判定需要说明是 stdout 还是 stderr 触发上限（SRS 7.7）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputChannel {
    Stdout,
    Stderr,
}

impl OutputChannel {
    pub fn as_str(self) -> &'static str {
        match self {
            OutputChannel::Stdout => "stdout",
            OutputChannel::Stderr => "stderr",
        }
    }
}

// ------------------------------------------------------------------ 请求

/// 由 Application Service 从内容仓库注入的单个测试用例；`judge-core` 不知道它存放在哪里
/// （架构 8.2）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestCase {
    /// 从 1 开始的用例编号。
    pub number: u32,
    pub is_public: bool,
    /// 写入 stdin 的内容。
    pub input: String,
    /// 期望 stdout（与实际输出走同一套规范化，SRS 7.5）。
    pub expected_stdout: String,
}

/// 内部完整判题请求（架构 8.2 + 注入的用例与限制）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JudgeRequest {
    pub protocol_version: u32,
    pub task_id: String,
    pub user_id: String,
    pub problem_id: String,
    pub content_version: String,
    pub mode: JudgeMode,
    /// **本次请求的编辑器文本**；后端不读磁盘上的旧 `.c` 文件（ADR-017）。
    pub source: String,
    pub test_cases: Vec<TestCase>,
    pub limits: ResourceLimits,
}

impl JudgeRequest {
    /// 本次模式需要执行的用例：RUN 只跑公开用例，SUBMIT 跑全部用例。
    pub fn selected_cases(&self) -> Vec<&TestCase> {
        self.test_cases
            .iter()
            .filter(|c| self.mode == JudgeMode::Submit || c.is_public)
            .collect()
    }
}

// ------------------------------------------------------------------ 诊断

/// GCC 诊断的严重级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticSeverity {
    Error,
    Warning,
    Note,
    #[serde(rename = "fatal_error")]
    FatalError,
    /// 无法归类的行（极少见，保留原文避免丢失信息）。
    Other,
}

/// 一条解析后的编译诊断；`raw` 与 `context` 保留原文（SRS 7.8：中文解释不得替换原始诊断）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompileDiagnostic {
    /// 已映射的文件名：源文件恒为 `main.c`，其他保留原名（如 `collect2.exe`）。
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub severity: DiagnosticSeverity,
    pub message: String,
    /// 原始诊断行。
    pub raw: String,
    /// 其后的代码摘录 / 插入符号行，供界面还原。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context: Vec<String>,
    /// 常见错误的简短中文解释（SRS 7.8）；只是附加，不替换 `raw`/`message`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
}

// ------------------------------------------------------------------ 结果

/// 单个用例的结论（架构 8.3 `caseResults[]`）。
///
/// 隐藏用例的 DTO **不得**包含输入、期望输出或实际输出（架构 8.3）：
/// 这些字段对隐藏用例恒为 `None`，只保留编号、状态、耗时与通用建议。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseResult {
    pub case_number: u32,
    pub is_public: bool,
    pub status: CaseStatus,
    pub duration_ms: u64,
    /// 执行器首次观测到限制事件的相对时刻（SRS 7.6 判定要求 4）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_event_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// stdout 或 stderr 的展示片段是否被截断（SRS 7.7 展示上限）。
    pub truncated: bool,
    pub stdout_original_bytes: u64,
    pub stderr_original_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_diff: Option<OutputDiff>,
    /// 面向初学者的提示（SRS 7.8）；隐藏用例只给通用建议。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// 触发 OLE 的通道；仅 OLE 时存在。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_channel: Option<OutputChannel>,
}

impl CaseResult {
    /// 未执行用例（首败即停 / 取消 / 任务总墙钟）的结果。
    pub fn skipped(case: &TestCase) -> Self {
        Self {
            case_number: case.number,
            is_public: case.is_public,
            status: CaseStatus::Skipped,
            duration_ms: 0,
            limit_event_at_ms: None,
            exit_code: None,
            truncated: false,
            stdout_original_bytes: 0,
            stderr_original_bytes: 0,
            input: None,
            expected: None,
            stdout: None,
            stderr: None,
            first_diff: None,
            hint: None,
            limit_channel: None,
        }
    }
}

/// 判题报告（架构 8.3）。`status` 是任务级状态，`caseResults[].status` 是用例级状态。
///
/// 顶层可选字段（`failedCaseNumber`、`limitEventAtMs`、`compileExitCode`、`systemErrorCode`、
/// `systemErrorMessage`）**始终出现**，没有值时为 `null` —— 与架构 8.3 示例一致，TS 侧可按固定形状解包。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JudgeReport {
    pub protocol_version: u32,
    pub task_id: String,
    pub user_id: String,
    pub problem_id: String,
    pub content_version: String,
    pub mode: JudgeMode,
    pub status: TaskStatus,
    #[serde(default)]
    pub failed_case_number: Option<u32>,
    /// 执行器首次观测到限制事件的相对时刻；无限制事件时为 `null`（架构 8.3）。
    #[serde(default)]
    pub limit_event_at_ms: Option<u64>,
    #[serde(default)]
    pub compile_exit_code: Option<i32>,
    pub compile_diagnostics: Vec<CompileDiagnostic>,
    /// 诊断超过 64 KiB 被截断（SRS 7.7）。
    pub compile_diagnostics_truncated: bool,
    /// 截断前的诊断原始字节数。
    pub compile_diagnostics_original_bytes: u64,
    pub case_results: Vec<CaseResult>,
    /// `judge-core` 不落库；由 Application Service 在摘要写库失败时改为 `false`（SRS 12.2）。
    pub persisted: bool,
    /// 仅在 `status == SYSTEM_ERROR` 时非空（SRS 7.9 说明 1）。
    #[serde(default)]
    pub system_error_code: Option<SystemErrorCode>,
    /// 系统错误的可展示说明（与 `JudgeFailed.message` 相同）。
    #[serde(default)]
    pub system_error_message: Option<String>,
    pub started_at: String,
    pub finished_at: String,
    pub duration_ms: u64,
}

// ------------------------------------------------------------------ 事件

/// 判题事件（架构 8.4）。每个事件携带 `taskId` 与单调递增的 `sequence`。
///
/// `SYSTEM_ERROR` 路径先发 `JudgeFailed`（带子码与可展示信息），随后仍发 `JudgeFinished`
/// 携带最终报告，便于订阅方只依赖一种终结事件。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "PascalCase",
    rename_all_fields = "camelCase"
)]
pub enum JudgeEvent {
    JudgeStarted {
        task_id: String,
        sequence: u64,
        mode: JudgeMode,
    },
    JudgeStageChanged {
        task_id: String,
        sequence: u64,
        stage: JudgeStage,
    },
    CaseFinished {
        task_id: String,
        sequence: u64,
        case_result: CaseResult,
    },
    JudgeFinished {
        task_id: String,
        sequence: u64,
        final_report: JudgeReport,
    },
    JudgeFailed {
        task_id: String,
        sequence: u64,
        system_error_code: SystemErrorCode,
        message: String,
    },
}

impl JudgeEvent {
    pub fn sequence(&self) -> u64 {
        match self {
            JudgeEvent::JudgeStarted { sequence, .. }
            | JudgeEvent::JudgeStageChanged { sequence, .. }
            | JudgeEvent::CaseFinished { sequence, .. }
            | JudgeEvent::JudgeFinished { sequence, .. }
            | JudgeEvent::JudgeFailed { sequence, .. } => *sequence,
        }
    }

    pub fn task_id(&self) -> &str {
        match self {
            JudgeEvent::JudgeStarted { task_id, .. }
            | JudgeEvent::JudgeStageChanged { task_id, .. }
            | JudgeEvent::CaseFinished { task_id, .. }
            | JudgeEvent::JudgeFinished { task_id, .. }
            | JudgeEvent::JudgeFailed { task_id, .. } => task_id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SRS 7.6：两套枚举是不同类型；字面量只在五个运行态失败上重名，
    /// `PASSED`/`SKIPPED` 只属于用例级，`AC`/`CE`/`PUBLIC_PASSED` 等只属于任务级。
    #[test]
    fn task_and_case_enums_are_distinct() {
        let task: Vec<&str> = TaskStatus::ALL.iter().map(|s| s.as_str()).collect();
        let case: Vec<&str> = CaseStatus::ALL.iter().map(|s| s.as_str()).collect();
        for only_case in ["PASSED", "SKIPPED"] {
            assert!(
                case.contains(&only_case) && !task.contains(&only_case),
                "{only_case} 只属于用例级"
            );
        }
        for only_task in [
            "AC",
            "PUBLIC_PASSED",
            "CE",
            "COMPILE_TIMEOUT",
            "CANCELLED",
            "SYSTEM_ERROR",
        ] {
            assert!(
                task.contains(&only_task) && !case.contains(&only_task),
                "{only_task} 只属于任务级"
            );
        }
        for shared in ["WA", "TLE", "RE", "OLE", "MLE"] {
            assert!(
                task.contains(&shared) && case.contains(&shared),
                "{shared} 两级都有"
            );
            // 共享字面量的映射必须一致
            let case_status = CaseStatus::ALL[case.iter().position(|s| *s == shared).unwrap()];
            let mapped = TaskStatus::from_case_failure(case_status)
                .map(TaskStatus::as_str)
                .unwrap();
            assert_eq!(mapped, shared);
        }
        assert_eq!(task.len(), 11);
        assert_eq!(case.len(), 7);
    }

    /// 架构 8.3：枚举值用协议字面量序列化，且可反序列化（`as_str` 与 serde 一致）。
    #[test]
    fn status_literals_round_trip() {
        for s in TaskStatus::ALL {
            let json = serde_json::to_string(&s).unwrap();
            assert_eq!(json, format!("\"{}\"", s.as_str()));
            assert_eq!(s.to_string(), s.as_str());
            assert_eq!(s, s.as_str().parse().unwrap());
        }
        for s in CaseStatus::ALL {
            let json = serde_json::to_string(&s).unwrap();
            assert_eq!(json, format!("\"{}\"", s.as_str()));
            assert_eq!(s, s.as_str().parse().unwrap());
        }
        assert_eq!(
            serde_json::to_string(&JudgeMode::Submit).unwrap(),
            "\"SUBMIT\""
        );
        assert!(("NOPE".parse::<TaskStatus>()).is_err());
    }

    /// 架构 8.3：隐藏用例的 DTO 不含输入/期望/实际输出；事件 `type` 与字段名符合契约。
    #[test]
    fn hidden_case_result_hides_io_and_event_tag_is_pascal_case() {
        let case = TestCase {
            number: 2,
            is_public: false,
            input: "1 2\n".into(),
            expected_stdout: "3\n".into(),
        };
        let json = serde_json::to_string(&CaseResult::skipped(&case)).unwrap();
        assert!(json.contains("\"isPublic\":false"));
        assert!(json.contains("\"status\":\"SKIPPED\""));
        for forbidden in ["\"input\"", "\"expected\"", "\"stdout\"", "\"stderr\""] {
            assert!(!json.contains(forbidden), "隐藏用例不得包含 {forbidden}");
        }

        let event = JudgeEvent::JudgeStageChanged {
            task_id: "t".into(),
            sequence: 2,
            stage: JudgeStage::Compiling,
        };
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(json["type"], "JudgeStageChanged");
        assert_eq!(json["taskId"], "t");
        assert_eq!(json["sequence"], 2);
        assert_eq!(json["stage"], "COMPILING");
    }

    #[test]
    fn run_mode_selects_public_cases_only() {
        let req = JudgeRequest {
            protocol_version: PROTOCOL_VERSION,
            task_id: "t".into(),
            user_id: "u".into(),
            problem_id: "p".into(),
            content_version: "v".into(),
            mode: JudgeMode::Run,
            source: String::new(),
            limits: ResourceLimits::default(),
            test_cases: vec![
                TestCase {
                    number: 1,
                    is_public: true,
                    input: String::new(),
                    expected_stdout: String::new(),
                },
                TestCase {
                    number: 2,
                    is_public: false,
                    input: String::new(),
                    expected_stdout: String::new(),
                },
            ],
        };
        let numbers: Vec<u32> = req.selected_cases().iter().map(|c| c.number).collect();
        assert_eq!(numbers, vec![1]);
    }
}
