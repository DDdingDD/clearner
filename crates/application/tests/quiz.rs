//! 测验集成测试（SRS QUIZ-001～011；架构 §9.3）：临时数据目录 + 仓库内容包的 `intro-c-quiz`
//! （10 题 × 10 分，60 分及格）。正确答案从内容包读取而不手抄；测试是本机脚本，允许读 `correct`。

use std::path::Path;
use std::sync::Arc;

use application::account::clear_progress;
use application::quiz::{quiz_key_from_meta, quiz_storage};
use application::shutdown::{abort_shutdown, begin_shutdown};
use application::{
    AppServices, CLIENT_ATTEMPT_ID_MAX_CHARS, QuizStatus, SubmitQuizRequest, UserContext,
    bootstrap, load_content, repo_content_dir, tokio_spawner,
};
use content::QuizMeta;
use judge_core::OperationErrorCode;
use quiz_core::Answers;
use serde_json::json;
use storage::{NewQuizAttempt, StorageError};

const QUIZ: &str = "intro-c-quiz";
const OTHER_QUIZ: &str = "formatted-io-quiz";

async fn boot(root: &Path) -> Arc<AppServices> {
    let content = Arc::new(load_content(&repo_content_dir()).expect("仓库内容包应能加载"));
    Arc::new(
        bootstrap(root.to_path_buf(), content, tokio_spawner())
            .await
            .expect("bootstrap 应成功"),
    )
}

async fn create_user(services: &AppServices, name: &str) -> UserContext {
    let user = services.users.create(name).await.expect("建档应成功");
    UserContext {
        user_id: user.user_id,
        session_id: services.session_id(),
    }
}

fn ctx_of(services: &AppServices, user_id: &str) -> UserContext {
    UserContext {
        user_id: user_id.to_string(),
        session_id: services.session_id(),
    }
}

/// 按内容包里的正确答案作答某测验的前 `correct` 题，其余题选一个错误选项（无「未答」）。
fn answers_with_score(services: &AppServices, quiz_id: &str, correct: usize) -> Answers {
    services
        .content
        .quiz(quiz_id)
        .expect("测验应在内容包里")
        .questions
        .iter()
        .enumerate()
        .map(|(index, question)| {
            let selected = if index < correct {
                question.correct.clone()
            } else {
                // 单选 / 判断选第一个错误项；多选只选正确项之外的一项（集合不等即 0 分）。
                vec![
                    question
                        .options
                        .iter()
                        .map(|option| option.id.clone())
                        .find(|id| !question.correct.contains(id))
                        .expect("每题至少有一个错误选项"),
                ]
            };
            (question.question_id.clone(), selected)
        })
        .collect()
}

fn submit_req(quiz_id: &str, client_attempt_id: &str, answers: Answers) -> SubmitQuizRequest {
    SubmitQuizRequest {
        quiz_id: quiz_id.to_string(),
        client_attempt_id: client_attempt_id.to_string(),
        answers,
    }
}

/// 越过服务层直接写一条成绩（模拟其它内容版本 / 重启前的历史）。
async fn seed_attempt(
    services: &AppServices,
    user_id: &str,
    quiz_id: &str,
    client_attempt_id: &str,
    content_version: &str,
    score: u32,
    passed: bool,
) -> String {
    let attempt_id = format!("seed-{client_attempt_id}");
    services
        .storage
        .insert_quiz_attempt(&NewQuizAttempt {
            user_id: user_id.to_string(),
            attempt_id: attempt_id.clone(),
            client_attempt_id: client_attempt_id.to_string(),
            quiz_id: quiz_id.to_string(),
            content_version: content_version.to_string(),
            score,
            total_score: 100,
            passed,
            answer_digest: format!("digest-{client_attempt_id}"),
            result_json: json!({
                "score": score,
                "totalScore": 100,
                "passingScore": 60,
                "passed": passed,
                "questions": [],
            })
            .to_string(),
        })
        .await
        .expect("写入成绩");
    attempt_id
}

async fn history_len(services: &AppServices, ctx: &UserContext, quiz_id: &str) -> usize {
    services
        .quizzes
        .history(ctx, quiz_id)
        .await
        .expect("history 应成功")
        .len()
}

// ------------------------------------------------------------ QUIZ-001/003：题面

#[tokio::test]
async fn get_quiz_json_has_no_correct_or_explanation() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services, "甲").await;
    let meta = services.content.quiz(QUIZ).expect("intro-c-quiz").clone();

    let view = services.quizzes.get(&ctx, QUIZ).await.expect("get_quiz");
    assert_eq!(view.quiz_id, QUIZ);
    assert_eq!(view.unit_id, meta.unit_id);
    assert_eq!(view.title, meta.title);
    assert_eq!(view.instructions, meta.instructions);
    assert_eq!(view.content_version, services.content.content_version());
    assert_eq!((view.total_score, view.passing_score), (100, 60));
    assert_eq!(view.questions.len(), meta.questions.len());
    assert_eq!(view.draft, None);

    let json = serde_json::to_value(&view).expect("序列化");
    assert_eq!(json["draft"], json!(null));
    for (index, question) in json["questions"]
        .as_array()
        .expect("数组")
        .iter()
        .enumerate()
    {
        for key in ["correct", "explanation"] {
            assert!(question.get(key).is_none(), "提交前不得包含 {key}");
        }
        assert_eq!(
            question["options"][0]["id"],
            meta.questions[index].options[0].id
        );
        assert_eq!(question["points"], 10);
        assert_eq!(question["kind"], json!(meta.questions[index].kind));
    }
    let text = json.to_string();
    for question in &meta.questions {
        assert!(
            !text.contains(&question.explanation),
            "解析文字泄漏：{}",
            question.explanation
        );
    }

    // 未知测验：CONTENT_NOT_FOUND{quizId}，不是空题面。
    let err = services
        .quizzes
        .get(&ctx, "no-such-quiz")
        .await
        .expect_err("未知测验应报错");
    assert_eq!(err.code, OperationErrorCode::ContentNotFound);
    assert_eq!(err.detail["field"], "quizId");
    assert_eq!(err.detail["value"], "no-such-quiz");
}

// ------------------------------------------------------------ QUIZ-004～008：提交与结果

#[tokio::test]
async fn submit_scores_and_persists_attempt() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services, "甲").await;
    let meta = services.content.quiz(QUIZ).expect("intro-c-quiz").clone();

    // 7 题正确（70 分）+ 3 题答错：通过；逐题有所选、正确答案与解析。
    let answers = answers_with_score(&services, QUIZ, 7);
    let detail = services
        .quizzes
        .submit(&ctx, &submit_req(QUIZ, "attempt-1", answers.clone()))
        .await
        .expect("提交应成功");
    assert_eq!(detail.quiz_id, QUIZ);
    assert_eq!(detail.content_version, services.content.content_version());
    assert_eq!(
        (detail.score, detail.total_score, detail.passing_score),
        (70, 100, 60)
    );
    assert!(detail.passed);
    assert_eq!(detail.questions.len(), 10);
    for (index, outcome) in detail.questions.iter().enumerate() {
        let question = &meta.questions[index];
        assert_eq!(outcome.question_id, question.question_id);
        assert_eq!(outcome.points, 10);
        assert_eq!(outcome.correct, question.correct);
        assert_eq!(outcome.explanation, question.explanation);
        assert_eq!(outcome.earned, if index < 7 { 10 } else { 0 });
        assert_eq!(outcome.kind, question.kind);
    }

    // 成绩已落库且只有一条；历史与按 ID 取详情都给出同一份成绩。
    let rows = services
        .storage
        .quiz_attempt_rows(&ctx.user_id, QUIZ)
        .await
        .expect("成绩行");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].attempt_id, detail.attempt_id);
    assert_eq!(
        rows[0].answer_digest,
        quiz_core::canonical_answers(&answers)
    );
    assert_eq!((rows[0].score, rows[0].passed), (70, true));
    let history = services.quizzes.history(&ctx, QUIZ).await.expect("history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].attempt_id, detail.attempt_id);
    assert_eq!(history[0].score, 70);
    assert!(history[0].passed);
    assert_eq!(history[0].submitted_at, detail.submitted_at);

    let fetched = services
        .quizzes
        .result(&ctx, &detail.attempt_id)
        .await
        .expect("result")
        .expect("成绩应存在");
    assert_eq!(fetched, detail);
    // 不存在 / 非本人 → None，不借用错误码。
    assert_eq!(
        services
            .quizzes
            .result(&ctx, "no-such-attempt")
            .await
            .expect("result"),
        None
    );
    let other = create_user(&services, "乙").await;
    assert_eq!(
        services
            .quizzes
            .result(&other, &detail.attempt_id)
            .await
            .expect("result"),
        None
    );
    assert_eq!(history_len(&services, &other, QUIZ).await, 0);

    // 未答的题：`selected` 为空、0 分。只答 6 题且全对 → 60 分恰好及格（QUIZ-005：>= 即通过）。
    let mut six = Answers::new();
    for question in meta.questions.iter().take(6) {
        six.insert(question.question_id.clone(), question.correct.clone());
    }
    let detail = services
        .quizzes
        .submit(&ctx, &submit_req(QUIZ, "attempt-2", six))
        .await
        .expect("提交应成功");
    assert_eq!(detail.score, 60);
    assert!(detail.passed);
    assert!(
        detail.questions[6..]
            .iter()
            .all(|q| q.selected.is_empty() && q.earned == 0)
    );
    assert_eq!(history_len(&services, &ctx, QUIZ).await, 2);
}

#[tokio::test]
async fn submit_is_idempotent_for_same_key_and_answers() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services, "甲").await;
    let mut answers = answers_with_score(&services, QUIZ, 8);
    let first = services
        .quizzes
        .submit(&ctx, &submit_req(QUIZ, "attempt-1", answers.clone()))
        .await
        .expect("提交应成功");

    // 多选题的选项顺序不同 → 指纹相同 → 返回同一条成绩，不重复追加。
    for selected in answers.values_mut() {
        selected.reverse();
    }
    let replay = services
        .quizzes
        .submit(&ctx, &submit_req(QUIZ, "attempt-1", answers))
        .await
        .expect("重放应成功");
    assert_eq!(replay, first);
    assert_eq!(history_len(&services, &ctx, QUIZ).await, 1);
}

#[tokio::test]
async fn submit_conflicts_for_same_key_different_answers() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services, "甲").await;
    services
        .quizzes
        .submit(
            &ctx,
            &submit_req(QUIZ, "attempt-1", answers_with_score(&services, QUIZ, 8)),
        )
        .await
        .expect("提交应成功");

    let err = services
        .quizzes
        .submit(
            &ctx,
            &submit_req(QUIZ, "attempt-1", answers_with_score(&services, QUIZ, 7)),
        )
        .await
        .expect_err("同键不同答案应冲突");
    assert_eq!(err.code, OperationErrorCode::QuizAttemptConflict);
    assert!(!err.retryable);
    assert_eq!(err.detail["clientAttemptId"], "attempt-1");
    assert_eq!(err.detail["reason"], "digest-mismatch");
    assert_eq!(history_len(&services, &ctx, QUIZ).await, 1);
}

#[tokio::test]
async fn submit_conflicts_for_same_key_different_quiz() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services, "甲").await;
    services
        .quizzes
        .submit(
            &ctx,
            &submit_req(QUIZ, "attempt-1", answers_with_score(&services, QUIZ, 8)),
        )
        .await
        .expect("提交应成功");

    let err = services
        .quizzes
        .submit(
            &ctx,
            &submit_req(
                OTHER_QUIZ,
                "attempt-1",
                answers_with_score(&services, OTHER_QUIZ, 10),
            ),
        )
        .await
        .expect_err("同键不同测验应冲突");
    assert_eq!(err.code, OperationErrorCode::QuizAttemptConflict);
    assert_eq!(err.detail["reason"], "quiz-mismatch");
    assert_eq!(history_len(&services, &ctx, QUIZ).await, 1);
    assert_eq!(history_len(&services, &ctx, OTHER_QUIZ).await, 0);
}

// ------------------------------------------------------------ QUIZ-010：非法输入不建记录

#[tokio::test]
async fn submit_rejects_invalid_answers_without_writing() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services, "甲").await;

    let cases: [(Answers, &str, &str, &str); 3] = [
        (
            Answers::from([("nope".to_string(), vec!["A".to_string()])]),
            "answers",
            "answers[nope]",
            "unknown-question",
        ),
        (
            Answers::from([("q1".to_string(), vec!["Z".to_string()])]),
            "answers",
            "answers[q1].Z",
            "unknown-option",
        ),
        (
            Answers::from([("q1".to_string(), vec!["A".to_string(), "B".to_string()])]),
            "answers",
            "answers[q1]",
            "too-many-selections",
        ),
    ];
    for (answers, stage, field, reason) in cases {
        let err = services
            .quizzes
            .submit(&ctx, &submit_req(QUIZ, "attempt-1", answers))
            .await
            .expect_err("非法答案应被拒绝");
        assert_eq!(err.code, OperationErrorCode::QuizContentInvalid, "{reason}");
        assert!(!err.retryable);
        assert_eq!(err.detail["stage"], stage);
        assert_eq!(err.detail["field"], field);
        assert_eq!(err.detail["reason"], reason);
    }

    // 幂等键长度：空 / 超过 64 字符 → INTERNAL_ERROR{invalid-client-attempt-id}；64 字符合法。
    let too_long = "x".repeat(CLIENT_ATTEMPT_ID_MAX_CHARS + 1);
    for key in ["", too_long.as_str()] {
        let err = services
            .quizzes
            .submit(&ctx, &submit_req(QUIZ, key, Answers::new()))
            .await
            .expect_err("非法幂等键应被拒绝");
        assert_eq!(err.code, OperationErrorCode::InternalError);
        assert_eq!(err.detail["reason"], "invalid-client-attempt-id");
        assert_eq!(err.detail["maxChars"], CLIENT_ATTEMPT_ID_MAX_CHARS);
    }
    services
        .quizzes
        .submit(
            &ctx,
            &submit_req(
                QUIZ,
                &"k".repeat(CLIENT_ATTEMPT_ID_MAX_CHARS),
                Answers::new(),
            ),
        )
        .await
        .expect("64 字符的幂等键应被接受");

    // 未知测验仍是 CONTENT_NOT_FOUND；旧会话 SESSION_EXPIRED；以上都没有建成绩。
    let err = services
        .quizzes
        .submit(
            &ctx,
            &submit_req("no-such-quiz", "attempt-9", Answers::new()),
        )
        .await
        .expect_err("未知测验应报错");
    assert_eq!(err.code, OperationErrorCode::ContentNotFound);
    let stale = UserContext {
        session_id: "stale".to_string(),
        ..ctx.clone()
    };
    let err = services
        .quizzes
        .submit(&stale, &submit_req(QUIZ, "attempt-2", Answers::new()))
        .await
        .expect_err("旧会话应被拒绝");
    assert_eq!(err.code, OperationErrorCode::SessionExpired);
    assert_eq!(
        services
            .storage
            .quiz_attempt_rows(&ctx.user_id, QUIZ)
            .await
            .expect("成绩行")
            .len(),
        1,
        "只有 64 字符幂等键那次（0 分）落了库"
    );
}

fn meta_with(json_value: serde_json::Value) -> QuizMeta {
    serde_json::from_value(json_value).expect("测试用 QuizMeta 应能反序列化")
}

fn valid_meta_json() -> serde_json::Value {
    json!({
        "quizId": QUIZ,
        "unitId": "intro-c",
        "title": "t",
        "instructions": "",
        "totalScore": 20,
        "passingScore": 10,
        "questions": [
            { "questionId": "q1", "kind": "SINGLE_CHOICE", "text": "?", "points": 10, "correct": ["A"],
              "options": [{ "id": "A", "text": "a" }, { "id": "B", "text": "b" }], "explanation": "e" },
            { "questionId": "q2", "kind": "MULTIPLE_CHOICE", "text": "?", "points": 10, "correct": ["A", "B"],
              "options": [{ "id": "A", "text": "a" }, { "id": "B", "text": "b" }, { "id": "C", "text": "c" }], "explanation": "e" },
        ],
    })
}

/// QUIZ-005 的防御性再查：严格加载下内容包不会有这些问题，但服务层不信任它。
#[test]
fn quiz_key_from_meta_rejects_inconsistent_meta() {
    let key = quiz_key_from_meta(&meta_with(valid_meta_json())).expect("一致的 meta 应通过");
    assert_eq!(
        key.questions[0].option_ids,
        vec!["A".to_string(), "B".to_string()]
    );
    assert_eq!(
        key.questions[1].kind,
        quiz_core::QuestionKind::MultipleChoice
    );

    let cases: [(serde_json::Value, &str, &str); 4] = [
        {
            let mut meta = valid_meta_json();
            meta["totalScore"] = json!(30);
            (meta, "totalScore", "total-score-mismatch")
        },
        {
            let mut meta = valid_meta_json();
            meta["passingScore"] = json!(0);
            (meta, "passingScore", "passing-score-zero")
        },
        {
            let mut meta = valid_meta_json();
            meta["passingScore"] = json!(21);
            (meta, "passingScore", "passing-score-above-total")
        },
        {
            let mut meta = valid_meta_json();
            meta["questions"][0]["correct"] = json!(["A", "B"]);
            (
                meta,
                "questions[q1].correct",
                "single-choice-requires-one-correct",
            )
        },
    ];
    for (meta, field, reason) in cases {
        let err = quiz_key_from_meta(&meta_with(meta)).expect_err("不一致的 meta 应被拒绝");
        assert_eq!(err.code, OperationErrorCode::QuizContentInvalid, "{reason}");
        assert_eq!(err.detail["stage"], "key");
        assert_eq!(err.detail["field"], field);
        assert_eq!(err.detail["reason"], reason);
    }
}

/// QUIZ-010 / D14：数据库本身的问题保留原码；其余存储故障归 `QUIZ_STORAGE_FAILED`，可重试，
/// 绝不变成判题的 `SYSTEM_ERROR`。
#[test]
fn quiz_storage_error_mapping() {
    let kept = [
        (
            StorageError::Connect("c".into()),
            OperationErrorCode::DbCorrupt,
        ),
        (
            StorageError::Migration("m".into()),
            OperationErrorCode::DbMigrationFailed,
        ),
        (
            StorageError::Corrupt("x".into()),
            OperationErrorCode::DbCorrupt,
        ),
    ];
    for (err, code) in kept {
        assert_eq!(quiz_storage(err).code, code);
    }
    let mapped = [
        StorageError::Internal("boom".into()),
        StorageError::StaleRevision {
            current: 2,
            requested: 1,
        },
        StorageError::io(
            std::path::Path::new("q"),
            std::io::Error::new(std::io::ErrorKind::StorageFull, "full"),
        ),
    ];
    for err in mapped {
        let operation = quiz_storage(err);
        assert_eq!(operation.code, OperationErrorCode::QuizStorageFailed);
        assert!(operation.retryable);
        assert!(operation.detail["message"].is_string());
    }
}

// ------------------------------------------------------------ QUIZ-008：历史

#[tokio::test]
async fn history_lists_all_versions_newest_first() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services, "甲").await;
    let version = services.content.content_version().to_string();

    seed_attempt(&services, &ctx.user_id, QUIZ, "old-1", "0.0.1", 90, true).await;
    seed_attempt(&services, &ctx.user_id, QUIZ, "old-2", "0.0.1", 40, false).await;
    let current = services
        .quizzes
        .submit(
            &ctx,
            &submit_req(QUIZ, "now", answers_with_score(&services, QUIZ, 5)),
        )
        .await
        .expect("提交应成功");
    seed_attempt(
        &services,
        &ctx.user_id,
        OTHER_QUIZ,
        "other",
        "0.0.1",
        100,
        true,
    )
    .await;

    let history = services.quizzes.history(&ctx, QUIZ).await.expect("history");
    assert_eq!(history.len(), 3);
    // 最新在前；只列本测验、跨版本。
    assert_eq!(history[0].attempt_id, current.attempt_id);
    assert_eq!(history[0].content_version, version);
    assert_eq!(history[1].attempt_id, "seed-old-2");
    assert_eq!(history[1].content_version, "0.0.1");
    assert_eq!(history[2].attempt_id, "seed-old-1");
    assert_eq!((history[2].score, history[2].passed), (90, true));
    // 旧版本成绩的详情仍可取（快照随成绩保存）。
    let old = services
        .quizzes
        .result(&ctx, "seed-old-1")
        .await
        .expect("result")
        .expect("旧成绩应存在");
    assert_eq!(old.content_version, "0.0.1");
    assert_eq!(old.questions.len(), 0);

    // 未知测验 → CONTENT_NOT_FOUND，不是空历史。
    let err = services
        .quizzes
        .history(&ctx, "no-such-quiz")
        .await
        .expect_err("未知测验应报错");
    assert_eq!(err.code, OperationErrorCode::ContentNotFound);
}

// ------------------------------------------------------------ QUIZ-011：草稿

#[tokio::test]
async fn drafts_are_isolated_per_user() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let alice = create_user(&services, "甲").await;
    let bob = create_user(&services, "乙").await;
    let version = services.content.content_version().to_string();
    let alice_answers = answers_with_score(&services, QUIZ, 3);
    let bob_answers = answers_with_score(&services, QUIZ, 9);

    services
        .quizzes
        .save_draft(&alice, QUIZ, &alice_answers)
        .await
        .expect("写草稿");
    assert_eq!(
        services.quizzes.get(&alice, QUIZ).await.expect("get").draft,
        Some(application::QuizDraft {
            answers: alice_answers.clone(),
            content_version: version.clone(),
        })
    );
    assert_eq!(
        services.quizzes.get(&bob, QUIZ).await.expect("get").draft,
        None
    );

    // 各写各的；再次读取互不影响；覆盖写只换答案。
    services
        .quizzes
        .save_draft(&bob, QUIZ, &bob_answers)
        .await
        .expect("写草稿");
    assert_eq!(
        services.quizzes.get(&bob, QUIZ).await.expect("get").draft,
        Some(application::QuizDraft {
            answers: bob_answers,
            content_version: version.clone(),
        })
    );
    assert_eq!(
        services.quizzes.get(&alice, QUIZ).await.expect("get").draft,
        Some(application::QuizDraft {
            answers: alice_answers.clone(),
            content_version: version,
        })
    );
    let empty = Answers::new();
    services
        .quizzes
        .save_draft(&alice, QUIZ, &empty)
        .await
        .expect("覆盖草稿");
    assert_eq!(
        services.quizzes.get(&alice, QUIZ).await.expect("get").draft,
        Some(application::QuizDraft {
            answers: empty,
            content_version: services.content.content_version().to_string(),
        })
    );

    // 非法答案不写草稿；旧会话同样被拒。
    let err = services
        .quizzes
        .save_draft(
            &alice,
            QUIZ,
            &Answers::from([("q1".to_string(), vec!["Z".to_string()])]),
        )
        .await
        .expect_err("非法草稿应被拒绝");
    assert_eq!(err.code, OperationErrorCode::QuizContentInvalid);
    assert_eq!(err.detail["stage"], "answers");
    let stale = UserContext {
        session_id: "stale".to_string(),
        ..alice.clone()
    };
    let err = services
        .quizzes
        .save_draft(&stale, QUIZ, &Answers::new())
        .await
        .expect_err("旧会话应被拒绝");
    assert_eq!(err.code, OperationErrorCode::SessionExpired);
    assert_eq!(
        services.quizzes.get(&alice, QUIZ).await.expect("get").draft,
        Some(application::QuizDraft {
            answers: Answers::new(),
            content_version: services.content.content_version().to_string(),
        })
    );
}

#[tokio::test]
async fn stale_draft_is_not_returned_after_content_update() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services, "甲").await;
    let answers = answers_with_score(&services, QUIZ, 4);
    services
        .storage
        .upsert_quiz_draft(
            &ctx.user_id,
            QUIZ,
            &serde_json::to_string(&answers).expect("序列化"),
            "0.0.1-old",
        )
        .await
        .expect("写旧版本草稿");

    // 旧版本草稿不回传：题目集合可能已变，让用户重新作答。
    assert_eq!(
        services.quizzes.get(&ctx, QUIZ).await.expect("get").draft,
        None
    );

    // 当前版本草稿正常回传。
    services
        .quizzes
        .save_draft(&ctx, QUIZ, &answers)
        .await
        .expect("写草稿");
    let draft = services
        .quizzes
        .get(&ctx, QUIZ)
        .await
        .expect("get")
        .draft
        .expect("当前版本草稿应回传");
    assert_eq!(draft.answers, answers);
    assert_eq!(draft.content_version, services.content.content_version());

    // 草稿 JSON 损坏：只记警告，当作没有草稿，不阻止答题。
    services
        .storage
        .upsert_quiz_draft(
            &ctx.user_id,
            QUIZ,
            "not json",
            services.content.content_version(),
        )
        .await
        .expect("写损坏草稿");
    assert_eq!(
        services.quizzes.get(&ctx, QUIZ).await.expect("get").draft,
        None
    );
}

#[tokio::test]
async fn submit_consumes_draft() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services, "甲").await;
    let answers = answers_with_score(&services, QUIZ, 10);
    services
        .quizzes
        .save_draft(&ctx, QUIZ, &answers)
        .await
        .expect("写草稿");
    assert!(
        services
            .quizzes
            .get(&ctx, QUIZ)
            .await
            .expect("get")
            .draft
            .is_some()
    );

    // 提交成功：同一事务内删除草稿。
    services
        .quizzes
        .submit(&ctx, &submit_req(QUIZ, "attempt-1", answers.clone()))
        .await
        .expect("提交应成功");
    assert!(
        services
            .quizzes
            .get(&ctx, QUIZ)
            .await
            .expect("get")
            .draft
            .is_none()
    );
    assert!(
        services
            .storage
            .quiz_draft(&ctx.user_id, QUIZ)
            .await
            .expect("草稿")
            .is_none()
    );

    // 幂等重放（Duplicate）不动草稿：提交后又开始作答的内容不会被一次重试抹掉。
    services
        .quizzes
        .save_draft(&ctx, QUIZ, &answers_with_score(&services, QUIZ, 2))
        .await
        .expect("再次写草稿");
    services
        .quizzes
        .submit(&ctx, &submit_req(QUIZ, "attempt-1", answers))
        .await
        .expect("重放应成功");
    assert!(
        services
            .quizzes
            .get(&ctx, QUIZ)
            .await
            .expect("get")
            .draft
            .is_some()
    );

    // 提交失败（非法答案）不消费草稿。
    let err = services
        .quizzes
        .submit(
            &ctx,
            &submit_req(
                QUIZ,
                "attempt-2",
                Answers::from([("q1".to_string(), vec!["Z".to_string()])]),
            ),
        )
        .await
        .expect_err("非法答案应被拒绝");
    assert_eq!(err.code, OperationErrorCode::QuizContentInvalid);
    assert!(
        services
            .quizzes
            .get(&ctx, QUIZ)
            .await
            .expect("get")
            .draft
            .is_some()
    );
}

#[tokio::test]
async fn clear_progress_removes_attempts_and_drafts() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services, "甲").await;
    services
        .quizzes
        .submit(
            &ctx,
            &submit_req(QUIZ, "attempt-1", answers_with_score(&services, QUIZ, 10)),
        )
        .await
        .expect("提交应成功");
    services
        .quizzes
        .save_draft(&ctx, QUIZ, &answers_with_score(&services, QUIZ, 1))
        .await
        .expect("写草稿");

    let boot_ctx = clear_progress(&services, &ctx, "test")
        .await
        .expect("清空进度");
    let fresh = ctx_of(&services, &ctx.user_id);
    assert_eq!(boot_ctx.session_id, fresh.session_id);
    assert_eq!(history_len(&services, &fresh, QUIZ).await, 0);
    assert_eq!(
        services.quizzes.get(&fresh, QUIZ).await.expect("get").draft,
        None
    );
    let path = services.learning.path(&fresh).await.expect("path");
    let quiz = &path
        .units
        .iter()
        .find(|u| u.unit_id == "intro-c")
        .expect("单元")
        .quiz;
    assert_eq!(quiz.status, QuizStatus::NotPassed);
    assert_eq!((quiz.last_score, quiz.best_score), (None, None));
}

// ------------------------------------------------------------ 关闭闸门

#[tokio::test]
async fn writes_are_rejected_after_shutdown_begins() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services, "甲").await;
    begin_shutdown(&services).await;
    for err in [
        services
            .quizzes
            .submit(&ctx, &submit_req(QUIZ, "attempt-1", Answers::new()))
            .await
            .expect_err("关闸后提交应被拒绝"),
        services
            .quizzes
            .save_draft(&ctx, QUIZ, &Answers::new())
            .await
            .expect_err("关闸后写草稿应被拒绝"),
    ] {
        assert_eq!(err.code, OperationErrorCode::InternalError);
        assert_eq!(err.detail["reason"], "shutting-down");
    }
    // 只读命令照常可用。
    assert!(services.quizzes.get(&ctx, QUIZ).await.is_ok());
    assert_eq!(history_len(&services, &ctx, QUIZ).await, 0);

    abort_shutdown(&services);
    services
        .quizzes
        .submit(&ctx, &submit_req(QUIZ, "attempt-1", Answers::new()))
        .await
        .expect("重新放行后应可提交");
}

// ------------------------------------------------------------ LRN-013：学习路径成绩源

#[tokio::test]
async fn learning_path_marks_quiz_passed_from_attempts() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services, "甲").await;

    let quiz = |path: &application::LearningPath| {
        path.units
            .iter()
            .find(|u| u.unit_id == "intro-c")
            .expect("大单元")
            .quiz
            .clone()
    };
    let before = quiz(&services.learning.path(&ctx).await.expect("path"));
    assert_eq!(before.status, QuizStatus::NotPassed);
    assert_eq!((before.last_score, before.best_score), (None, None));

    // 通过一次：PASSED，最近 = 最佳 = 70。
    services
        .quizzes
        .submit(
            &ctx,
            &submit_req(QUIZ, "a-1", answers_with_score(&services, QUIZ, 7)),
        )
        .await
        .expect("提交应成功");
    let after_pass = quiz(&services.learning.path(&ctx).await.expect("path"));
    assert_eq!(after_pass.status, QuizStatus::Passed);
    assert_eq!(
        (after_pass.last_score, after_pass.best_score),
        (Some(70), Some(70))
    );

    // 再考一次没过：通过状态保留（任一版本通过即真），最近成绩更新为 50，最佳仍是 70。
    services
        .quizzes
        .submit(
            &ctx,
            &submit_req(QUIZ, "a-2", answers_with_score(&services, QUIZ, 5)),
        )
        .await
        .expect("提交应成功");
    let after_fail = quiz(&services.learning.path(&ctx).await.expect("path"));
    assert_eq!(after_fail.status, QuizStatus::Passed);
    assert_eq!(
        (after_fail.last_score, after_fail.best_score),
        (Some(50), Some(70))
    );

    // 另一个用户看不到这份成绩。
    let other = create_user(&services, "乙").await;
    let other_quiz = quiz(&services.learning.path(&other).await.expect("path"));
    assert_eq!(other_quiz.status, QuizStatus::NotPassed);
    assert_eq!(other_quiz.best_score, None);
}

#[tokio::test]
async fn learning_path_best_score_only_within_current_version() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services, "甲").await;
    let quiz = |path: &application::LearningPath| {
        path.units
            .iter()
            .find(|u| u.unit_id == "intro-c")
            .expect("大单元")
            .quiz
            .clone()
    };

    // 旧版本 90 分通过：通过状态与最近成绩跨版本有效，最佳成绩在当前版本内还没有。
    seed_attempt(&services, &ctx.user_id, QUIZ, "old", "0.0.1", 90, true).await;
    let old = quiz(&services.learning.path(&ctx).await.expect("path"));
    assert_eq!(old.status, QuizStatus::Passed);
    assert_eq!((old.last_score, old.best_score), (Some(90), None));

    // 当前版本 60 分：最佳只看当前版本 → 60，不被旧版本的 90 盖过。
    services
        .quizzes
        .submit(
            &ctx,
            &submit_req(QUIZ, "now", answers_with_score(&services, QUIZ, 6)),
        )
        .await
        .expect("提交应成功");
    let now = quiz(&services.learning.path(&ctx).await.expect("path"));
    assert_eq!(now.status, QuizStatus::Passed);
    assert_eq!((now.last_score, now.best_score), (Some(60), Some(60)));
}

#[tokio::test]
async fn result_json_corruption_is_a_storage_failure_not_a_score() {
    let temp = tempfile::tempdir().expect("临时目录");
    let services = boot(temp.path()).await;
    let ctx = create_user(&services, "甲").await;
    services
        .storage
        .insert_quiz_attempt(&NewQuizAttempt {
            user_id: ctx.user_id.clone(),
            attempt_id: "broken".to_string(),
            client_attempt_id: "broken".to_string(),
            quiz_id: QUIZ.to_string(),
            content_version: services.content.content_version().to_string(),
            score: 50,
            total_score: 100,
            passed: false,
            answer_digest: "d".to_string(),
            result_json: "{\"score\": 60, \"totalScore\": 100, \"passingScore\": 60, \"passed\": true, \"questions\": []}".to_string(),
        })
        .await
        .expect("写入成绩");

    // 快照与成绩行不一致：按成绩读取失败处理，不把被改写的分数当成结果。
    let err = services
        .quizzes
        .result(&ctx, "broken")
        .await
        .expect_err("损坏的快照应报错");
    assert_eq!(err.code, OperationErrorCode::QuizStorageFailed);
    assert_eq!(err.detail["reason"], "result-mismatch");
    // 历史摘要只读行字段，仍可用。
    assert_eq!(history_len(&services, &ctx, QUIZ).await, 1);
}
