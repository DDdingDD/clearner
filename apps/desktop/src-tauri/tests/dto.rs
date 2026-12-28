//! 桌面层序列化契约：守护前端 `gateways/types.ts` 这份手写镜像。
//!
//! 这些测试固定的是 IPC 线上实际出现的 JSON 形状（camelCase、`type` 判别名、
//! 隐藏用例不含 I/O），改 `protocol.rs` / `dto.rs` 而不同步 TS 类型会在这里先失败。

use clearner_desktop::dto::{CloseRequestedPayload, StartupMetrics};
use judge_core::protocol::{
    CaseResult, CaseStatus, JudgeEvent, JudgeMode, JudgeReport, JudgeStage, TaskStatus, TestCase,
};
use judge_core::{OperationError, OperationErrorCode, SystemErrorCode};
use serde_json::{Value, json};

fn report() -> JudgeReport {
    JudgeReport {
        protocol_version: 1,
        task_id: "judge-abc".to_string(),
        user_id: "u1".to_string(),
        problem_id: "hello-sum".to_string(),
        content_version: "2026.12".to_string(),
        mode: JudgeMode::Run,
        status: TaskStatus::Ac,
        failed_case_number: None,
        limit_event_at_ms: None,
        compile_exit_code: None,
        compile_diagnostics: Vec::new(),
        compile_diagnostics_truncated: false,
        compile_diagnostics_original_bytes: 0,
        case_results: Vec::new(),
        persisted: false,
        system_error_code: None,
        system_error_message: None,
        started_at: "2026-12-28T00:00:00Z".to_string(),
        finished_at: "2026-12-28T00:00:01Z".to_string(),
        duration_ms: 1000,
    }
}

fn test_case(is_public: bool) -> TestCase {
    TestCase {
        number: 1,
        is_public,
        input: "1 2\n".to_string(),
        expected_stdout: "3\n".to_string(),
    }
}

#[test]
fn close_requested_payload_is_camel_case() {
    let json = serde_json::to_value(CloseRequestedPayload {
        attempt_id: "a1".to_string(),
    })
    .expect("序列化");
    assert_eq!(json, json!({ "attemptId": "a1" }));
}

#[test]
fn startup_metrics_accepts_camel_case_and_optional_detail() {
    let metrics: StartupMetrics =
        serde_json::from_value(json!({ "phase": "workspace-ready", "elapsedMs": 1234 }))
            .expect("反序列化");
    assert_eq!(metrics.phase, "workspace-ready");
    assert_eq!(metrics.elapsed_ms, 1234);
    assert_eq!(metrics.detail, None);

    let metrics: StartupMetrics = serde_json::from_value(json!({
        "phase": "editor-mounted",
        "elapsedMs": 1500,
        "detail": "hello-sum",
    }))
    .expect("反序列化");
    assert_eq!(metrics.detail.as_deref(), Some("hello-sum"));
}

#[test]
fn judge_event_type_tags_are_exactly_the_five_pascal_case_names() {
    let events = [
        JudgeEvent::JudgeStarted {
            task_id: "t".to_string(),
            sequence: 1,
            mode: JudgeMode::Submit,
        },
        JudgeEvent::JudgeStageChanged {
            task_id: "t".to_string(),
            sequence: 2,
            stage: JudgeStage::Compiling,
        },
        JudgeEvent::CaseFinished {
            task_id: "t".to_string(),
            sequence: 3,
            case_result: CaseResult::skipped(&test_case(true)),
        },
        JudgeEvent::JudgeFailed {
            task_id: "t".to_string(),
            sequence: 4,
            system_error_code: SystemErrorCode::InternalError,
            message: "内部错误".to_string(),
        },
        JudgeEvent::JudgeFinished {
            task_id: "t".to_string(),
            sequence: 5,
            final_report: report(),
        },
    ];
    let types: Vec<String> = events
        .iter()
        .map(|event| {
            serde_json::to_value(event)
                .expect("序列化")
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(
        types,
        vec![
            "JudgeStarted",
            "JudgeStageChanged",
            "CaseFinished",
            "JudgeFailed",
            "JudgeFinished",
        ]
    );

    // 字段名 camelCase（`rename_all_fields`）。
    let started = serde_json::to_value(&events[0]).expect("序列化");
    assert_eq!(started["taskId"], "t");
    assert_eq!(started["sequence"], 1);
    assert_eq!(started["mode"], "SUBMIT");
    let finished = serde_json::to_value(&events[4]).expect("序列化");
    assert_eq!(finished["finalReport"]["status"], "AC");
    assert_eq!(finished["finalReport"]["failedCaseNumber"], Value::Null);
    let failed = serde_json::to_value(&events[3]).expect("序列化");
    assert_eq!(failed["systemErrorCode"], "INTERNAL_ERROR");
}

#[test]
fn hidden_case_result_omits_every_io_field() {
    let json = serde_json::to_value(CaseResult::skipped(&test_case(false))).expect("序列化");
    for key in ["input", "expected", "stdout", "stderr", "firstDiff", "hint"] {
        assert!(json.get(key).is_none(), "隐藏用例不得包含 {key}");
    }
    let text = json.to_string();
    assert!(
        !text.contains("1 2") && !text.contains("3\\n"),
        "隐藏用例内容泄漏：{text}"
    );
    assert_eq!(json["caseNumber"], 1);
    assert_eq!(json["isPublic"], false);
    assert_eq!(json["status"], "SKIPPED");
    // 顶层可选字段在 `CaseResult` 上是省略而非 null（与 `JudgeReport` 不同）。
    assert!(json.get("exitCode").is_none());
}

#[test]
fn public_case_result_carries_io_fields() {
    let mut result = CaseResult::skipped(&test_case(true));
    result.status = CaseStatus::Wa;
    result.exit_code = Some(0);
    result.input = Some("1 2\n".to_string());
    result.expected = Some("3\n".to_string());
    result.stdout = Some("4\n".to_string());
    let json = serde_json::to_value(result).expect("序列化");
    assert_eq!(json["isPublic"], true);
    assert_eq!(json["status"], "WA");
    assert_eq!(json["exitCode"], 0);
    assert_eq!(json["input"], "1 2\n");
    assert_eq!(json["expected"], "3\n");
    assert_eq!(json["stdout"], "4\n");
    assert!(json.get("firstDiff").is_none());
}

#[test]
fn user_context_and_operation_error_are_camel_case() {
    let ctx = application::UserContext {
        user_id: "u1".to_string(),
        session_id: "s1".to_string(),
    };
    assert_eq!(
        serde_json::to_value(&ctx).expect("序列化"),
        json!({ "userId": "u1", "sessionId": "s1" })
    );
    let back: application::UserContext = serde_json::from_value(json!({
        "userId": "u1", "sessionId": "s1"
    }))
    .expect("反序列化");
    assert_eq!(back, ctx);

    let err = OperationError::from_code(OperationErrorCode::TaskInProgress);
    let json = serde_json::to_value(&err).expect("序列化");
    assert_eq!(json["code"], "TASK_IN_PROGRESS");
    assert!(json.get("retryable").is_some());
    assert!(json.get("detail").is_none());

    let err = OperationError::from_code(OperationErrorCode::StaleRevision)
        .with_detail(json!({ "expectedRevision": 3, "actualRevision": 2 }));
    let json = serde_json::to_value(&err).expect("序列化");
    assert_eq!(json["detail"]["expectedRevision"], 3);
}
