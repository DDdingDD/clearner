//! storage 集成测试：真实 `SQLite` 文件 + 临时目录，覆盖迁移、`PRAGMA`、原子保存、三条崩溃规则、
//! 判题摘要与模板恢复。

use std::path::{Path, PathBuf};

use judge_core::{JudgeMode, TaskStatus};
use storage::{
    CODE_FILE_NAME, Completion, NewSubmission, NewTutorialProgress, OpenOptions, ProblemTemplates,
    RecoveryReport, SUBMISSIONS_KEEP, Storage, StorageError, USER_SETTING_FONT_SIZE,
};

/// 两个内置题的模板源，用于恢复流程。
struct Templates;

impl ProblemTemplates for Templates {
    fn template(&self, problem_id: &str) -> Option<String> {
        (problem_id == "hello-sum")
            .then(|| "// template\nint main(void) { return 0; }\n".to_string())
    }

    fn content_version(&self, problem_id: &str) -> Option<String> {
        (problem_id == "hello-sum").then(|| "2026.12".to_string())
    }
}

async fn open(dir: &Path) -> Storage {
    Storage::open(&OpenOptions {
        root: dir.to_path_buf(),
    })
    .await
    .expect("打开存储")
}

async fn create_user(storage: &Storage) -> String {
    storage.create_user("测试用户").await.expect("建档").user_id
}

fn list_dir(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("读目录")
        .map(|entry| {
            entry
                .expect("目录项")
                .file_name()
                .to_string_lossy()
                .to_string()
        })
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn open_applies_migrations_and_pragmas() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;

    assert!(dir.path().join("clearner.db").is_file());
    assert_eq!(storage.journal_mode().await.expect("journal_mode"), "wal");
    assert!(storage.foreign_keys_enabled().await.expect("foreign_keys"));
    assert_eq!(storage.applied_migration_count().await.expect("迁移数"), 4);

    // 重开不应重复迁移，也不应丢数据。
    let user_id = create_user(&storage).await;
    drop(storage);
    let reopened = open(dir.path()).await;
    assert_eq!(reopened.applied_migration_count().await.expect("迁移数"), 4);
    assert_eq!(
        reopened
            .get_user(&user_id)
            .await
            .expect("查用户")
            .map(|u| u.display_name),
        Some("测试用户".to_string())
    );
}

#[tokio::test]
async fn corrupt_database_is_reported_and_left_untouched() {
    let dir = tempfile::tempdir().expect("临时目录");
    let db = dir.path().join("clearner.db");
    let garbage = b"this is definitely not a sqlite database";
    std::fs::write(&db, garbage).expect("写假库");

    let result = Storage::open(&OpenOptions {
        root: dir.path().to_path_buf(),
    })
    .await;

    match result.expect_err("应失败") {
        StorageError::Corrupt(_) => {}
        other => panic!("期望 Corrupt，得到 {other:?}"),
    }
    // 迁移/校验失败绝不删库重建（架构 §12.2）。
    assert_eq!(std::fs::read(&db).expect("库仍在"), garbage);
}

#[tokio::test]
async fn save_advances_revision_and_leaves_no_tmp_files() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage).await;

    let first = storage
        .save_code(
            &user_id,
            "hello-sum",
            "int main(void) { return 0; }\n",
            1,
            1,
            "2026.12",
        )
        .await
        .expect("首次保存");
    assert_eq!((first.generation, first.revision), (1, 1));
    assert_eq!(
        first.code_path,
        storage.code_path(&user_id, "hello-sum").to_string_lossy()
    );

    let second = storage
        .save_code(
            &user_id,
            "hello-sum",
            "int main(void) { return 1; }\n",
            1,
            2,
            "2026.12",
        )
        .await
        .expect("第二次保存");
    assert_eq!((second.generation, second.revision), (1, 2));

    let path = storage.code_path(&user_id, "hello-sum");
    assert_eq!(
        std::fs::read_to_string(&path).expect("读 main.c"),
        "int main(void) { return 1; }\n"
    );
    assert_eq!(
        list_dir(path.parent().expect("父目录")),
        vec![CODE_FILE_NAME.to_string()]
    );

    let loaded = storage
        .load_code(&user_id, "hello-sum")
        .await
        .expect("加载")
        .expect("有代码");
    assert_eq!(loaded.row.revision, 2);
    assert_eq!(loaded.source, "int main(void) { return 1; }\n");

    // 未保存过的题返回 None。
    assert!(
        storage
            .load_code(&user_id, "other")
            .await
            .expect("加载")
            .is_none()
    );
}

#[tokio::test]
async fn stale_writes_are_rejected_before_touching_the_file() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage).await;
    storage
        .save_code(&user_id, "hello-sum", "v1\n", 1, 1, "2026.12")
        .await
        .expect("rev1");
    storage
        .save_code(&user_id, "hello-sum", "v2\n", 1, 2, "2026.12")
        .await
        .expect("rev2");

    // 旧 revision 重放：拒绝，文件不变。
    let stale = storage
        .save_code(&user_id, "hello-sum", "stale\n", 1, 2, "2026.12")
        .await
        .expect_err("应拒绝");
    assert!(
        matches!(
            stale,
            StorageError::StaleRevision {
                current: 2,
                requested: 2
            }
        ),
        "得到 {stale:?}"
    );
    assert_eq!(
        std::fs::read_to_string(storage.code_path(&user_id, "hello-sum")).expect("读 main.c"),
        "v2\n"
    );

    // generation 不匹配：拒绝。
    let wrong_generation = storage
        .save_code(&user_id, "hello-sum", "gen2\n", 2, 3, "2026.12")
        .await
        .expect_err("应拒绝");
    assert!(
        matches!(
            wrong_generation,
            StorageError::StaleGeneration {
                current: 1,
                requested: 2
            }
        ),
        "得到 {wrong_generation:?}"
    );

    // 无行时的首次保存只接受 generation=1。
    let first_with_gen2 = storage
        .save_code(&user_id, "fresh", "x\n", 2, 1, "2026.12")
        .await
        .expect_err("应拒绝");
    assert!(
        matches!(
            first_with_gen2,
            StorageError::StaleGeneration {
                current: 1,
                requested: 2
            }
        ),
        "得到 {first_with_gen2:?}"
    );
    assert!(!storage.code_path(&user_id, "fresh").exists());

    // 行里的 revision 仍是 2。
    let row = storage
        .load_code_row(&user_id, "hello-sum")
        .await
        .expect("查行")
        .expect("有行");
    assert_eq!(row.revision, 2);
}

#[tokio::test]
async fn recovery_rule_1_rebuilds_missing_file_from_template() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage).await;
    storage
        .save_code(&user_id, "hello-sum", "mine\n", 1, 7, "2026.12")
        .await
        .expect("rev7");
    std::fs::remove_file(storage.code_path(&user_id, "hello-sum")).expect("删 main.c");

    let report = storage.recover_code_dirs(&Templates).await.expect("恢复");
    assert_eq!(
        report.rebuilt_from_template,
        vec![format!("{user_id}/hello-sum")]
    );
    assert_eq!(report.warnings.len(), 1, "数据丢失必须留告警");
    assert_eq!(
        std::fs::read_to_string(storage.code_path(&user_id, "hello-sum")).expect("读 main.c"),
        "// template\nint main(void) { return 0; }\n"
    );
    let row = storage
        .load_code_row(&user_id, "hello-sum")
        .await
        .expect("查行")
        .expect("有行");
    assert_eq!((row.generation, row.revision), (1, 7), "重建不改变 gen/rev");

    // 再次恢复应是无操作。
    let again = storage.recover_code_dirs(&Templates).await.expect("恢复");
    assert_eq!(again, RecoveryReport::default());
}

#[tokio::test]
async fn recovery_rule_2_adopts_orphan_file() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage).await;

    let orphan = storage.code_path(&user_id, "hello-sum");
    std::fs::create_dir_all(orphan.parent().expect("父目录")).expect("建目录");
    std::fs::write(&orphan, "orphan\n").expect("写孤儿文件");
    // 未知题目的孤儿文件也应被认领，只是 content_version 为 unknown。
    let unknown = storage.code_path(&user_id, "legacy-problem");
    std::fs::create_dir_all(unknown.parent().expect("父目录")).expect("建目录");
    std::fs::write(&unknown, "legacy\n").expect("写孤儿文件");

    let report = storage.recover_code_dirs(&Templates).await.expect("恢复");
    assert_eq!(report.adopted_orphan_files.len(), 2);
    assert!(report.warnings.iter().any(|w| w.contains("legacy-problem")));

    let row = storage
        .load_code_row(&user_id, "hello-sum")
        .await
        .expect("查行")
        .expect("有行");
    assert_eq!(
        (row.generation, row.revision, row.content_version.as_str()),
        (1, 1, "2026.12")
    );
    assert_eq!(
        std::fs::read_to_string(&orphan).expect("文件不变"),
        "orphan\n"
    );
    let legacy = storage
        .load_code_row(&user_id, "legacy-problem")
        .await
        .expect("查行")
        .expect("有行");
    assert_eq!(legacy.content_version, "unknown");
}

#[tokio::test]
async fn recovery_rule_3_removes_leftover_tmp_files() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage).await;
    let path = storage.code_path(&user_id, "hello-sum");
    std::fs::create_dir_all(path.parent().expect("父目录")).expect("建目录");
    std::fs::write(&path, "v2\n").expect("写 main.c");
    std::fs::write(path.with_file_name("main.c.2.tmp"), "partial").expect("写残留 tmp");
    std::fs::write(path.with_file_name("main.c.recovery.tmp"), "partial").expect("写残留 tmp");

    let report = storage.recover_code_dirs(&Templates).await.expect("恢复");
    assert_eq!(report.removed_tmp_files, 2);
    assert_eq!(list_dir(path.parent().expect("父目录")), vec!["main.c"]);
    assert_eq!(
        std::fs::read_to_string(&path).expect("main.c 不受影响"),
        "v2\n"
    );
}

#[tokio::test]
async fn orphan_user_directory_is_reported_but_untouched() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let orphan_code = dir
        .path()
        .join("users")
        .join("ghost")
        .join("code")
        .join("hello-sum");
    std::fs::create_dir_all(&orphan_code).expect("建目录");
    std::fs::write(orphan_code.join(CODE_FILE_NAME), "ghost\n").expect("写文件");

    let report = storage.recover_code_dirs(&Templates).await.expect("恢复");
    assert!(report.warnings.iter().any(|w| w.contains("ghost")));
    assert_eq!(
        std::fs::read_to_string(orphan_code.join(CODE_FILE_NAME)).expect("文件仍在"),
        "ghost\n"
    );
    assert!(report.adopted_orphan_files.is_empty());
}

#[tokio::test]
async fn settings_round_trip() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;

    assert_eq!(storage.current_user_id().await.expect("读"), None);
    let user_id = create_user(&storage).await;
    storage
        .set_current_user(&user_id)
        .await
        .expect("设当前用户");
    assert_eq!(
        storage.current_user_id().await.expect("读"),
        Some(user_id.clone())
    );

    assert_eq!(storage.take_shutdown_marker().await.expect("读标记"), None);
    storage.set_shutdown_marker(false).await.expect("写标记");
    assert_eq!(
        storage.take_shutdown_marker().await.expect("读标记"),
        Some(false)
    );
    assert_eq!(storage.take_shutdown_marker().await.expect("已清除"), None);
    storage.set_shutdown_marker(true).await.expect("写标记");
    assert_eq!(
        storage.take_shutdown_marker().await.expect("读标记"),
        Some(true)
    );
}

/// 工具链完整性校验缓存（INS-003）：应用级键、JSON 文本原样存取、重开仍在；不需要迁移。
#[tokio::test]
async fn toolchain_integrity_round_trip() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    assert_eq!(storage.toolchain_integrity().await.expect("读"), None);

    let record = r#"{"fingerprint":"bb30","lockSha256":"8f73","appVersion":"0.1.0","verifiedAt":"2026-12-30T00:00:00Z","fileCount":4,"totalBytes":62}"#;
    storage
        .set_toolchain_integrity(record)
        .await
        .expect("写校验记录");
    assert_eq!(
        storage.toolchain_integrity().await.expect("读"),
        Some(record.to_string())
    );

    drop(storage);
    let reopened = open(dir.path()).await;
    assert_eq!(
        reopened.toolchain_integrity().await.expect("重开读"),
        Some(record.to_string())
    );
    // 覆盖写而不是追加。
    reopened
        .set_toolchain_integrity(r#"{"fingerprint":"new"}"#)
        .await
        .expect("覆盖");
    assert_eq!(
        reopened.toolchain_integrity().await.expect("读"),
        Some(r#"{"fingerprint":"new"}"#.to_string())
    );
}

#[tokio::test]
async fn tutorial_progress_upsert_merges_read_and_anchor() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage).await;

    assert!(
        storage
            .tutorial_progress_row(&user_id, "intro")
            .await
            .expect("查行")
            .is_none()
    );

    let progress = |read_state: bool, last_anchor: Option<&str>| NewTutorialProgress {
        tutorial_id: "intro".to_string(),
        lesson_id: "lesson-1".to_string(),
        read_state,
        last_anchor: last_anchor.map(str::to_string),
    };

    // 首写：只记位置，未读。
    let first = storage
        .upsert_tutorial_progress(&user_id, &progress(false, Some("vars")))
        .await
        .expect("首写");
    assert_eq!(
        (first.read_state, first.last_anchor.as_deref()),
        (false, Some("vars"))
    );
    assert_eq!(first.lesson_id, "lesson-1");
    assert!(!first.last_read_at.is_empty());

    // 不带锚点的写：位置保留。
    let kept = storage
        .upsert_tutorial_progress(&user_id, &progress(false, None))
        .await
        .expect("不带锚点");
    assert_eq!(kept.last_anchor.as_deref(), Some("vars"));

    // 标记已读：read_state 升为 true，位置更新。
    let read = storage
        .upsert_tutorial_progress(&user_id, &progress(true, Some("loops")))
        .await
        .expect("标记已读");
    assert_eq!(
        (read.read_state, read.last_anchor.as_deref()),
        (true, Some("loops"))
    );

    // 之后的 read=false 不会撤销已读。
    let still_read = storage
        .upsert_tutorial_progress(&user_id, &progress(false, Some("end")))
        .await
        .expect("位置写");
    assert_eq!(
        (still_read.read_state, still_read.last_anchor.as_deref()),
        (true, Some("end"))
    );

    // 同用户另一篇教程独立成行。
    storage
        .upsert_tutorial_progress(
            &user_id,
            &NewTutorialProgress {
                tutorial_id: "pointers".to_string(),
                lesson_id: "lesson-2".to_string(),
                read_state: false,
                last_anchor: None,
            },
        )
        .await
        .expect("第二篇");
    let rows = storage
        .tutorial_progress_rows(&user_id)
        .await
        .expect("列表");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].tutorial_id, "intro", "按 tutorial_id 排序");
    assert_eq!(rows[1].lesson_id, "lesson-2");
}

#[tokio::test]
async fn tutorial_progress_and_settings_are_per_user_and_cascade() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let alice = create_user(&storage).await;
    let bob = create_user(&storage).await;

    storage
        .upsert_tutorial_progress(
            &alice,
            &NewTutorialProgress {
                tutorial_id: "intro".to_string(),
                lesson_id: "lesson-1".to_string(),
                read_state: true,
                last_anchor: Some("vars".to_string()),
            },
        )
        .await
        .expect("alice 进度");
    storage
        .set_user_setting(&alice, USER_SETTING_FONT_SIZE, "20")
        .await
        .expect("alice 字号");
    storage
        .set_user_setting(&alice, "other_key", "x")
        .await
        .expect("alice 其它键");

    // bob 看不到 alice 的进度和设置。
    assert!(
        storage
            .tutorial_progress_rows(&bob)
            .await
            .expect("bob 进度")
            .is_empty()
    );
    assert_eq!(
        storage
            .get_user_setting(&bob, USER_SETTING_FONT_SIZE)
            .await
            .expect("bob 字号"),
        None
    );

    // 覆盖写只改值与 updated_at，不新增行。
    let before = storage
        .get_user_setting(&alice, USER_SETTING_FONT_SIZE)
        .await
        .expect("读");
    assert_eq!(before.as_deref(), Some("20"));
    storage
        .set_user_setting(&alice, USER_SETTING_FONT_SIZE, "18")
        .await
        .expect("覆盖");
    assert_eq!(
        storage
            .get_user_setting(&alice, USER_SETTING_FONT_SIZE)
            .await
            .expect("再读")
            .as_deref(),
        Some("18")
    );
    let rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM user_settings WHERE user_id = ? AND key = ?")
            .bind(&alice)
            .bind(USER_SETTING_FONT_SIZE)
            .fetch_one(storage.pool())
            .await
            .expect("计数");
    assert_eq!(rows, 1);

    // 删用户：进度与设置级联删除。
    sqlx::query("DELETE FROM users WHERE user_id = ?")
        .bind(&alice)
        .execute(storage.pool())
        .await
        .expect("删用户");
    let remaining: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM tutorial_progress) + (SELECT COUNT(*) FROM user_settings)",
    )
    .fetch_one(storage.pool())
    .await
    .expect("计数");
    assert_eq!(remaining, 0);
}

#[tokio::test]
async fn pending_cleanup_is_drained_once() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let path = dir.path().join("tmp").join("u1").join("judge-abc");
    storage
        .add_pending_cleanup(&path, Some(4242))
        .await
        .expect("登记");
    storage
        .add_pending_cleanup(&path, Some(4242))
        .await
        .expect("重复登记（幂等）");
    storage
        .add_pending_cleanup(&dir.path().join("tmp").join("u1").join("judge-def"), None)
        .await
        .expect("登记");

    let rows = storage.drain_pending_cleanup().await.expect("消费");
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0].pid,
        Some(4242),
        "同一 created_at 下按 path 排序，abc 在前"
    );
    assert_eq!(rows[1].pid, None);
    assert!(
        storage
            .drain_pending_cleanup()
            .await
            .expect("再消费")
            .is_empty()
    );
}

#[tokio::test]
async fn sweep_tmp_dirs_removes_only_tmp_subdirs() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let judge_dir: PathBuf = dir.path().join("tmp").join("u1").join("judge-abc");
    std::fs::create_dir_all(&judge_dir).expect("建目录");
    std::fs::write(judge_dir.join("main.c"), "x").expect("写文件");
    std::fs::create_dir_all(dir.path().join("users").join("u1")).expect("建目录");

    // tmp 不存在时是无操作。
    let fresh = tempfile::tempdir().expect("临时目录");
    assert!(
        open(fresh.path())
            .await
            .sweep_tmp_dirs()
            .await
            .expect("清扫")
            .is_empty()
    );

    let removed = storage.sweep_tmp_dirs().await.expect("清扫");
    assert_eq!(removed, vec![dir.path().join("tmp").join("u1")]);
    assert!(!dir.path().join("tmp").join("u1").exists());
    assert!(
        dir.path().join("users").join("u1").exists(),
        "users 目录不受影响"
    );
}

/// schema 层断言：外键 `ON DELETE CASCADE` 是 `delete_user` 逐表删除的兜底（应用路径见 `tests/quiz.rs` 的 `delete_user_*`）。
#[tokio::test]
async fn foreign_key_cascades_on_user_delete() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage).await;
    storage
        .save_code(&user_id, "hello-sum", "x\n", 1, 1, "2026.12")
        .await
        .expect("保存");
    record(&storage, &user_id, "judge-1", TaskStatus::Ac, None)
        .await
        .expect("摘要");
    sqlx::query("DELETE FROM users WHERE user_id = ?")
        .bind(&user_id)
        .execute(storage.pool())
        .await
        .expect("删用户");
    assert!(
        storage
            .load_code_row(&user_id, "hello-sum")
            .await
            .expect("查行")
            .is_none()
    );
    assert_eq!(storage.list_progress_rows().await.expect("列表").len(), 0);
    assert!(
        storage
            .get_submission(&user_id, "judge-1")
            .await
            .expect("查摘要")
            .is_none(),
        "摘要随用户级联删除"
    );
}

// ---------------------------------------------------------------- 摘要与完成事实

/// 写一条摘要的测试辅助：固定 RUN 模式、无失败用例。
async fn record(
    storage: &Storage,
    user_id: &str,
    task_id: &str,
    status: TaskStatus,
    completion: Option<&Completion>,
) -> Result<storage::SubmissionSummary, StorageError> {
    storage
        .record_submission(
            user_id,
            &NewSubmission {
                task_id: task_id.to_string(),
                problem_id: "hello-sum".to_string(),
                content_version: "2026.12".to_string(),
                mode: JudgeMode::Submit,
                status,
                failed_case_number: None,
                limit_event_at_ms: None,
                duration_ms: 42,
            },
            completion,
        )
        .await
}

#[tokio::test]
async fn migration_0002_keeps_rows_created_under_0001() {
    use std::borrow::Cow;

    let dir = tempfile::tempdir().expect("临时目录");
    // 只应用 0001 建库并写入一行旧数据，再用 Storage::open 触发 0002。
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(dir.path().join("clearner.db"))
        .create_if_missing(true)
        .foreign_keys(true);
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .connect_with(options)
        .await
        .expect("裸连接");
    let mut migrator = sqlx::migrate!("./migrations");
    let first_only: Vec<sqlx::migrate::Migration> = migrator
        .migrations
        .iter()
        .filter(|migration| migration.version == 1)
        .cloned()
        .collect();
    assert_eq!(first_only.len(), 1);
    migrator.migrations = Cow::Owned(first_only);
    migrator.run(&pool).await.expect("只应用 0001");
    sqlx::query(
        "INSERT INTO users (user_id, display_name, created_at, updated_at) VALUES ('u1', '旧用户', 't', 't')",
    )
    .execute(&pool)
    .await
    .expect("旧用户");
    sqlx::query(
        "INSERT INTO problem_progress \
         (user_id, problem_id, code_path, generation, revision, content_version, updated_at) \
         VALUES ('u1', 'hello-sum', 'x', 1, 5, '2026.11', 't')",
    )
    .execute(&pool)
    .await
    .expect("旧进度行");
    pool.close().await;

    let storage = open(dir.path()).await;
    assert_eq!(storage.applied_migration_count().await.expect("迁移数"), 4);
    let row = storage
        .load_code_row("u1", "hello-sum")
        .await
        .expect("查行")
        .expect("旧行仍在");
    assert_eq!(
        (row.generation, row.revision, row.content_version.as_str()),
        (1, 5, "2026.11")
    );
    let progress = storage.list_progress_rows().await.expect("列表");
    assert_eq!(progress.len(), 1);
    assert_eq!(progress[0].completed_at, None, "旧行的完成事实为空");
    assert_eq!(progress[0].last_task_id, None);
}

#[tokio::test]
async fn migration_0003_keeps_rows_created_under_0002() {
    use std::borrow::Cow;

    let dir = tempfile::tempdir().expect("临时目录");
    // 只应用 0001/0002 建库并写入旧数据，再用 Storage::open 触发 0003（只新增表，不改旧表）。
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(dir.path().join("clearner.db"))
        .create_if_missing(true)
        .foreign_keys(true);
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .connect_with(options)
        .await
        .expect("裸连接");
    let mut migrator = sqlx::migrate!("./migrations");
    let up_to_0002: Vec<sqlx::migrate::Migration> = migrator
        .migrations
        .iter()
        .filter(|migration| migration.version <= 2)
        .cloned()
        .collect();
    assert_eq!(up_to_0002.len(), 2);
    migrator.migrations = Cow::Owned(up_to_0002);
    migrator.run(&pool).await.expect("只应用 0001/0002");
    sqlx::query(
        "INSERT INTO users (user_id, display_name, created_at, updated_at) VALUES ('u1', '旧用户', 't', 't')",
    )
    .execute(&pool)
    .await
    .expect("旧用户");
    sqlx::query(
        "INSERT INTO problem_progress \
         (user_id, problem_id, code_path, generation, revision, content_version, updated_at, \
          completed_at, completed_content_version, last_task_id) \
         VALUES ('u1', 'hello-sum', 'x', 1, 5, '2026.11', 't', 't2', '2026.11', 'judge-old')",
    )
    .execute(&pool)
    .await
    .expect("旧进度行");
    sqlx::query(
        "INSERT INTO submission_summaries \
         (task_id, user_id, problem_id, mode, status, duration_ms, content_version, created_at) \
         VALUES ('judge-old', 'u1', 'hello-sum', 'SUBMIT', 'AC', 7, '2026.11', 't')",
    )
    .execute(&pool)
    .await
    .expect("旧摘要");
    pool.close().await;

    let storage = open(dir.path()).await;
    assert_eq!(storage.applied_migration_count().await.expect("迁移数"), 4);
    let row = storage
        .load_code_row("u1", "hello-sum")
        .await
        .expect("查行")
        .expect("旧行仍在");
    assert_eq!(
        (row.generation, row.revision, row.content_version.as_str()),
        (1, 5, "2026.11")
    );
    let progress = storage.list_progress_rows().await.expect("进度列表");
    assert_eq!(progress.len(), 1);
    assert_eq!(progress[0].completed_at.as_deref(), Some("t2"));
    assert_eq!(progress[0].last_task_id.as_deref(), Some("judge-old"));
    assert!(
        storage
            .get_submission("u1", "judge-old")
            .await
            .expect("查摘要")
            .is_some(),
        "旧摘要仍在"
    );

    // 新表可写且按用户隔离。
    assert_new_tables_writable(&storage, "u1").await;
}

/// 只应用 0001～0003 建库并写入旧数据（含 1(b) 的教程进度与设置），供 0004 升级测试使用。
async fn seed_database_at_0003(dir: &Path) {
    use std::borrow::Cow;

    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(dir.join("clearner.db"))
        .create_if_missing(true)
        .foreign_keys(true);
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .connect_with(options)
        .await
        .expect("裸连接");
    let mut migrator = sqlx::migrate!("./migrations");
    let up_to_0003: Vec<sqlx::migrate::Migration> = migrator
        .migrations
        .iter()
        .filter(|migration| migration.version <= 3)
        .cloned()
        .collect();
    assert_eq!(up_to_0003.len(), 3);
    migrator.migrations = Cow::Owned(up_to_0003);
    migrator.run(&pool).await.expect("只应用 0001～0003");
    for sql in [
        "INSERT INTO users (user_id, display_name, created_at, updated_at) VALUES ('u1', '旧用户', 't', 't')",
        "INSERT INTO problem_progress \
         (user_id, problem_id, code_path, generation, revision, content_version, updated_at, \
          completed_at, completed_content_version, last_task_id) \
         VALUES ('u1', 'hello-sum', 'x', 1, 5, '2026.11', 't', 't2', '2026.11', 'judge-old')",
        "INSERT INTO tutorial_progress (user_id, tutorial_id, lesson_id, read_state, last_anchor, last_read_at) \
         VALUES ('u1', 'intro', 'lesson-1', 1, 'first', 't')",
        "INSERT INTO user_settings (user_id, key, value, updated_at) VALUES ('u1', 'font_size', '18', 't')",
    ] {
        sqlx::query(sql).execute(&pool).await.expect("写入旧行");
    }
    pool.close().await;
}

#[tokio::test]
async fn migration_0004_keeps_rows_created_under_0003() {
    let dir = tempfile::tempdir().expect("临时目录");
    seed_database_at_0003(dir.path()).await;

    // Storage::open 触发 0004（只新增表，不改旧表）。
    let storage = open(dir.path()).await;
    assert_eq!(storage.applied_migration_count().await.expect("迁移数"), 4);
    let row = storage
        .load_code_row("u1", "hello-sum")
        .await
        .expect("查行")
        .expect("旧行仍在");
    assert_eq!((row.generation, row.revision), (1, 5));
    let progress = storage.list_progress_rows().await.expect("进度列表");
    assert_eq!(progress[0].completed_at.as_deref(), Some("t2"));
    assert_eq!(progress[0].last_task_id.as_deref(), Some("judge-old"));
    let tutorials = storage
        .tutorial_progress_rows("u1")
        .await
        .expect("教程进度");
    assert_eq!(tutorials.len(), 1);
    assert_eq!(tutorials[0].last_anchor.as_deref(), Some("first"));
    assert_eq!(
        storage
            .get_user_setting("u1", "font_size")
            .await
            .expect("读设置"),
        Some("18".to_string())
    );

    // 0004 新增的两张表在升级后的库里可写、可读；清空进度仍保留旧代码行。
    assert!(
        storage
            .quiz_attempt_rows("u1", "intro-c-quiz")
            .await
            .expect("成绩")
            .is_empty()
    );
    storage
        .upsert_quiz_draft("u1", "intro-c-quiz", "{}", "2026.12")
        .await
        .expect("写草稿");
    assert!(
        storage
            .quiz_draft("u1", "intro-c-quiz")
            .await
            .expect("读草稿")
            .is_some()
    );
    storage.clear_user_progress("u1").await.expect("清空进度");
    let row = storage
        .load_code_row("u1", "hello-sum")
        .await
        .expect("查行")
        .expect("代码行保留");
    assert_eq!(
        (row.generation, row.revision),
        (2, 6),
        "升级前的旧行同样只增不减"
    );
    assert!(
        storage
            .tutorial_progress_rows("u1")
            .await
            .expect("教程进度")
            .is_empty()
    );
}

/// 0003 新增的两张表在升级后的库里可写、可读。
async fn assert_new_tables_writable(storage: &Storage, user_id: &str) {
    assert!(
        storage
            .tutorial_progress_rows(user_id)
            .await
            .expect("教程进度")
            .is_empty()
    );
    storage
        .upsert_tutorial_progress(
            user_id,
            &NewTutorialProgress {
                tutorial_id: "intro".to_string(),
                lesson_id: "lesson-1".to_string(),
                read_state: true,
                last_anchor: Some("first".to_string()),
            },
        )
        .await
        .expect("写教程进度");
    assert_eq!(
        storage
            .get_user_setting(user_id, "font_size")
            .await
            .expect("读设置"),
        None,
        "升级前没有字号行，由应用层补默认值"
    );
    storage
        .set_user_setting(user_id, "font_size", "16")
        .await
        .expect("写设置");
    assert_eq!(
        storage
            .get_user_setting(user_id, "font_size")
            .await
            .expect("读设置"),
        Some("16".to_string())
    );
}

#[tokio::test]
async fn submission_summary_round_trip_and_prune_to_keep_20() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage).await;
    storage
        .save_code(&user_id, "hello-sum", "x\n", 1, 1, "2026.12")
        .await
        .expect("保存");

    // 第 21 条触发裁剪：只剩最近 20 条，最早的 judge-1 被删。
    for index in 1..=(SUBMISSIONS_KEEP + 1) {
        let status = if index % 2 == 0 {
            TaskStatus::Ac
        } else {
            TaskStatus::Wa
        };
        record(&storage, &user_id, &format!("judge-{index}"), status, None)
            .await
            .expect("写摘要");
    }
    let listed = storage
        .list_submissions(&user_id, "hello-sum")
        .await
        .expect("列表");
    assert_eq!(usize::try_from(SUBMISSIONS_KEEP).ok(), Some(listed.len()));
    assert_eq!(listed[0].task_id, "judge-21", "最新在前");
    assert_eq!(listed[0].status, TaskStatus::Wa);
    assert_eq!(listed[0].mode, JudgeMode::Submit);
    assert_eq!(listed[0].duration_ms, 42);
    assert!(
        listed
            .iter()
            .all(|s| s.problem_id == "hello-sum" && s.content_version == "2026.12")
    );
    assert!(
        storage
            .get_submission(&user_id, "judge-1")
            .await
            .expect("查摘要")
            .is_none(),
        "最早一条已被裁剪"
    );
    assert!(
        storage
            .get_submission(&user_id, "judge-21")
            .await
            .expect("查摘要")
            .is_some()
    );

    // 行的 last_task_id 跟随最后一次摘要。
    let row = storage
        .load_code_row(&user_id, "hello-sum")
        .await
        .expect("查行")
        .expect("有行");
    assert_eq!(row.revision, 1, "摘要不影响 revision");

    // 同一 task_id 重放：幂等，不新增也不报错。
    record(&storage, &user_id, "judge-21", TaskStatus::Wa, None)
        .await
        .expect("重放");
    assert_eq!(
        storage
            .list_submissions(&user_id, "hello-sum")
            .await
            .expect("列表")
            .len(),
        usize::try_from(SUBMISSIONS_KEEP).expect("usize")
    );

    // 其他用户看不到。
    let other = create_user(&storage).await;
    assert!(
        storage
            .list_submissions(&other, "hello-sum")
            .await
            .expect("列表")
            .is_empty()
    );
}

#[tokio::test]
async fn completion_is_written_once_per_content_version() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage).await;
    storage
        .save_code(&user_id, "hello-sum", "x\n", 1, 1, "2026.12")
        .await
        .expect("保存");

    // 非 AC 不带完成事实。
    record(
        &storage,
        &user_id,
        "judge-run",
        TaskStatus::PublicPassed,
        None,
    )
    .await
    .expect("RUN 摘要");
    assert_eq!(progress(&storage, &user_id).await.completed_at, None);

    let completion = Completion {
        completed_at: "2026-12-28T10:00:00Z".to_string(),
        content_version: "2026.12".to_string(),
    };
    record(
        &storage,
        &user_id,
        "judge-ac",
        TaskStatus::Ac,
        Some(&completion),
    )
    .await
    .expect("AC 摘要");
    let row = progress(&storage, &user_id).await;
    assert_eq!(row.completed_at.as_deref(), Some("2026-12-28T10:00:00Z"));
    assert_eq!(row.completed_content_version.as_deref(), Some("2026.12"));
    assert_eq!(row.last_task_id.as_deref(), Some("judge-ac"));

    // 同版本重复 AC：completed_at 不刷新，只推进 last_task_id。
    let again = Completion {
        completed_at: "2026-12-29T10:00:00Z".to_string(),
        content_version: "2026.12".to_string(),
    };
    record(
        &storage,
        &user_id,
        "judge-ac-2",
        TaskStatus::Ac,
        Some(&again),
    )
    .await
    .expect("再次 AC");
    let row = progress(&storage, &user_id).await;
    assert_eq!(row.completed_at.as_deref(), Some("2026-12-28T10:00:00Z"));
    assert_eq!(row.last_task_id.as_deref(), Some("judge-ac-2"));

    // 内容版本变化后再次 AC：完成事实指向新版本。
    let upgraded = Completion {
        completed_at: "2026-12-30T10:00:00Z".to_string(),
        content_version: "2026.13".to_string(),
    };
    record(
        &storage,
        &user_id,
        "judge-ac-3",
        TaskStatus::Ac,
        Some(&upgraded),
    )
    .await
    .expect("新版本 AC");
    let row = progress(&storage, &user_id).await;
    assert_eq!(row.completed_at.as_deref(), Some("2026-12-30T10:00:00Z"));
    assert_eq!(row.completed_content_version.as_deref(), Some("2026.13"));
}

async fn progress(storage: &Storage, user_id: &str) -> storage::ProgressRow {
    storage
        .list_progress_rows()
        .await
        .expect("列表")
        .into_iter()
        .find(|row| row.user_id == user_id && row.problem_id == "hello-sum")
        .expect("进度行")
}

#[tokio::test]
async fn reset_code_bumps_generation_and_restarts_revision() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage).await;
    let template = "// template\nint main(void) { return 0; }\n";
    let completion = Completion {
        completed_at: "2026-12-28T10:00:00Z".to_string(),
        content_version: "2026.12".to_string(),
    };

    // 从未保存过的题：重置等于落下模板行（generation=1、revision=1）。
    let fresh = storage
        .reset_code(&user_id, "hello-sum", template, 1, "2026.12")
        .await
        .expect("首次重置");
    assert_eq!((fresh.generation, fresh.revision), (1, 1));
    assert_eq!(
        std::fs::read_to_string(storage.code_path(&user_id, "hello-sum")).expect("读 main.c"),
        template
    );

    storage
        .save_code(&user_id, "hello-sum", "mine\n", 1, 2, "2026.12")
        .await
        .expect("rev2");
    record(
        &storage,
        &user_id,
        "judge-ac",
        TaskStatus::Ac,
        Some(&completion),
    )
    .await
    .expect("AC");

    // 用错误的 generation 重置：拒绝，文件不变。
    let stale = storage
        .reset_code(&user_id, "hello-sum", template, 7, "2026.12")
        .await
        .expect_err("应拒绝");
    assert!(
        matches!(
            stale,
            StorageError::StaleGeneration {
                current: 1,
                requested: 7
            }
        ),
        "得到 {stale:?}"
    );
    assert_eq!(
        std::fs::read_to_string(storage.code_path(&user_id, "hello-sum")).expect("读 main.c"),
        "mine\n"
    );

    let reset = storage
        .reset_code(&user_id, "hello-sum", template, 1, "2026.12")
        .await
        .expect("重置");
    assert_eq!((reset.generation, reset.revision), (2, 1));
    assert_eq!(
        std::fs::read_to_string(storage.code_path(&user_id, "hello-sum")).expect("读 main.c"),
        template
    );
    assert_eq!(
        list_dir(
            storage
                .code_path(&user_id, "hello-sum")
                .parent()
                .expect("父目录")
        ),
        vec![CODE_FILE_NAME.to_string()],
        "不留临时文件"
    );

    // 完成事实不受重置影响（RST-008）。
    let row = progress(&storage, &user_id).await;
    assert_eq!(row.completed_at.as_deref(), Some("2026-12-28T10:00:00Z"));

    // 重置前入队的旧 generation 保存：STALE_GENERATION，不覆盖模板。
    let queued_before_reset = storage
        .save_code(&user_id, "hello-sum", "old\n", 1, 3, "2026.12")
        .await
        .expect_err("旧保存应拒绝");
    assert!(
        matches!(
            queued_before_reset,
            StorageError::StaleGeneration {
                current: 2,
                requested: 1
            }
        ),
        "得到 {queued_before_reset:?}"
    );
    assert_eq!(
        std::fs::read_to_string(storage.code_path(&user_id, "hello-sum")).expect("读 main.c"),
        template
    );

    // 新 generation 下从 revision 2 继续保存。
    let after = storage
        .save_code(&user_id, "hello-sum", "new\n", 2, 2, "2026.12")
        .await
        .expect("重置后保存");
    assert_eq!((after.generation, after.revision), (2, 2));
}
