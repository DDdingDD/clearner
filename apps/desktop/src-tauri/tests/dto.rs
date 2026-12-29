//! 桌面层序列化契约：守护前端 `gateways/types.ts` 这份手写镜像。
//!
//! 这些测试固定的是 IPC 线上实际出现的 JSON 形状（camelCase、`type` 判别名、
//! 隐藏用例不含 I/O），改 `protocol.rs` / `dto.rs` / application DTO 而不同步 TS 类型会在这里先失败。

use application::{
    BootContext, CodeRow, CodeSnapshot, CompletionFilter, HeadingDto, JudgeResult, LearningPath,
    LessonNode, LessonStatus, ProblemDetail, ProblemFilter, ProblemListItem, QuizNode, QuizStatus,
    RecommendedItem, ResetCodeResult, Solution, ToolchainState, ToolchainStatus, TutorialDetail,
    TutorialProgressResult, TutorialRef, UnitNode, UnitStatus, UserSettings,
};
use clearner_desktop::dto::{CloseRequestedPayload, StartupMetrics};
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
        completed: false,
        content_updated: false,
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
            "completed": false,
            "contentUpdated": false,
        })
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
