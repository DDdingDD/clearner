//! storage 集成测试：真实 `SQLite` 文件 + 临时目录，覆盖迁移、`PRAGMA`、原子保存与三条崩溃规则。

use std::path::{Path, PathBuf};

use storage::{
    CODE_FILE_NAME, OpenOptions, ProblemTemplates, RecoveryReport, Storage, StorageError,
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
    assert_eq!(storage.applied_migration_count().await.expect("迁移数"), 1);

    // 重开不应重复迁移，也不应丢数据。
    let user_id = create_user(&storage).await;
    drop(storage);
    let reopened = open(dir.path()).await;
    assert_eq!(reopened.applied_migration_count().await.expect("迁移数"), 1);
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

#[tokio::test]
async fn foreign_key_cascades_on_user_delete() {
    let dir = tempfile::tempdir().expect("临时目录");
    let storage = open(dir.path()).await;
    let user_id = create_user(&storage).await;
    storage
        .save_code(&user_id, "hello-sum", "x\n", 1, 1, "2026.12")
        .await
        .expect("保存");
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
}
