//! 测验成绩 / 草稿 / 清空进度事务的集成测试（真实 `SQLite` 文件 + 临时目录；SRS QUIZ-007～011、DAT-003/004）。

use std::path::Path;

use judge_core::{JudgeMode, TaskStatus};
use storage::{
    ClearProgressReport, Completion, InsertAttempt, NewQuizAttempt, NewSubmission,
    NewTutorialProgress, OpenOptions, Storage, StorageError, USER_SETTING_FONT_SIZE,
};

async fn open(dir: &Path) -> Storage {
    Storage::open(&OpenOptions {
        root: dir.to_path_buf(),
    })
    .await
    .expect("打开存储")
}

async fn create_user(storage: &Storage, name: &str) -> String {
    storage.create_user(name).await.expect("建档").user_id
}

/// `key` 同时决定 `attempt_id` 与 `client_attempt_id`；两者都是全局唯一（真实流程里 `attempt_id` 由后端生成）。
/// 需要「新的 `attempt_id` + 旧的 `client_attempt_id`」时用结构体更新语法覆盖。
#[allow(clippy::too_many_arguments)]
fn attempt(
    user_id: &str,
    key: &str,
    quiz_id: &str,
    score: u32,
    passed: bool,
    version: &str,
    digest: &str,
) -> NewQuizAttempt {
    NewQuizAttempt {
        user_id: user_id.to_string(),
        attempt_id: format!("attempt-{key}"),
        client_attempt_id: format!("client-{key}"),
        quiz_id: quiz_id.to_string(),
        content_version: version.to_string(),
        score,
        total_score: 100,
        passed,
        answer_digest: digest.to_string(),
        result_json: format!(r#"{{"score":{score}}}"#),
    }
}

async fn count(storage: &Storage, table: &str, user_id: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(&format!("SELECT COUNT(*) FROM {table} WHERE user_id = ?"))
        .bind(user_id)
        .fetch_one(storage.pool())
        .await
        .expect("计数")
}

#[tokio::test]
async fn insert_is_idempotent_on_client_attempt_id() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage, "甲").await;

    let first = storage
        .insert_quiz_attempt(&attempt(
            &user_id,
            "1",
            "intro-c-quiz",
            80,
            true,
            "v1",
            r#"{"q1":["B"]}"#,
        ))
        .await
        .expect("首次插入");
    assert!(matches!(first, InsertAttempt::Inserted(_)));

    // 后端为重试生成了新的 attempt_id，但前端重试复用同一个 client_attempt_id。
    let replay = NewQuizAttempt {
        client_attempt_id: "client-1".to_string(),
        ..attempt(
            &user_id,
            "2",
            "intro-c-quiz",
            80,
            true,
            "v1",
            r#"{"q1":["B"]}"#,
        )
    };
    let again = storage.insert_quiz_attempt(&replay).await.expect("重放");
    // 同 (user, client_attempt_id) 再插：不报错、不覆盖，带回已有行。
    let InsertAttempt::Duplicate(existing) = again else {
        panic!("期望 Duplicate");
    };
    assert_eq!(existing.attempt_id, "attempt-1");
    assert_eq!(existing.client_attempt_id, "client-1");
    assert_eq!(existing.answer_digest, r#"{"q1":["B"]}"#);
    assert_eq!(count(&storage, "quiz_attempts", &user_id).await, 1);
}

#[tokio::test]
async fn same_key_different_digest_returns_existing_row_for_caller_to_decide() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage, "甲").await;

    storage
        .insert_quiz_attempt(&attempt(
            &user_id,
            "1",
            "intro-c-quiz",
            80,
            true,
            "v1",
            r#"{"q1":["B"]}"#,
        ))
        .await
        .expect("首次插入");
    let conflicting = NewQuizAttempt {
        client_attempt_id: "client-1".to_string(),
        ..attempt(
            &user_id,
            "2",
            "intro-c-quiz",
            0,
            false,
            "v1",
            r#"{"q1":["A"]}"#,
        )
    };
    let InsertAttempt::Duplicate(existing) = storage
        .insert_quiz_attempt(&conflicting)
        .await
        .expect("同键不同答案")
    else {
        panic!("期望 Duplicate");
    };
    // 存储层只负责带回已有行：应用层据此判 QUIZ_ATTEMPT_CONFLICT，已有行不被覆盖。
    assert_eq!(existing.answer_digest, r#"{"q1":["B"]}"#);
    assert_eq!(existing.score, 80);
    assert_eq!(count(&storage, "quiz_attempts", &user_id).await, 1);
}

#[tokio::test]
async fn history_is_newest_first_and_spans_versions() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage, "甲").await;

    for (key, (quiz, version)) in [
        ("1", ("intro-c-quiz", "v1")),
        ("2", ("intro-c-quiz", "v2")),
        ("3", ("other-quiz", "v2")),
    ] {
        storage
            .insert_quiz_attempt(&attempt(&user_id, key, quiz, 50, false, version, "{}"))
            .await
            .expect("插入");
    }

    let rows = storage
        .quiz_attempt_rows(&user_id, "intro-c-quiz")
        .await
        .expect("历史");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].attempt_id, "attempt-2");
    assert_eq!(rows[0].content_version, "v2");
    assert_eq!(rows[1].attempt_id, "attempt-1");

    assert!(
        storage
            .quiz_attempt(&user_id, "nope")
            .await
            .expect("查单条")
            .is_none()
    );
}

#[tokio::test]
async fn outcome_rows_are_per_user_and_best_only_in_current_version() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let alice = create_user(&storage, "甲").await;
    let bob = create_user(&storage, "乙").await;

    storage
        .insert_quiz_attempt(&attempt(
            &alice,
            "a1",
            "intro-c-quiz",
            40,
            false,
            "v1",
            "{}",
        ))
        .await
        .expect("插入");
    storage
        .insert_quiz_attempt(&attempt(&alice, "a2", "intro-c-quiz", 80, true, "v1", "{}"))
        .await
        .expect("插入");
    storage
        .insert_quiz_attempt(&attempt(
            &alice,
            "a3",
            "intro-c-quiz",
            60,
            false,
            "v2",
            "{}",
        ))
        .await
        .expect("插入");
    storage
        .insert_quiz_attempt(&attempt(&bob, "b1", "intro-c-quiz", 100, true, "v2", "{}"))
        .await
        .expect("插入");

    let alice_v2 = storage
        .quiz_outcome_rows(&alice, "v2")
        .await
        .expect("成绩事实");
    assert_eq!(alice_v2.len(), 1);
    assert!(alice_v2[0].ever_passed, "任一版本通过即为通过");
    assert_eq!(alice_v2[0].last_score, 60);
    assert_eq!(alice_v2[0].best_score_current, Some(60));

    let alice_v1 = storage
        .quiz_outcome_rows(&alice, "v1")
        .await
        .expect("成绩事实");
    assert_eq!(alice_v1[0].best_score_current, Some(80));
    assert_eq!(alice_v1[0].last_score, 60);

    let bob_rows = storage
        .quiz_outcome_rows(&bob, "v2")
        .await
        .expect("成绩事实");
    assert_eq!(bob_rows.len(), 1);
    assert_eq!(bob_rows[0].best_score_current, Some(100));
}

#[tokio::test]
async fn draft_upsert_replaces_answers_and_is_per_user() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let alice = create_user(&storage, "甲").await;
    let bob = create_user(&storage, "乙").await;

    storage
        .upsert_quiz_draft(&alice, "intro-c-quiz", r#"{"q1":["B"]}"#, "v1")
        .await
        .expect("写草稿");
    let row = storage
        .upsert_quiz_draft(&alice, "intro-c-quiz", r#"{"q1":["A"]}"#, "v1")
        .await
        .expect("覆盖草稿");
    assert_eq!(row.answers_json, r#"{"q1":["A"]}"#);

    let alice_draft = storage
        .quiz_draft(&alice, "intro-c-quiz")
        .await
        .expect("读草稿")
        .expect("应有草稿");
    assert_eq!(alice_draft.answers_json, r#"{"q1":["A"]}"#);
    assert_eq!(alice_draft.content_version, "v1");
    assert!(
        storage
            .quiz_draft(&bob, "intro-c-quiz")
            .await
            .expect("读草稿")
            .is_none()
    );
    assert!(
        storage
            .quiz_draft(&alice, "other-quiz")
            .await
            .expect("读草稿")
            .is_none()
    );
}

#[tokio::test]
async fn insert_consumes_draft_only_when_inserted() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage, "甲").await;

    storage
        .upsert_quiz_draft(&user_id, "intro-c-quiz", r#"{"q1":["B"]}"#, "v1")
        .await
        .expect("写草稿");
    storage
        .insert_quiz_attempt(&attempt(
            &user_id,
            "1",
            "intro-c-quiz",
            80,
            true,
            "v1",
            "{}",
        ))
        .await
        .expect("插入");
    assert!(
        storage
            .quiz_draft(&user_id, "intro-c-quiz")
            .await
            .expect("读草稿")
            .is_none()
    );

    // 幂等重放不再碰草稿：提交后重新开始的作答不会被一次迟到的重试清掉。
    storage
        .upsert_quiz_draft(&user_id, "intro-c-quiz", r#"{"q2":["A"]}"#, "v1")
        .await
        .expect("写新草稿");
    let replay = NewQuizAttempt {
        client_attempt_id: "client-1".to_string(),
        ..attempt(&user_id, "2", "intro-c-quiz", 80, true, "v1", "{}")
    };
    storage.insert_quiz_attempt(&replay).await.expect("重放");
    assert!(
        storage
            .quiz_draft(&user_id, "intro-c-quiz")
            .await
            .expect("读草稿")
            .is_some()
    );
}

#[tokio::test]
async fn insert_violating_constraints_leaves_table_empty() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage, "甲").await;

    let over_total = storage
        .insert_quiz_attempt(&attempt(
            &user_id,
            "1",
            "intro-c-quiz",
            150,
            true,
            "v1",
            "{}",
        ))
        .await;
    assert!(over_total.is_err(), "分数超过总分应被拒绝");

    let long_key = NewQuizAttempt {
        client_attempt_id: "x".repeat(65),
        ..attempt(&user_id, "2", "intro-c-quiz", 50, false, "v1", "{}")
    };
    assert!(
        storage.insert_quiz_attempt(&long_key).await.is_err(),
        "幂等键超长应被拒绝"
    );

    let empty_key = NewQuizAttempt {
        client_attempt_id: String::new(),
        ..attempt(&user_id, "3", "intro-c-quiz", 50, false, "v1", "{}")
    };
    assert!(
        storage.insert_quiz_attempt(&empty_key).await.is_err(),
        "幂等键为空应被拒绝"
    );

    assert_eq!(count(&storage, "quiz_attempts", &user_id).await, 0);
}

/// 为清空进度测试准备：一题已保存且 AC 过、一条摘要、一篇已读教程、一次成绩、一份草稿、一个字号设置。
/// 成绩的键用 `user_id` 保证全局唯一。
async fn seed_progress(storage: &Storage, user_id: &str) {
    storage
        .save_code(
            user_id,
            "hello-sum",
            "int main(void) { return 0; }\n",
            1,
            1,
            "v1",
        )
        .await
        .expect("保存代码");
    storage
        .record_submission(
            user_id,
            &NewSubmission {
                task_id: format!("task-{user_id}"),
                problem_id: "hello-sum".to_string(),
                content_version: "v1".to_string(),
                mode: JudgeMode::Submit,
                status: TaskStatus::Ac,
                failed_case_number: None,
                limit_event_at_ms: None,
                duration_ms: 12,
            },
            Some(&Completion {
                completed_at: "2026-12-01T00:00:00Z".to_string(),
                content_version: "v1".to_string(),
            }),
        )
        .await
        .expect("写摘要");
    storage
        .upsert_tutorial_progress(
            user_id,
            &NewTutorialProgress {
                tutorial_id: "intro-a-read".to_string(),
                lesson_id: "lesson-1".to_string(),
                read_state: true,
                last_anchor: None,
            },
        )
        .await
        .expect("写教程进度");
    storage
        .insert_quiz_attempt(&attempt(
            user_id,
            user_id,
            "intro-c-quiz",
            80,
            true,
            "v1",
            "{}",
        ))
        .await
        .expect("写成绩");
    storage
        .upsert_quiz_draft(user_id, "other-quiz", "{}", "v1")
        .await
        .expect("写草稿");
    storage
        .set_user_setting(user_id, USER_SETTING_FONT_SIZE, "18")
        .await
        .expect("写设置");
}

#[tokio::test]
async fn clear_progress_bumps_versions_keeps_code_and_settings_and_removes_rest() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage, "甲").await;
    seed_progress(&storage, &user_id).await;

    let report = storage
        .clear_user_progress(&user_id)
        .await
        .expect("清空进度");
    assert_eq!(
        report,
        ClearProgressReport {
            problems_reset: 1,
            summaries_removed: 1,
            tutorials_removed: 1,
            attempts_removed: 1,
            drafts_removed: 1,
        }
    );

    // 行还在，代码文件还在；去重基准只增不减；完成事实清空。
    let stored = storage
        .load_code(&user_id, "hello-sum")
        .await
        .expect("读代码")
        .expect("行与文件应保留");
    assert_eq!(stored.row.generation, 2);
    assert_eq!(stored.row.revision, 2);
    assert_eq!(stored.source, "int main(void) { return 0; }\n");
    let progress = storage.progress_rows(&user_id).await.expect("进度行");
    assert_eq!(progress[0].completed_at, None);
    assert_eq!(progress[0].completed_content_version, None);
    assert_eq!(progress[0].last_task_id, None);

    assert_eq!(
        storage
            .list_submissions(&user_id, "hello-sum")
            .await
            .expect("摘要")
            .len(),
        0
    );
    assert_eq!(
        storage
            .tutorial_progress_rows(&user_id)
            .await
            .expect("教程进度")
            .len(),
        0
    );
    assert_eq!(count(&storage, "quiz_attempts", &user_id).await, 0);
    assert_eq!(count(&storage, "quiz_drafts", &user_id).await, 0);
    assert_eq!(
        storage
            .get_user_setting(&user_id, USER_SETTING_FONT_SIZE)
            .await
            .expect("设置"),
        Some("18".to_string()),
        "每用户设置不属于学习进度，不清空"
    );
}

#[tokio::test]
async fn clear_progress_keeps_dedup_baseline() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage, "甲").await;
    storage
        .save_code(
            &user_id,
            "hello-sum",
            "int main(void) { return 0; }\n",
            1,
            1,
            "v1",
        )
        .await
        .expect("保存代码");
    storage
        .clear_user_progress(&user_id)
        .await
        .expect("清空进度");

    // 清空前已排队的保存（旧 generation）必须被拒，不能把清空后的代码覆盖回去（DAT-003）。
    let stale = storage
        .save_code(&user_id, "hello-sum", "// stale\n", 1, 2, "v1")
        .await
        .expect_err("旧 generation 应被拒");
    assert!(matches!(stale, StorageError::StaleGeneration { .. }));

    let stale_revision = storage
        .save_code(&user_id, "hello-sum", "// stale\n", 2, 2, "v1")
        .await
        .expect_err("不大于当前 revision 应被拒");
    assert!(matches!(stale_revision, StorageError::StaleRevision { .. }));

    let fresh = storage
        .save_code(&user_id, "hello-sum", "// fresh\n", 2, 3, "v1")
        .await
        .expect("清空后的新保存应成功");
    assert_eq!((fresh.generation, fresh.revision), (2, 3));
}

#[tokio::test]
async fn clear_progress_does_not_touch_other_users() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let alice = create_user(&storage, "甲").await;
    let bob = create_user(&storage, "乙").await;
    seed_progress(&storage, &alice).await;
    seed_progress(&storage, &bob).await;

    storage.clear_user_progress(&alice).await.expect("清空甲");

    let bob_code = storage
        .load_code(&bob, "hello-sum")
        .await
        .expect("读代码")
        .expect("乙的代码");
    assert_eq!(bob_code.row.generation, 1);
    assert_eq!(
        storage.progress_rows(&bob).await.expect("乙的进度")[0]
            .completed_at
            .as_deref(),
        Some("2026-12-01T00:00:00Z")
    );
    assert_eq!(
        storage
            .list_submissions(&bob, "hello-sum")
            .await
            .expect("乙的摘要")
            .len(),
        1
    );
    assert_eq!(
        storage
            .tutorial_progress_rows(&bob)
            .await
            .expect("乙的教程进度")
            .len(),
        1
    );
    assert_eq!(count(&storage, "quiz_attempts", &bob).await, 1);
    assert_eq!(count(&storage, "quiz_drafts", &bob).await, 1);
}

/// schema 层断言：外键 `ON DELETE CASCADE` 是 `delete_user` 逐表删除的兜底（应用路径见下方 `delete_user_*`）。
#[tokio::test]
async fn attempts_and_drafts_cascade_on_user_delete() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage, "甲").await;
    storage
        .insert_quiz_attempt(&attempt(
            &user_id,
            "1",
            "intro-c-quiz",
            80,
            true,
            "v1",
            "{}",
        ))
        .await
        .expect("写成绩");
    storage
        .upsert_quiz_draft(&user_id, "intro-c-quiz", "{}", "v1")
        .await
        .expect("写草稿");

    sqlx::query("DELETE FROM users WHERE user_id = ?")
        .bind(&user_id)
        .execute(storage.pool())
        .await
        .expect("删用户");
    assert_eq!(count(&storage, "quiz_attempts", &user_id).await, 0);
    assert_eq!(count(&storage, "quiz_drafts", &user_id).await, 0);
}

// ---------------------------------------------------------------- 重命名 / 删除档案（USR-006，阶段 2(a)）

#[tokio::test]
async fn rename_user_updates_name_keeps_id_created_at_and_order() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let alice = create_user(&storage, "甲").await;
    let bob = create_user(&storage, "乙").await;
    let before = storage
        .get_user(&alice)
        .await
        .expect("查用户")
        .expect("存在");

    let renamed = storage
        .rename_user(&alice, "  甲二  ")
        .await
        .expect("重命名")
        .expect("应返回更新后的行");
    // 存储层不做 trim（校验与规范化在应用层），只负责改 display_name / updated_at。
    assert_eq!(renamed.user_id, alice);
    assert_eq!(renamed.display_name, "  甲二  ");
    assert_eq!(
        renamed.created_at, before.created_at,
        "created_at 不变，列表顺序不变"
    );
    assert_eq!(
        storage
            .get_user(&alice)
            .await
            .expect("查用户")
            .expect("存在")
            .display_name,
        "  甲二  "
    );
    // 显示名称可重复；其它档案不受影响。
    storage
        .rename_user(&bob, "  甲二  ")
        .await
        .expect("重名允许")
        .expect("存在");
    let names: Vec<String> = storage
        .list_users()
        .await
        .expect("列表")
        .into_iter()
        .map(|u| u.display_name)
        .collect();
    assert_eq!(names, vec!["  甲二  ", "  甲二  "]);

    // 不存在的用户 → None，不报错。
    assert!(
        storage
            .rename_user("no-such-user", "x")
            .await
            .expect("不应报错")
            .is_none()
    );
}

#[tokio::test]
async fn delete_user_removes_everything_and_cleans_dirs() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let victim = create_user(&storage, "待删").await;
    let keeper = create_user(&storage, "保留").await;
    seed_progress(&storage, &victim).await;
    seed_progress(&storage, &keeper).await;
    let code_path = storage.code_path(&victim, "hello-sum");
    assert!(code_path.is_file(), "删前代码文件应存在");
    let tmp_dir = storage.tmp_root(&victim);
    std::fs::create_dir_all(&tmp_dir).expect("建 tmp 目录");

    let report = storage.delete_user(&victim).await.expect("删除档案");
    assert_eq!(
        report,
        storage::DeleteUserReport {
            progress_removed: 1,
            summaries_removed: 1,
            tutorials_removed: 1,
            settings_removed: 1,
            attempts_removed: 1,
            drafts_removed: 1,
            code_dir_removed: true,
            tmp_dir_removed: true,
        }
    );

    // 用户行、全部用户表、代码目录、tmp 目录都没了。
    assert!(storage.get_user(&victim).await.expect("查用户").is_none());
    assert!(
        storage
            .progress_rows(&victim)
            .await
            .expect("进度行")
            .is_empty()
    );
    assert!(
        !storage.user_root(&victim).exists(),
        "users/<uid>/ 应整目录移除"
    );
    assert!(!tmp_dir.exists(), "tmp/<uid>/ 应移除");
    assert_eq!(storage.list_users().await.expect("列表").len(), 1);

    // 另一个档案原样不动。
    let kept = storage
        .load_code(&keeper, "hello-sum")
        .await
        .expect("读代码")
        .expect("保留");
    assert_eq!(kept.source, "int main(void) { return 0; }\n");
    assert_eq!(count(&storage, "quiz_attempts", &keeper).await, 1);
    assert!(storage.code_path(&keeper, "hello-sum").is_file());
}

#[tokio::test]
async fn delete_user_without_dirs_reports_true() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage, "无目录").await;
    let report = storage.delete_user(&user_id).await.expect("删除档案");
    // 从未保存过代码：目录本来就不存在，也算已清理。
    assert!(report.code_dir_removed);
    assert!(report.tmp_dir_removed);
    assert_eq!(report.progress_removed, 0);
}
