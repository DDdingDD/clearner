-- 阶段 0(b) 桌面骨架所需的最小表集合（架构 §12.2）。
-- tutorial_progress / quiz_* / submission_summaries / user_settings 与内容 Schema 强耦合，由阶段 1 的后续迁移追加；
-- 迁移版本只由 sqlx 自带的 _sqlx_migrations 表承载，不另建 schema_migrations（架构 §12.2）。

-- 不可变 UUID 主键；显示名称可重复，代码目录只用 user_id（架构 §12.1）。
CREATE TABLE users (
    user_id      TEXT PRIMARY KEY,
    display_name TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL
) STRICT;

-- 应用级白名单设置（JSON 文本），含 current_user_id 与上次关闭是否干净的标记。
CREATE TABLE app_settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;

-- 每用户每题一行：完成事实与最近结果分离（架构 §12.2）；revision 由保存推进，generation 由模板恢复递增（阶段 1）。
CREATE TABLE problem_progress (
    user_id         TEXT NOT NULL REFERENCES users(user_id) ON DELETE CASCADE,
    problem_id      TEXT NOT NULL,
    code_path       TEXT NOT NULL,
    generation      INTEGER NOT NULL,
    revision        INTEGER NOT NULL,
    content_version TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    PRIMARY KEY (user_id, problem_id)
) STRICT;

-- 待清理列表：Cancelling 超时与异常关闭写入，启动期清扫消费（架构 §9.2 规则 12）。
CREATE TABLE pending_cleanup (
    path       TEXT PRIMARY KEY,
    pid        INTEGER,
    created_at TEXT NOT NULL
) STRICT;
