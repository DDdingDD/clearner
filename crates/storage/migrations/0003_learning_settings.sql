-- 阶段 1(b)：教程阅读进度与每用户设置（SRS LRN-004/010、EDT-003、DAT-001/008；架构 §12.2）。
-- 学习路径的派生值（小单元 / 大单元完成状态、推荐项）不落库，每次由这两张表与 problem_progress 现算（LRN-012）。

-- 按 (user_id, tutorial_id) 一行；lesson_id 是冗余列，便于按小单元聚合，取自内容包的 TutorialMeta（LRN-006）。
-- 已读只升不降：并发「标记已读」与「位置保存」互不覆盖（见 upsert 的 MAX / COALESCE）。
CREATE TABLE tutorial_progress (
    user_id      TEXT NOT NULL REFERENCES users(user_id) ON DELETE CASCADE,
    tutorial_id  TEXT NOT NULL,
    lesson_id    TEXT NOT NULL,
    read_state   INTEGER NOT NULL DEFAULT 0 CHECK (read_state IN (0, 1)),
    last_anchor  TEXT,
    last_read_at TEXT NOT NULL,
    PRIMARY KEY (user_id, tutorial_id)
) STRICT;

CREATE INDEX tutorial_progress_user_lesson ON tutorial_progress(user_id, lesson_id);

-- 每用户白名单键；value 为 JSON 文本（STRICT 表用 TEXT 存 JSON），白名单与取值范围在 application 维护。
CREATE TABLE user_settings (
    user_id    TEXT NOT NULL REFERENCES users(user_id) ON DELETE CASCADE,
    key        TEXT NOT NULL,
    value      TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (user_id, key)
) STRICT;
