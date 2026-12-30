-- 阶段 1(c)：测验成绩与作答草稿（SRS QUIZ-007/008/009/011；架构 §12.2）。
-- quiz_attempts 只追加：应用层没有更新 / 删除单条成绩的接口，唯一的 DELETE 在 clear_user_progress 事务内（DAT-003/004）。
-- result_json 只存提交后可展示的快照（每题得分 / 所选 / 正确答案 / 解析），不含 user_id / sessionId。
-- 同一 (user_id, client_attempt_id) 只能有一条：重试幂等，不同答案复用同一 ID 由应用层判 QUIZ_ATTEMPT_CONFLICT（QUIZ-009）。

CREATE TABLE quiz_attempts (
    attempt_id        TEXT PRIMARY KEY,
    user_id           TEXT NOT NULL REFERENCES users(user_id) ON DELETE CASCADE,
    client_attempt_id TEXT NOT NULL CHECK (length(client_attempt_id) BETWEEN 1 AND 64),
    quiz_id           TEXT NOT NULL,
    content_version   TEXT NOT NULL,
    score             INTEGER NOT NULL,
    total_score       INTEGER NOT NULL CHECK (total_score > 0),
    passed            INTEGER NOT NULL CHECK (passed IN (0, 1)),
    answer_digest     TEXT NOT NULL,
    result_json       TEXT NOT NULL,
    submitted_at      TEXT NOT NULL,
    CHECK (score >= 0 AND score <= total_score),
    UNIQUE (user_id, client_attempt_id)
) STRICT;

CREATE INDEX quiz_attempts_user_quiz
    ON quiz_attempts(user_id, quiz_id, submitted_at DESC);

-- 草稿：每用户每测验一行，由前端去抖写入；提交在同一事务消费；内容版本变化后不再回传（QUIZ-011）。
CREATE TABLE quiz_drafts (
    user_id         TEXT NOT NULL REFERENCES users(user_id) ON DELETE CASCADE,
    quiz_id         TEXT NOT NULL,
    answers_json    TEXT NOT NULL,
    content_version TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    PRIMARY KEY (user_id, quiz_id)
) STRICT;
