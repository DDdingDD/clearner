//! 桌面层序列化契约：守护前端 `gateways/types.ts` 这份手写镜像。
//!
//! 这些测试固定的是 IPC 线上实际出现的 JSON 形状（camelCase、`type` 判别名、
//! 隐藏用例不含 I/O），改 `protocol.rs` / `dto.rs` / application DTO 而不同步 TS 类型会在这里先失败。

use std::collections::BTreeMap;

use application::{
    BootContext, CodeRow, CodeSnapshot, CompletionFilter, FileSizeMismatch, HeadingDto,
    IntegrityRecord, JudgeResult, LearningPath, LessonNode, LessonStatus, LicenseText, NoticeEntry,
    ProblemDetail, ProblemFilter, ProblemListItem, QuizAttemptDetail, QuizAttemptSummary,
    QuizDraft, QuizNode, QuizOptionView, QuizQuestionOutcome, QuizQuestionView, QuizStatus,
    QuizView, RecommendedItem, ResetCodeResult, Solution, ThirdPartyNotices,
    ToolchainIntegrityDetail, ToolchainProgress, ToolchainState, ToolchainStatus, TutorialDetail,
    TutorialProgressResult, TutorialRef, UnitNode, UnitStatus, UserSettings, UserSummary,
    license_text,
};
use clearner_desktop::dto::{CloseRequestedPayload, QuizAnswers, StartupMetrics};
use content::{CaseSpec, Difficulty, ProblemType};
use judge_core::protocol::{
    CaseResult, CaseStatus, JudgeEvent, JudgeMode, JudgeReport, JudgeStage, TaskStatus, TestCase,
};
use judge_core::{OperationError, OperationErrorCode, SystemErrorCode};
use serde_json::{Value, json};
use storage::SubmissionSummary;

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

// ------------------------------------------------------------ 阶段 1a：练习查询 / 重置 / 判题结果

fn summary() -> SubmissionSummary {
    SubmissionSummary {
        task_id: "judge-abc".to_string(),
        problem_id: "sum-two-numbers".to_string(),
        content_version: "2026.12".to_string(),
        mode: JudgeMode::Submit,
        status: TaskStatus::Ac,
        failed_case_number: None,
        limit_event_at_ms: None,
        duration_ms: 1000,
        created_at: "2026-12-28T00:00:01Z".to_string(),
    }
}

#[test]
fn code_snapshot_is_the_code_triple_without_problem_summary() {
    let json = serde_json::to_value(CodeSnapshot {
        problem_id: "sum-two-numbers".to_string(),
        source: "int main(void) { return 0; }\n".to_string(),
        generation: 0,
        revision: 0,
    })
    .expect("序列化");
    assert_eq!(
        json,
        json!({
            "problemId": "sum-two-numbers",
            "source": "int main(void) { return 0; }\n",
            "generation": 0,
            "revision": 0,
        })
    );
    // 题面不再内嵌 `ProblemSummary`：由 `get_problem` 单独取（架构 §7.4）。
    assert!(json.get("problem").is_none());
}

#[test]
fn boot_context_no_longer_carries_problem_ids() {
    let context = BootContext {
        session_id: "s1".to_string(),
        user: None,
        needs_profile: true,
        data_dir: r"C:\data".to_string(),
        app_version: "0.1.0".to_string(),
        content_version: "2026.12".to_string(),
        toolchain: ToolchainStatus {
            state: ToolchainState::Checking,
            summary: "正在检查工具链".to_string(),
            dir: None,
            progress: None,
            verified: None,
            detail: None,
        },
        last_shutdown_clean: None,
        startup_warnings: Vec::new(),
    };
    let json = serde_json::to_value(&context).expect("序列化");
    assert!(
        json.get("problemIds").is_none(),
        "练习列表改由 list_problems 给出"
    );
    assert_eq!(json["toolchain"]["state"], "checking");
    assert_eq!(json["toolchain"]["dir"], Value::Null);
    assert_eq!(json["lastShutdownClean"], Value::Null);
    assert_eq!(json["contentVersion"], "2026.12");
    assert_eq!(json["needsProfile"], true);
}

#[test]
fn problem_filter_accepts_flat_camel_case_keys() {
    let filter: ProblemFilter = serde_json::from_value(json!({
        "unitId": "intro-c",
        "lessonId": null,
        "problemType": "LESSON",
        "difficulty": "INTRO",
        "status": "NOT_COMPLETED",
    }))
    .expect("反序列化");
    assert_eq!(filter.unit_id.as_deref(), Some("intro-c"));
    assert_eq!(filter.lesson_id, None);
    assert_eq!(filter.problem_type, Some(ProblemType::Lesson));
    assert_eq!(filter.difficulty, Some(Difficulty::Intro));
    assert_eq!(filter.status, Some(CompletionFilter::NotCompleted));

    let empty: ProblemFilter = serde_json::from_value(json!({})).expect("全部可选");
    assert_eq!(empty, ProblemFilter::default());
}

#[test]
fn problem_list_item_is_camel_case_with_screaming_enums() {
    let item = ProblemListItem {
        problem_id: "sum-two-numbers".to_string(),
        title: "两数之和".to_string(),
        unit_id: "intro-c".to_string(),
        lesson_id: Some("input-arithmetic".to_string()),
        problem_type: ProblemType::Lesson,
        difficulty: Difficulty::Intro,
        completed: true,
        content_updated: true,
        content_version: "2026.12".to_string(),
    };
    assert_eq!(
        serde_json::to_value(&item).expect("序列化"),
        json!({
            "problemId": "sum-two-numbers",
            "title": "两数之和",
            "unitId": "intro-c",
            "lessonId": "input-arithmetic",
            "problemType": "LESSON",
            "difficulty": "INTRO",
            "completed": true,
            "contentUpdated": true,
            "contentVersion": "2026.12",
        })
    );

    let comprehensive = ProblemListItem {
        lesson_id: None,
        problem_type: ProblemType::UnitComprehensive,
        ..item
    };
    let json = serde_json::to_value(comprehensive).expect("序列化");
    assert_eq!(json["lessonId"], Value::Null);
    assert_eq!(json["problemType"], "UNIT_COMPREHENSIVE");
}

#[test]
fn problem_detail_carries_public_cases_but_no_hidden_cases_or_solution() {
    let detail = ProblemDetail {
        problem_id: "sum-two-numbers".to_string(),
        title: "两数之和".to_string(),
        unit_id: "intro-c".to_string(),
        lesson_id: Some("input-arithmetic".to_string()),
        problem_type: ProblemType::Lesson,
        difficulty: Difficulty::Intro,
        statement: "读入两个整数……".to_string(),
        template: "/* TODO */\n".to_string(),
        hints: vec!["先用 scanf 读入".to_string()],
        public_cases: vec![CaseSpec {
            number: 1,
            input: "1 2\n".to_string(),
            expected_stdout: "3\n".to_string(),
        }],
        case_timeout_ms: 2000,
        memory_limit_mib: 256,
        content_version: "2026.12".to_string(),
        completed: true,
        content_updated: false,
        last_task_id: Some("judge-abc".to_string()),
    };
    let json = serde_json::to_value(&detail).expect("序列化");
    assert_eq!(
        json,
        json!({
            "problemId": "sum-two-numbers",
            "title": "两数之和",
            "unitId": "intro-c",
            "lessonId": "input-arithmetic",
            "problemType": "LESSON",
            "difficulty": "INTRO",
            "statement": "读入两个整数……",
            "template": "/* TODO */\n",
            "hints": ["先用 scanf 读入"],
            "publicCases": [{ "number": 1, "input": "1 2\n", "expectedStdout": "3\n" }],
            "caseTimeoutMs": 2000,
            "memoryLimitMiB": 256,
            "contentVersion": "2026.12",
            "completed": true,
            "contentUpdated": false,
            "lastTaskId": "judge-abc",
        })
    );
    // 从未判题的练习：`lastTaskId` 为 null，前端据此决定是否去取历史摘要（JDG-011）。
    let fresh = ProblemDetail {
        completed: false,
        last_task_id: None,
        ..detail.clone()
    };
    assert_eq!(
        serde_json::to_value(&fresh).expect("序列化")["lastTaskId"],
        Value::Null
    );
    // 隐藏用例、参考解答与解析只能经 get_solution 单独取（PRB-003、RST-008）。
    for key in ["hiddenCases", "solution", "explanation", "tests"] {
        assert!(json.get(key).is_none(), "ProblemDetail 不得包含 {key}");
    }
}

#[test]
fn solution_and_reset_result_are_camel_case() {
    let solution = Solution {
        problem_id: "sum-two-numbers".to_string(),
        solution: "int main(void) { return 0; }\n".to_string(),
        explanation: "scanf 的格式串……".to_string(),
        content_version: "2026.12".to_string(),
    };
    assert_eq!(
        serde_json::to_value(&solution).expect("序列化"),
        json!({
            "problemId": "sum-two-numbers",
            "solution": "int main(void) { return 0; }\n",
            "explanation": "scanf 的格式串……",
            "contentVersion": "2026.12",
        })
    );

    let reset = ResetCodeResult {
        row: CodeRow {
            problem_id: "sum-two-numbers".to_string(),
            generation: 2,
            revision: 1,
            code_path: r"C:\data\users\u1\sum-two-numbers\main.c".to_string(),
            content_version: "2026.12".to_string(),
            updated_at: "2026-12-28T00:00:00Z".to_string(),
        },
        template: "/* TODO */\n".to_string(),
    };
    let json = serde_json::to_value(&reset).expect("序列化");
    assert_eq!(json["row"]["generation"], 2);
    assert_eq!(json["row"]["revision"], 1);
    assert_eq!(
        json["row"]["codePath"],
        r"C:\data\users\u1\sum-two-numbers\main.c"
    );
    assert_eq!(json["template"], "/* TODO */\n");
}

#[test]
fn submission_summary_is_camel_case_without_any_case_io() {
    let json = serde_json::to_value(summary()).expect("序列化");
    assert_eq!(
        json,
        json!({
            "taskId": "judge-abc",
            "problemId": "sum-two-numbers",
            "contentVersion": "2026.12",
            "mode": "SUBMIT",
            "status": "AC",
            "failedCaseNumber": null,
            "limitEventAtMs": null,
            "durationMs": 1000,
            "createdAt": "2026-12-28T00:00:01Z",
        })
    );
    // 摘要是任务级的（SRS 12.2）：没有用例结果、用例 I/O，也没有编译诊断。
    for key in [
        "caseResults",
        "input",
        "expected",
        "stdout",
        "stderr",
        "firstDiff",
        "compileDiagnostics",
        "persisted",
    ] {
        assert!(json.get(key).is_none(), "摘要不得包含 {key}");
    }
}

#[test]
fn judge_result_is_full_summary_only_or_null() {
    let full = JudgeResult {
        task_id: "judge-abc".to_string(),
        problem_id: "sum-two-numbers".to_string(),
        report: Some(report()),
        summary: Some(summary()),
    };
    let json = serde_json::to_value(&full).expect("序列化");
    assert_eq!(json["taskId"], "judge-abc");
    assert_eq!(json["problemId"], "sum-two-numbers");
    assert_eq!(json["report"]["status"], "AC");
    assert_eq!(json["report"]["persisted"], false);
    assert_eq!(json["summary"]["status"], "AC");

    // 较早任务只剩摘要（内存里的最近报告已被更新任务替换）。
    let older = JudgeResult {
        report: None,
        ..full
    };
    let json = serde_json::to_value(&older).expect("序列化");
    assert_eq!(json["report"], Value::Null);
    assert!(json["summary"].is_object());

    // 不存在或非本人：命令返回 `None` → 线上是 `null`，不是错误码。
    assert_eq!(
        serde_json::to_value(Option::<JudgeResult>::None).expect("序列化"),
        Value::Null
    );
}

// ------------------------------------------------------------ 阶段 1b：学习路径 / 教程 / 设置

fn lesson_item() -> ProblemListItem {
    ProblemListItem {
        problem_id: "sum-two-numbers".to_string(),
        title: "两数之和".to_string(),
        unit_id: "formatted-io".to_string(),
        lesson_id: Some("input-arithmetic".to_string()),
        problem_type: ProblemType::Lesson,
        difficulty: Difficulty::Intro,
        completed: false,
        content_updated: false,
        content_version: "2026.12".to_string(),
    }
}

fn unit_node(lessons: Vec<LessonNode>) -> UnitNode {
    UnitNode {
        unit_id: "formatted-io".to_string(),
        title: "格式化输入输出".to_string(),
        summary: "printf 与 scanf".to_string(),
        status: UnitStatus::InProgress,
        lessons,
        comprehensive_problems: vec![ProblemListItem {
            lesson_id: None,
            problem_type: ProblemType::UnitComprehensive,
            completed: true,
            content_updated: true,
            ..lesson_item()
        }],
        quiz: QuizNode {
            quiz_id: "formatted-io-quiz".to_string(),
            title: "单元测验".to_string(),
            status: QuizStatus::NotPassed,
            last_score: None,
            best_score: None,
            total_score: 10,
            passing_score: 6,
        },
    }
}

fn lesson_node() -> LessonNode {
    LessonNode {
        lesson_id: "input-arithmetic".to_string(),
        title: "读取输入并计算".to_string(),
        status: LessonStatus::InProgress,
        tutorial: TutorialRef {
            tutorial_id: "scanf-and-arithmetic".to_string(),
            title: "用 scanf 读取输入".to_string(),
            reading_minutes: 7,
            read: true,
            last_anchor: Some("types".to_string()),
        },
        problems: vec![lesson_item()],
    }
}

#[test]
fn learning_path_is_camel_case_with_tagged_recommendation() {
    let path = LearningPath {
        units: vec![unit_node(vec![lesson_node()])],
        recommended_item: Some(RecommendedItem::Lesson {
            lesson_id: "input-arithmetic".to_string(),
        }),
        all_completed: false,
    };
    assert_eq!(
        serde_json::to_value(&path).expect("序列化"),
        json!({
            "units": [{
                "unitId": "formatted-io",
                "title": "格式化输入输出",
                "summary": "printf 与 scanf",
                "status": "IN_PROGRESS",
                "lessons": [{
                    "lessonId": "input-arithmetic",
                    "title": "读取输入并计算",
                    "status": "IN_PROGRESS",
                    "tutorial": {
                        "tutorialId": "scanf-and-arithmetic",
                        "title": "用 scanf 读取输入",
                        "readingMinutes": 7,
                        "read": true,
                        "lastAnchor": "types",
                    },
                    "problems": [{
                        "problemId": "sum-two-numbers",
                        "title": "两数之和",
                        "unitId": "formatted-io",
                        "lessonId": "input-arithmetic",
                        "problemType": "LESSON",
                        "difficulty": "INTRO",
                        "completed": false,
                        "contentUpdated": false,
                        "contentVersion": "2026.12",
                    }],
                }],
                "comprehensiveProblems": [{
                    "problemId": "sum-two-numbers",
                    "title": "两数之和",
                    "unitId": "formatted-io",
                    "lessonId": null,
                    "problemType": "UNIT_COMPREHENSIVE",
                    "difficulty": "INTRO",
                    "completed": true,
                    "contentUpdated": true,
                    "contentVersion": "2026.12",
                }],
                "quiz": {
                    "quizId": "formatted-io-quiz",
                    "title": "单元测验",
                    "status": "NOT_PASSED",
                    "lastScore": null,
                    "bestScore": null,
                    "totalScore": 10,
                    "passingScore": 6,
                },
            }],
            "recommendedItem": { "type": "LESSON", "lessonId": "input-arithmetic" },
            "allCompleted": false,
        })
    );

    // 推荐项按 `type` 打标签，字段 camelCase；全部完成时为 null。
    let tagged = |item: RecommendedItem| {
        serde_json::to_value(LearningPath {
            recommended_item: Some(item),
            ..path.clone()
        })
        .expect("序列化")["recommendedItem"]
            .clone()
    };
    assert_eq!(
        tagged(RecommendedItem::ComprehensiveProblem {
            problem_id: "formatted-io-summary".to_string(),
        }),
        json!({ "type": "COMPREHENSIVE_PROBLEM", "problemId": "formatted-io-summary" })
    );
    assert_eq!(
        tagged(RecommendedItem::Quiz {
            quiz_id: "formatted-io-quiz".to_string(),
        }),
        json!({ "type": "QUIZ", "quizId": "formatted-io-quiz" })
    );
    let done = LearningPath {
        recommended_item: None,
        all_completed: true,
        ..path.clone()
    };
    let json = serde_json::to_value(&done).expect("序列化");
    assert_eq!(json["recommendedItem"], Value::Null);
    assert_eq!(json["allCompleted"], true);
    // 测验节点永不携带题目（LRN-003）。
    assert!(json["units"][0]["quiz"].get("questions").is_none());
}

#[test]
fn tutorial_detail_and_progress_result_are_camel_case() {
    let detail = TutorialDetail {
        tutorial_id: "scanf-and-arithmetic".to_string(),
        lesson_id: "input-arithmetic".to_string(),
        unit_id: "formatted-io".to_string(),
        title: "用 scanf 读取输入".to_string(),
        reading_minutes: 7,
        markdown: "## scanf 把输入写入变量 {#scanf-basic}\n".to_string(),
        headings: vec![HeadingDto {
            level: 2,
            text: "scanf 把输入写入变量".to_string(),
            anchor: "scanf-basic".to_string(),
        }],
        read: false,
        last_anchor: None,
        problems: vec![lesson_item()],
        content_version: "2026.12".to_string(),
    };
    let json = serde_json::to_value(&detail).expect("序列化");
    assert_eq!(
        json,
        json!({
            "tutorialId": "scanf-and-arithmetic",
            "lessonId": "input-arithmetic",
            "unitId": "formatted-io",
            "title": "用 scanf 读取输入",
            "readingMinutes": 7,
            "markdown": "## scanf 把输入写入变量 {#scanf-basic}\n",
            "headings": [{ "level": 2, "text": "scanf 把输入写入变量", "anchor": "scanf-basic" }],
            "read": false,
            "lastAnchor": null,
            "problems": [{
                "problemId": "sum-two-numbers",
                "title": "两数之和",
                "unitId": "formatted-io",
                "lessonId": "input-arithmetic",
                "problemType": "LESSON",
                "difficulty": "INTRO",
                "completed": false,
                "contentUpdated": false,
                "contentVersion": "2026.12",
            }],
            "contentVersion": "2026.12",
        })
    );
    // 目录不带行号；`{#id}` 已剥离，正文原样下发由前端 remark 插件处理同样的锚点。
    assert!(json["headings"][0].get("line").is_none());
    assert!(!json["headings"][0]["text"].as_str().unwrap().contains("{#"));

    let result = TutorialProgressResult {
        tutorial_id: "scanf-and-arithmetic".to_string(),
        read: true,
        last_anchor: None,
    };
    assert_eq!(
        serde_json::to_value(&result).expect("序列化"),
        json!({ "tutorialId": "scanf-and-arithmetic", "read": true, "lastAnchor": null })
    );
}

#[test]
fn user_settings_are_camel_case() {
    assert_eq!(
        serde_json::to_value(UserSettings { font_size: 15 }).expect("序列化"),
        json!({ "fontSize": 15 })
    );
}

// ------------------------------------------------------------ 阶段 1c：测验 / 成绩历史

fn question_outcome() -> QuizQuestionOutcome {
    QuizQuestionOutcome {
        question_id: "q1".to_string(),
        kind: content::QuestionKind::SingleChoice,
        points: 10,
        earned: 10,
        selected: vec!["A".to_string()],
        correct: vec!["A".to_string()],
        explanation: "`printf` 的声明由 `<stdio.h>` 提供。".to_string(),
    }
}

#[test]
fn quiz_view_has_no_correct_or_explanation() {
    let view = QuizView {
        quiz_id: "intro-c-quiz".to_string(),
        unit_id: "intro-c".to_string(),
        title: "第一个 C 程序单元测验".to_string(),
        instructions: "共 10 题，满分 100 分。".to_string(),
        content_version: "2026.12".to_string(),
        total_score: 100,
        passing_score: 60,
        questions: vec![QuizQuestionView {
            question_id: "q1".to_string(),
            kind: content::QuestionKind::MultipleChoice,
            text: "下列哪些说法正确？".to_string(),
            options: vec![
                QuizOptionView {
                    id: "A".to_string(),
                    text: "`/* ... */` 会被忽略".to_string(),
                },
                QuizOptionView {
                    id: "B".to_string(),
                    text: "语句自上而下执行".to_string(),
                },
            ],
            points: 10,
        }],
        draft: Some(QuizDraft {
            answers: BTreeMap::from([("q1".to_string(), vec!["A".to_string()])]),
            content_version: "2026.12".to_string(),
        }),
    };
    let json = serde_json::to_value(&view).expect("序列化");
    assert_eq!(json["quizId"], "intro-c-quiz");
    assert_eq!(json["passingScore"], 60);
    assert_eq!(json["draft"]["answers"]["q1"], json!(["A"]));
    assert_eq!(json["draft"]["contentVersion"], "2026.12");
    let question = &json["questions"][0];
    assert_eq!(question["questionId"], "q1");
    assert_eq!(question["kind"], "MULTIPLE_CHOICE");
    assert_eq!(question["options"][0]["id"], "A");
    assert_eq!(question["points"], 10);
    // 提交前不得出现正确答案与解析（QUIZ-003）。
    for key in ["correct", "explanation"] {
        assert!(question.get(key).is_none(), "QuizView 不得包含 {key}");
    }
    assert!(!json.to_string().contains("`<stdio.h>` 提供"));

    // 没有草稿（或草稿属于旧内容版本）：`draft` 是显式 null，不是省略。
    let no_draft = QuizView {
        draft: None,
        ..view.clone()
    };
    assert_eq!(
        serde_json::to_value(&no_draft).expect("序列化")["draft"],
        Value::Null
    );
}

#[test]
fn quiz_attempt_detail_exposes_answers_and_explanations() {
    let detail = QuizAttemptDetail {
        attempt_id: "7f3c".to_string(),
        quiz_id: "intro-c-quiz".to_string(),
        content_version: "2026.12".to_string(),
        score: 90,
        total_score: 100,
        passing_score: 60,
        passed: true,
        submitted_at: "2026-12-29T10:00:00Z".to_string(),
        questions: vec![question_outcome()],
    };
    assert_eq!(
        serde_json::to_value(&detail).expect("序列化"),
        json!({
            "attemptId": "7f3c",
            "quizId": "intro-c-quiz",
            "contentVersion": "2026.12",
            "score": 90,
            "totalScore": 100,
            "passingScore": 60,
            "passed": true,
            "submittedAt": "2026-12-29T10:00:00Z",
            "questions": [{
                "questionId": "q1",
                "kind": "SINGLE_CHOICE",
                "points": 10,
                "earned": 10,
                "selected": ["A"],
                "correct": ["A"],
                "explanation": "`printf` 的声明由 `<stdio.h>` 提供。",
            }],
        })
    );
    // 不存在或非本人：`get_quiz_result` 返回 `None` → 线上是 `null`（与 get_judge_result 一致）。
    assert_eq!(
        serde_json::to_value(Option::<QuizAttemptDetail>::None).expect("序列化"),
        Value::Null
    );
}

#[test]
fn quiz_attempt_summary_shape() {
    let summary = QuizAttemptSummary {
        attempt_id: "7f3c".to_string(),
        quiz_id: "intro-c-quiz".to_string(),
        content_version: "2026.11".to_string(),
        score: 50,
        total_score: 100,
        passed: false,
        submitted_at: "2026-12-29T10:00:00Z".to_string(),
    };
    let json = serde_json::to_value(&summary).expect("序列化");
    assert_eq!(
        json,
        json!({
            "attemptId": "7f3c",
            "quizId": "intro-c-quiz",
            "contentVersion": "2026.11",
            "score": 50,
            "totalScore": 100,
            "passed": false,
            "submittedAt": "2026-12-29T10:00:00Z",
        })
    );
    // 历史条目只有摘要：逐题答案与解析经 get_quiz_result 单独取（QUIZ-008）。
    assert!(json.get("questions").is_none());
}

#[test]
fn quiz_answers_deserialize_from_object() {
    let answers: QuizAnswers = serde_json::from_value(json!({
        "q1": ["A"],
        "q5": ["B", "A"],
        "q9": []
    }))
    .expect("反序列化");
    assert_eq!(answers.len(), 3);
    assert_eq!(answers["q5"], vec!["B".to_string(), "A".to_string()]);
    assert_eq!(answers["q9"], [] as [String; 0]);

    // 空对象表示一道题都没答（前端提交前会禁用按钮，后端仍接受）。
    let none: QuizAnswers = serde_json::from_value(json!({})).expect("反序列化");
    assert_eq!(none, BTreeMap::new());
    // 单个选项不是数组：形状错误直接拒绝，不猜测。
    assert!(serde_json::from_value::<QuizAnswers>(json!({ "q1": "A" })).is_err());
}

// ------------------------------------------------------------ 阶段 1c：用户切换 / 清空进度 / 许可

#[test]
fn user_summary_and_third_party_notices_shape() {
    assert_eq!(
        serde_json::to_value(UserSummary {
            user_id: "u1".to_string(),
            display_name: "小明".to_string(),
        })
        .expect("序列化"),
        json!({ "userId": "u1", "displayName": "小明" })
    );
    // `list_users` 返回该形状的数组；`switch_user` / `clear_progress` 返回与 get_boot_context 同形的 BootContext。
    assert_eq!(
        serde_json::to_value(vec![UserSummary {
            user_id: "u1".to_string(),
            display_name: "小明".to_string(),
        }])
        .expect("序列化")[0]["displayName"],
        "小明"
    );

    let unavailable = ThirdPartyNotices {
        available: false,
        text: None,
        app_version: "0.1.0".to_string(),
        content_version: "2026.12".to_string(),
        toolchain: Vec::new(),
        rust: Vec::new(),
        npm: Vec::new(),
        webview2: Vec::new(),
    };
    assert_eq!(
        serde_json::to_value(&unavailable).expect("序列化"),
        json!({
            "available": false,
            "text": null,
            "appVersion": "0.1.0",
            "contentVersion": "2026.12",
            "toolchain": [],
            "rust": [],
            "npm": [],
            "webview2": [],
        })
    );
    let available = ThirdPartyNotices {
        available: true,
        text: Some("== mingw-w64-ucrt-x86_64-gcc ==".to_string()),
        ..unavailable
    };
    let json = serde_json::to_value(&available).expect("序列化");
    assert_eq!(json["available"], true);
    assert!(json["text"].is_string());
}

/// 结构化许可条目（INS-006，阶段 2(a)）：`license` / `source` / `licenseFile` / `repository` 的 `None`
/// 一律序列化为 `null`，不省略键——清单文件本身省略 `licenseFile` / `repository`，但 DTO 不省。
#[test]
fn notice_entry_shape() {
    let entry = NoticeEntry {
        name: "mingw-w64-ucrt-x86_64-tzdata".to_string(),
        version: "2025b-1".to_string(),
        license: None,
        source: Some("https://packages.msys2.org/package/mingw-w64-ucrt-x86_64-tzdata".to_string()),
        license_file: None,
        repository: None,
    };
    assert_eq!(
        serde_json::to_value(&entry).expect("序列化"),
        json!({
            "name": "mingw-w64-ucrt-x86_64-tzdata",
            "version": "2025b-1",
            "license": null,
            "source": "https://packages.msys2.org/package/mingw-w64-ucrt-x86_64-tzdata",
            "licenseFile": null,
            "repository": null,
        })
    );
    // 四组都是该形状的数组。
    let with_entries = ThirdPartyNotices {
        toolchain: vec![entry.clone()],
        webview2: vec![entry],
        ..ThirdPartyNotices {
            available: false,
            text: None,
            app_version: "0.1.0".to_string(),
            content_version: "2026.12".to_string(),
            rust: Vec::new(),
            npm: Vec::new(),
            toolchain: Vec::new(),
            webview2: Vec::new(),
        }
    };
    let json = serde_json::to_value(&with_entries).expect("序列化");
    assert_eq!(json["toolchain"][0]["license"], json!(null));
    assert_eq!(json["toolchain"][0]["name"], "mingw-w64-ucrt-x86_64-tzdata");
    assert_eq!(json["webview2"][0]["name"], "mingw-w64-ucrt-x86_64-tzdata");
}

/// `get_license_text`（INS-006、阶段 2(b)）：返回 `{textId, fileName, text}`，没有则 `null`（不是错误）；
/// 组名 / 包名 / 版本都是平铺的命令参数。
#[test]
fn license_text_shape() {
    let text = LicenseText {
        text_id: "copying-runtime-51de840a".to_string(),
        file_name: "COPYING.RUNTIME".to_string(),
        text: "===== COPYING.RUNTIME =====\nGCC RUNTIME LIBRARY EXCEPTION\n".to_string(),
    };
    assert_eq!(
        serde_json::to_value(&text).expect("序列化"),
        json!({
            "textId": "copying-runtime-51de840a",
            "fileName": "COPYING.RUNTIME",
            "text": "===== COPYING.RUNTIME =====\nGCC RUNTIME LIBRARY EXCEPTION\n",
        })
    );
    // 不认识的组名 / 版本不符 / 没收录的包返回 None（命令序列化为 null），与 application 的约定一致；
    // 正向用例（真实包有全文）在 application 的 notices 单元测试里。
    assert!(
        license_text("Toolchain", "mingw-w64-ucrt-x86_64-gcc", "16.2.0-9").is_none(),
        "组名大小写不符"
    );
    assert!(license_text("rust", "serde", "0.0.0-not-a-version").is_none());
    assert!(license_text("rust", "not-a-crate", "1.0.0").is_none());
}

// ------------------------------------------------------------ 阶段 2(a)：重命名 / 删除档案

/// `USER_DELETE_BLOCKED` 只带 `reason`（`current-user` / `last-profile`），不可重试；
/// 「判题进行中」复用 `USER_SWITCH_BLOCKED{reason: judge-active}`，形状与切换相同。
#[test]
fn user_delete_blocked_detail_shape() {
    for (code, reason) in [
        (OperationErrorCode::UserDeleteBlocked, "current-user"),
        (OperationErrorCode::UserDeleteBlocked, "last-profile"),
        (OperationErrorCode::UserSwitchBlocked, "judge-active"),
    ] {
        let err = OperationError::from_code(code).with_detail(json!({ "reason": reason }));
        let json = serde_json::to_value(&err).expect("序列化");
        assert_eq!(json["code"], code.to_string());
        assert_eq!(json["detail"], json!({ "reason": reason }));
        assert_eq!(json["retryable"], code.retryable(), "{reason}");
    }
    assert!(!OperationErrorCode::UserDeleteBlocked.retryable());

    // 名称非法走 INTERNAL_ERROR{invalid-display-name}（建档与重命名共用），`rename_user` 成功返回 UserSummary。
    let err = OperationError::from_code(OperationErrorCode::InternalError).with_detail(json!({
        "reason": "invalid-display-name", "charCount": 0, "maxChars": 32
    }));
    let json = serde_json::to_value(&err).expect("序列化");
    assert_eq!(json["detail"]["reason"], "invalid-display-name");
    assert_eq!(json["detail"]["maxChars"], 32);
}

// ------------------------------------------------------------ 阶段 2(a)：工具链三段自检

/// `ToolchainStatus` 四态（INS-003、架构 §11.4）：`Option` 一律 `null`；`Checking` 带 `progress`，
/// `Ready` 带 `verified` 记录，`Corrupt` 带 `detail`（五个列表字段齐全，`reason` 只在 `manifest` 段）。
#[test]
fn toolchain_status_shapes_for_progress_verified_and_corrupt() {
    fn status(
        state: ToolchainState,
        summary: &str,
        progress: Option<ToolchainProgress>,
        verified: Option<IntegrityRecord>,
        detail: Option<ToolchainIntegrityDetail>,
    ) -> ToolchainStatus {
        ToolchainStatus {
            state,
            summary: summary.to_string(),
            dir: Some(r"C:\app\.toolchain\ucrt64".to_string()),
            progress,
            verified,
            detail,
        }
    }
    let checking = status(
        ToolchainState::Checking,
        "正在校验工具链完整性",
        Some(ToolchainProgress {
            done: 512,
            total: 1024,
        }),
        None,
        None,
    );
    assert_eq!(
        serde_json::to_value(&checking).expect("序列化"),
        json!({
            "state": "checking",
            "summary": "正在校验工具链完整性",
            "dir": "C:\\app\\.toolchain\\ucrt64",
            "progress": { "done": 512, "total": 1024 },
            "verified": null,
            "detail": null,
        })
    );

    let ready = status(
        ToolchainState::Ready,
        "GCC 工具链就绪",
        None,
        Some(IntegrityRecord {
            fingerprint: "bb30c934".to_string(),
            lock_sha256: "8f733a1f".to_string(),
            app_version: "0.2.0".to_string(),
            verified_at: "2026-12-30T10:00:00+08:00".to_string(),
            file_count: 1910,
            total_bytes: 163 << 20,
        }),
        None,
    );
    let json = serde_json::to_value(&ready).expect("序列化");
    assert_eq!(json["state"], "ready");
    assert_eq!(json["progress"], Value::Null);
    assert_eq!(
        json["verified"],
        json!({
            "fingerprint": "bb30c934",
            "lockSha256": "8f733a1f",
            "appVersion": "0.2.0",
            "verifiedAt": "2026-12-30T10:00:00+08:00",
            "fileCount": 1910,
            "totalBytes": 163 << 20,
        })
    );

    let corrupt = status(
        ToolchainState::Corrupt,
        "GCC 工具链清单不可用（missing）：请重新获取或修复工具链",
        None,
        None,
        Some(ToolchainIntegrityDetail {
            stage: "manifest".to_string(),
            reason: Some("missing".to_string()),
            missing: Vec::new(),
            unreadable: Vec::new(),
            size_mismatch: Vec::new(),
            hash_mismatch: Vec::new(),
            truncated: false,
        }),
    );
    assert_eq!(
        serde_json::to_value(&corrupt).expect("序列化")["detail"],
        json!({
            "stage": "manifest",
            "reason": "missing",
            "missing": [],
            "unreadable": [],
            "sizeMismatch": [],
            "hashMismatch": [],
            "truncated": false,
        })
    );
}

/// 失败明细五个列表字段齐全（与 `TOOLCHAIN_INTEGRITY_FAILED.detail` 同形）。
#[test]
fn toolchain_integrity_detail_full_shape() {
    let full = ToolchainIntegrityDetail {
        stage: "full".to_string(),
        reason: None,
        missing: vec!["bin/gcc.exe".to_string()],
        unreadable: vec!["bin/as.exe".to_string()],
        size_mismatch: vec![FileSizeMismatch {
            path: "bin/cc1.exe".to_string(),
            expected_bytes: 3,
            actual_bytes: 4,
        }],
        hash_mismatch: vec!["lib/libc.a".to_string()],
        truncated: true,
    };
    assert_eq!(
        serde_json::to_value(&full).expect("序列化"),
        json!({
            "stage": "full",
            "reason": null,
            "missing": ["bin/gcc.exe"],
            "unreadable": ["bin/as.exe"],
            "sizeMismatch": [{ "path": "bin/cc1.exe", "expectedBytes": 3, "actualBytes": 4 }],
            "hashMismatch": ["lib/libc.a"],
            "truncated": true,
        })
    );
}
