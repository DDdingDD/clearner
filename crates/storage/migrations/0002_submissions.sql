-- 阶段 1(a)：判题摘要落库与练习完成事实（SRS 12.2、JDG-009；架构 §12.2）。
-- 完成事实与最近结果分离：completed_at 只由 SUBMIT + AC 写入，学习路径派生只看这一列，
-- 不依赖 submission_summaries 的 20 条保留窗口。

ALTER TABLE problem_progress ADD COLUMN completed_at TEXT;
ALTER TABLE problem_progress ADD COLUMN completed_content_version TEXT;
ALTER TABLE problem_progress ADD COLUMN last_task_id TEXT;

-- 任务级摘要：绝不含用例输入 / 期望 / 实际输出（架构 8.3 隐藏用例约束同样适用于落库）。
CREATE TABLE submission_summaries (
    task_id            TEXT PRIMARY KEY,
    user_id            TEXT NOT NULL REFERENCES users(user_id) ON DELETE CASCADE,
    problem_id         TEXT NOT NULL,
    mode               TEXT NOT NULL CHECK (mode IN ('RUN', 'SUBMIT')),
    status             TEXT NOT NULL,
    failed_case_number INTEGER,
    limit_event_at_ms  INTEGER,
    duration_ms        INTEGER NOT NULL,
    content_version    TEXT NOT NULL,
    created_at         TEXT NOT NULL
) STRICT;

CREATE INDEX submission_summaries_user_problem
    ON submission_summaries(user_id, problem_id, created_at DESC);
