//! JSON 契约测试：锁定 `JudgeRequest` / `JudgeReport` / `JudgeEvent` / `OperationError` 的字段名与字面量，
//! 桌面端（TypeScript）与未来的 Web API 都按这里的形状编码（架构 8.2–8.5，SRS 7.9）。

#![allow(clippy::doc_markdown)]

use judge_core::protocol::{
    CaseResult, CaseStatus, CompileDiagnostic, DiagnosticSeverity, JudgeEvent, JudgeMode,
    JudgeReport, JudgeRequest, OutputChannel, TaskStatus, TestCase,
};
use judge_core::{OperationError, OperationErrorCode, ResourceLimits, SystemErrorCode};

/// 字段名集合（排序后比较，顺序本身不重要）。
fn keys(value: &serde_json::Value) -> Vec<String> {
    let mut keys: Vec<String> = value
        .as_object()
        .expect("应为 JSON 对象")
        .keys()
        .cloned()
        .collect();
    keys.sort();
    keys
}

fn case(number: u32, is_public: bool) -> TestCase {
    TestCase {
        number,
        is_public,
        input: "1 2\n".to_string(),
        expected_stdout: "3\n".to_string(),
    }
}

// ------------------------------------------------------------------ 请求

/// 架构 8.2：桌面端发来的请求 JSON（用例与限制由 Application Service 注入后再交给 judge-core）。
#[test]
fn request_deserializes_from_protocol_json_and_fills_default_limits() {
    let json = serde_json::json!({
        "protocolVersion": 1,
        "taskId": "018f3d6c-1234-7abc-8def-0123456789ab",
        "userId": "local-user-uuid",
        "problemId": "loop-sum-001",
        "contentVersion": "2026-12-01",
        "mode": "SUBMIT",
        "source": "#include <stdio.h>\nint main(void) { puts(\"hi\"); return 0; }\n",
        "testCases": [
            { "number": 1, "isPublic": true, "input": "1 2\n", "expectedStdout": "3\n" },
            { "number": 2, "isPublic": false, "input": "5 7\n", "expectedStdout": "12\n" }
        ],
        "limits": { "caseTimeoutMs": 1000 }
    });
    let req: JudgeRequest = serde_json::from_value(json).unwrap();
    assert_eq!(req.protocol_version, 1);
    assert_eq!(req.mode, JudgeMode::Submit);
    assert_eq!(req.test_cases.len(), 2);
    assert!(!req.test_cases[1].is_public);
    assert_eq!(req.limits.case_timeout.as_millis(), 1000);
    assert_eq!(
        req.limits.compile_timeout,
        ResourceLimits::default().compile_timeout,
        "未写的限制回落到 SRS 7.7 默认值"
    );
    assert_eq!(req.selected_cases().len(), 2);

    // 字段名与 camelCase 约定
    let back = serde_json::to_value(&req).unwrap();
    assert_eq!(
        keys(&back),
        [
            "contentVersion",
            "limits",
            "mode",
            "problemId",
            "protocolVersion",
            "source",
            "taskId",
            "testCases",
            "userId"
        ]
    );
    assert_eq!(back["mode"], "SUBMIT");
    assert_eq!(back["testCases"][0]["isPublic"], true);
    assert_eq!(back["testCases"][0]["expectedStdout"], "3\n");
    // 时长一律是毫秒整数；内存上限缺省为 null
    assert_eq!(
        keys(&back["limits"]),
        [
            "caseTimeoutMs",
            "compileTimeoutMs",
            "diagnosticsLimitBytes",
            "displayLimitBytes",
            "memoryLimitBytes",
            "outputLimitBytes",
            "sourceJudgeLimitBytes",
            "sourceSaveLimitBytes",
            "taskTimeoutMs"
        ]
    );
    assert!(back["limits"]["memoryLimitBytes"].is_null());
}

/// RUN 模式只选公开用例；SUBMIT 全选（JDG-014）。
#[test]
fn selected_cases_follow_mode() {
    let mut req = JudgeRequest {
        protocol_version: 1,
        task_id: "t".into(),
        user_id: "u".into(),
        problem_id: "p".into(),
        content_version: "v".into(),
        mode: JudgeMode::Run,
        source: String::new(),
        test_cases: vec![case(1, true), case(2, false), case(3, true)],
        limits: ResourceLimits::default(),
    };
    assert_eq!(
        req.selected_cases()
            .iter()
            .map(|c| c.number)
            .collect::<Vec<_>>(),
        [1, 3]
    );
    req.mode = JudgeMode::Submit;
    assert_eq!(
        req.selected_cases()
            .iter()
            .map(|c| c.number)
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );
}

// ------------------------------------------------------------------ 报告

/// 架构 8.3 示例形状的报告，用于检查字段名。
fn sample_report() -> JudgeReport {
    let public = CaseResult {
        case_number: 1,
        is_public: true,
        status: CaseStatus::Wa,
        duration_ms: 8,
        limit_event_at_ms: None,
        exit_code: Some(0),
        truncated: false,
        stdout_original_bytes: 4,
        stderr_original_bytes: 0,
        input: Some("1 2\n".into()),
        expected: Some("3\n".into()),
        stdout: Some("4\n".into()),
        stderr: Some(String::new()),
        first_diff: Some(judge_core::normalize::OutputDiff {
            line: 1,
            column: 1,
            expected_line: Some("3".into()),
            actual_line: Some("4".into()),
        }),
        hint: Some("程序已正常结束，但输出与期望不一致。".into()),
        limit_channel: None,
    };
    let mut hidden = public.clone();
    hidden.case_number = 2;
    hidden.is_public = false;
    hidden.status = CaseStatus::Skipped;
    hidden.input = None;
    hidden.expected = None;
    hidden.stdout = None;
    hidden.stderr = None;
    hidden.first_diff = None;
    hidden.hint = None;
    hidden.exit_code = None;
    JudgeReport {
        protocol_version: 1,
        task_id: "01abc".into(),
        user_id: "local-user-uuid".into(),
        problem_id: "loop-sum-001".into(),
        content_version: "2026-12-01".into(),
        mode: JudgeMode::Submit,
        status: TaskStatus::Wa,
        failed_case_number: Some(1),
        limit_event_at_ms: None,
        compile_exit_code: Some(0),
        compile_diagnostics: Vec::new(),
        compile_diagnostics_truncated: false,
        compile_diagnostics_original_bytes: 0,
        case_results: vec![public, hidden],
        persisted: true,
        system_error_code: None,
        system_error_message: None,
        started_at: "2026-12-25T10:00:00.000000000Z".into(),
        finished_at: "2026-12-25T10:00:01.000000000Z".into(),
        duration_ms: 1000,
    }
}

/// 架构 8.3：报告的顶层字段名。除示例列出的字段外，还有编译相关的四个扩展字段与 `systemErrorMessage`。
#[test]
fn report_json_keys_match_architecture_83() {
    let json = serde_json::to_value(sample_report()).unwrap();
    assert_eq!(
        keys(&json),
        [
            "caseResults",
            "compileDiagnostics",
            "compileDiagnosticsOriginalBytes",
            "compileDiagnosticsTruncated",
            "compileExitCode",
            "contentVersion",
            "durationMs",
            "failedCaseNumber",
            "finishedAt",
            "limitEventAtMs",
            "mode",
            "persisted",
            "problemId",
            "protocolVersion",
            "startedAt",
            "status",
            "systemErrorCode",
            "systemErrorMessage",
            "taskId",
            "userId",
        ]
    );
    assert_eq!(json["status"], "WA");
    assert_eq!(json["mode"], "SUBMIT");
    assert_eq!(json["failedCaseNumber"], 1);
    assert!(json["caseResults"].is_array());
    // 顶层可选字段始终出现、无值时为 null（与架构 8.3 示例一致）
    assert!(json["systemErrorCode"].is_null());
    assert!(json["systemErrorMessage"].is_null());
    assert!(json["limitEventAtMs"].is_null());

    // 公开用例：含输入/期望/实际输出
    let public = &json["caseResults"][0];
    assert_eq!(
        keys(public),
        [
            "caseNumber",
            "durationMs",
            "exitCode",
            "expected",
            "firstDiff",
            "hint",
            "input",
            "isPublic",
            "status",
            "stderr",
            "stderrOriginalBytes",
            "stdout",
            "stdoutOriginalBytes",
            "truncated"
        ]
    );
    assert_eq!(public["status"], "WA");
    assert_eq!(public["firstDiff"]["line"], 1);
    assert_eq!(public["firstDiff"]["column"], 1);
    assert_eq!(public["firstDiff"]["expectedLine"], "3");
    assert_eq!(public["firstDiff"]["actualLine"], "4");

    // 隐藏用例：不得包含输入、期望输出或实际输出（架构 8.3）
    let hidden = &json["caseResults"][1];
    for key in [
        "input",
        "expected",
        "stdout",
        "stderr",
        "firstDiff",
        "hint",
        "exitCode",
    ] {
        assert!(hidden.get(key).is_none(), "隐藏用例不得包含 {key}");
    }
    assert_eq!(
        keys(hidden),
        [
            "caseNumber",
            "durationMs",
            "isPublic",
            "status",
            "stderrOriginalBytes",
            "stdoutOriginalBytes",
            "truncated"
        ]
    );
}

/// 报告能原样反序列化（桌面端/CLI 读取 JSON 报告），且 `systemErrorCode` 字面量正确。
#[test]
fn report_round_trips_and_system_error_fields_appear_only_when_set() {
    let mut report = sample_report();
    report.status = TaskStatus::SystemError;
    report.failed_case_number = None;
    report.system_error_code = Some(SystemErrorCode::ToolchainUnavailable);
    report.system_error_message = Some("编译器不存在".into());
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["systemErrorCode"], "TOOLCHAIN_UNAVAILABLE");
    assert_eq!(json["systemErrorMessage"], "编译器不存在");
    assert!(json["failedCaseNumber"].is_null());

    let parsed: JudgeReport = serde_json::from_value(json).unwrap();
    assert_eq!(parsed, report);
}

/// 用例级状态字面量；`limitEventAtMs` / `limitChannel` 只在限制事件出现时存在（SRS 7.6 / 7.7）。
#[test]
fn case_result_limit_fields_appear_only_for_limit_events() {
    let base = sample_report().case_results.into_iter().next().unwrap();
    let mut tle = base.clone();
    tle.status = CaseStatus::Tle;
    tle.limit_event_at_ms = Some(2001);
    let json = serde_json::to_value(&tle).unwrap();
    assert_eq!(json["status"], "TLE");
    assert_eq!(json["limitEventAtMs"], 2001);
    assert!(json.get("limitChannel").is_none());

    let mut ole = base;
    ole.status = CaseStatus::Ole;
    ole.limit_event_at_ms = Some(900);
    ole.limit_channel = Some(OutputChannel::Stderr);
    let json = serde_json::to_value(&ole).unwrap();
    assert_eq!(json["status"], "OLE");
    assert_eq!(json["limitChannel"], "stderr");

    let plain = sample_report().case_results.into_iter().next().unwrap();
    let json = serde_json::to_value(&plain).unwrap();
    assert!(json.get("limitEventAtMs").is_none());
}

/// 编译诊断：保留原文 `raw`，`explanation` 只是附加（SRS 7.8）；严重级别字面量。
#[test]
fn compile_diagnostic_json_shape() {
    let d = CompileDiagnostic {
        file: "main.c".into(),
        line: 6,
        column: 23,
        severity: DiagnosticSeverity::Error,
        message: "expected ';' before 'return'".into(),
        raw: "main.c:6:23: error: expected ';' before 'return'".into(),
        context: vec!["    6 |     printf(\"%d\\n\", a)".into()],
        explanation: Some("少了一个分号。".into()),
    };
    let json = serde_json::to_value(&d).unwrap();
    assert_eq!(
        keys(&json),
        [
            "column",
            "context",
            "explanation",
            "file",
            "line",
            "message",
            "raw",
            "severity"
        ]
    );
    assert_eq!(json["severity"], "error");
    assert_eq!(
        json["raw"],
        "main.c:6:23: error: expected ';' before 'return'"
    );

    let fatal = CompileDiagnostic {
        severity: DiagnosticSeverity::FatalError,
        context: Vec::new(),
        explanation: None,
        ..d
    };
    let json = serde_json::to_value(&fatal).unwrap();
    assert_eq!(json["severity"], "fatal_error");
    assert!(json.get("context").is_none() && json.get("explanation").is_none());
    for (sev, literal) in [
        (DiagnosticSeverity::Warning, "warning"),
        (DiagnosticSeverity::Note, "note"),
        (DiagnosticSeverity::Other, "other"),
    ] {
        let json = serde_json::to_value(CompileDiagnostic {
            severity: sev,
            context: Vec::new(),
            explanation: None,
            ..fatal.clone()
        })
        .unwrap();
        assert_eq!(json["severity"], literal);
    }
}

// ------------------------------------------------------------------ 事件

/// 架构 8.4：`type` 标签与字段名。
#[test]
fn events_use_type_tag_and_camel_case_fields() {
    let report = sample_report();
    let events = [
        JudgeEvent::JudgeStarted {
            task_id: "t1".into(),
            sequence: 1,
            mode: JudgeMode::Run,
        },
        JudgeEvent::JudgeStageChanged {
            task_id: "t1".into(),
            sequence: 2,
            stage: judge_core::protocol::JudgeStage::Compiling,
        },
        JudgeEvent::CaseFinished {
            task_id: "t1".into(),
            sequence: 3,
            case_result: report.case_results[0].clone(),
        },
        JudgeEvent::JudgeFailed {
            task_id: "t1".into(),
            sequence: 4,
            system_error_code: SystemErrorCode::CleanupTimeout,
            message: "清理失败".into(),
        },
        JudgeEvent::JudgeFinished {
            task_id: "t1".into(),
            sequence: 5,
            final_report: report.clone(),
        },
    ];
    let json: Vec<serde_json::Value> = events
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(json[0]["type"], "JudgeStarted");
    assert_eq!(json[0]["taskId"], "t1");
    assert_eq!(json[0]["sequence"], 1);
    assert_eq!(json[0]["mode"], "RUN");
    assert_eq!(json[1]["type"], "JudgeStageChanged");
    assert_eq!(json[1]["stage"], "COMPILING");
    assert_eq!(json[2]["type"], "CaseFinished");
    assert_eq!(json[2]["caseResult"]["status"], "WA");
    assert_eq!(json[3]["type"], "JudgeFailed");
    assert_eq!(json[3]["systemErrorCode"], "CLEANUP_TIMEOUT");
    assert_eq!(json[3]["message"], "清理失败");
    assert_eq!(json[4]["type"], "JudgeFinished");
    assert_eq!(json[4]["finalReport"]["status"], "WA");

    // 事件可反序列化，且辅助方法与 JSON 一致
    for (event, value) in events.iter().zip(&json) {
        let parsed: JudgeEvent = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(&parsed, event);
        assert_eq!(parsed.sequence(), value["sequence"].as_u64().unwrap());
        assert_eq!(parsed.task_id(), "t1");
    }
}

// ------------------------------------------------------------------ 操作错误

/// SRS 7.9：操作错误的 JSON 形状与全部错误码字面量；`retryable` 与表一致。
#[test]
fn operation_error_json_shape_and_codes() {
    let err = OperationError::from_code(OperationErrorCode::SourceJudgeLimit);
    let json = serde_json::to_value(&err).unwrap();
    assert_eq!(
        keys(&json),
        ["code", "message", "retryable"],
        "detail 为 null 时不出现"
    );
    assert_eq!(json["code"], "SOURCE_JUDGE_LIMIT");
    assert_eq!(json["retryable"], false);
    assert!(json["message"].as_str().unwrap().contains("64"));

    let err = OperationError::source_judge_limit(70_000, 65_536);
    let json = serde_json::to_value(&err).unwrap();
    assert_eq!(json["detail"]["actualBytes"], 70_000);
    assert_eq!(json["detail"]["limitBytes"], 65_536);
    assert_eq!(
        err.to_string(),
        "SOURCE_JUDGE_LIMIT: 源码超过 64 KiB 判题上限，请精简后再运行"
    );

    // 21 个错误码、字面量唯一、retryable 集合与 SRS 7.9 表一致
    let codes: Vec<String> = OperationErrorCode::ALL
        .iter()
        .map(|c| {
            serde_json::to_value(c)
                .unwrap()
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(codes.len(), 21);
    let mut dedup = codes.clone();
    dedup.sort();
    dedup.dedup();
    assert_eq!(dedup.len(), 21, "错误码字面量不得重复");
    let retryable: Vec<String> = OperationErrorCode::ALL
        .iter()
        .filter(|c| c.retryable())
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        retryable,
        [
            "SAVE_FAILED",
            "TASK_IN_PROGRESS",
            "USER_SWITCH_BLOCKED",
            "QUIZ_STORAGE_FAILED",
            "DISK_FULL",
            "INTERNAL_ERROR"
        ]
    );
    let parsed: OperationError =
        serde_json::from_value(serde_json::to_value(&err).unwrap()).unwrap();
    assert_eq!(parsed.code, OperationErrorCode::SourceJudgeLimit);
    assert_eq!(
        parsed.retryable,
        OperationErrorCode::SourceJudgeLimit.retryable()
    );
}

/// 系统错误子码字面量（SRS 7.9 说明 1）。
#[test]
fn system_error_code_literals() {
    let literals: Vec<String> = [
        SystemErrorCode::ToolchainUnavailable,
        SystemErrorCode::ToolchainIntegrityFailed,
        SystemErrorCode::ContentCorrupt,
        SystemErrorCode::CleanupTimeout,
        SystemErrorCode::TaskDeadlineExceeded,
        SystemErrorCode::DiskFull,
        SystemErrorCode::InternalError,
    ]
    .iter()
    .map(|c| {
        serde_json::to_value(c)
            .unwrap()
            .as_str()
            .unwrap()
            .to_string()
    })
    .collect();
    assert_eq!(
        literals,
        [
            "TOOLCHAIN_UNAVAILABLE",
            "TOOLCHAIN_INTEGRITY_FAILED",
            "CONTENT_CORRUPT",
            "CLEANUP_TIMEOUT",
            "TASK_DEADLINE_EXCEEDED",
            "DISK_FULL",
            "INTERNAL_ERROR"
        ]
    );
    for c in [
        SystemErrorCode::ToolchainUnavailable,
        SystemErrorCode::InternalError,
    ] {
        assert_eq!(serde_json::to_value(c).unwrap(), c.as_str());
        assert_ne!(c.display_message(), "");
    }
}
