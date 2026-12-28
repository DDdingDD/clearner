/**
 * 练习列表（PRB-001/002）：按学习路径顺序（后端已排好）分组展示，筛选透传给 `list_problems`。
 * 分组只用 `unitId` / `lessonId` 做标签：大单元与小单元的标题在阶段 1b 的学习路径接口里给出。
 */

import { Empty, Select } from "antd";
import { useEffect, useMemo } from "react";
import { Link } from "react-router";

import type {
  CompletionFilter,
  Difficulty,
  ProblemType,
  UserContext,
} from "../gateways/types";
import { groupProblems } from "../lib/problemGroups";
import { ROUTES } from "../lib/router";
import { useBootStore } from "../stores/bootStore";
import { useProblemStore } from "../stores/problemStore";

const TYPE_LABEL: Record<ProblemType, string> = { LESSON: "小单元练习", UNIT_COMPREHENSIVE: "大单元综合练习" };
const DIFFICULTY_LABEL: Record<Difficulty, string> = { INTRO: "入门", BASIC: "基础" };
const STATUS_LABEL: Record<CompletionFilter, string> = { COMPLETED: "已完成", NOT_COMPLETED: "未完成" };

export function ProblemListPage() {
  const context = useBootStore((state) => state.context);
  const userContext = useMemo<UserContext | null>(
    () => (context?.user ? { userId: context.user.userId, sessionId: context.sessionId } : null),
    [context],
  );
  const items = useProblemStore((state) => state.items);
  const filter = useProblemStore((state) => state.filter);
  const listStatus = useProblemStore((state) => state.listStatus);
  const listError = useProblemStore((state) => state.listError);
  const setFilter = useProblemStore((state) => state.setFilter);
  const load = useProblemStore((state) => state.load);

  useEffect(() => {
    if (userContext) {
      void load(userContext);
    }
  }, [userContext, filter, load]);

  const groups = useMemo(() => groupProblems(items), [items]);
  const done = items.filter((item) => item.completed).length;

  return (
    <main className="problem-list" data-route="problems">
      <header className="list-header">
        <h1>练习</h1>
        <span className="muted">{items.length > 0 ? `已完成 ${done} / ${items.length}` : ""}</span>
        <span className="spacer" />
        <div className="filters">
          <Select<ProblemType | undefined>
            aria-label="练习类型"
            value={filter.problemType ?? undefined}
            allowClear
            placeholder="类型"
            options={(Object.keys(TYPE_LABEL) as ProblemType[]).map((value) => ({ value, label: TYPE_LABEL[value] }))}
            onChange={(value) => setFilter({ ...filter, problemType: value ?? null })}
          />
          <Select<Difficulty | undefined>
            aria-label="难度"
            value={filter.difficulty ?? undefined}
            allowClear
            placeholder="难度"
            options={(Object.keys(DIFFICULTY_LABEL) as Difficulty[]).map((value) => ({ value, label: DIFFICULTY_LABEL[value] }))}
            onChange={(value) => setFilter({ ...filter, difficulty: value ?? null })}
          />
          <Select<CompletionFilter | undefined>
            aria-label="完成状态"
            value={filter.status ?? undefined}
            allowClear
            placeholder="状态"
            options={(Object.keys(STATUS_LABEL) as CompletionFilter[]).map((value) => ({ value, label: STATUS_LABEL[value] }))}
            onChange={(value) => setFilter({ ...filter, status: value ?? null })}
          />
        </div>
      </header>

      {listError ? <div className="error" role="alert">列表载入失败：{listError.message}</div> : null}
      {listStatus === "loading" && items.length === 0 ? <div className="muted list-status">正在载入练习…</div> : null}
      {listStatus === "ready" && items.length === 0 ? <Empty description="没有符合条件的练习" className="list-status" /> : null}

      {groups.map((group) => (
        <section key={group.key} className="problem-group" aria-label={group.label}>
          <h2 className="muted group-title">{group.label}</h2>
          <ul className="problem-items">
            {group.items.map((item) => (
              <li key={item.problemId} className="problem-item">
                <Link
                  to={ROUTES.problem(item.problemId)}
                  data-problem-id={item.problemId}
                  data-completed={item.completed ? "true" : "false"}
                  className="problem-link"
                >
                  <span className="problem-title">{item.title}</span>
                  <span className="muted problem-meta">
                    {TYPE_LABEL[item.problemType]} · {DIFFICULTY_LABEL[item.difficulty]}
                  </span>
                </Link>
                <span className="problem-tags">
                  {item.completed ? <span className="tag tag-ok">已完成</span> : <span className="tag">未完成</span>}
                  {item.contentUpdated ? (
                    <span className="tag tag-warn" title="完成时的内容版本与当前不同，建议重做一次">内容有更新</span>
                  ) : null}
                </span>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </main>
  );
}
