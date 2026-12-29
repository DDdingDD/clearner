/**
 * 练习入口（练习列表 / 学习路径 / 教程页共用）：稳定钩子 `data-problem-id`、`data-completed`
 * 与「已完成 / 内容有更新」标签（LRN-015：内容更新只提示，不撤销完成）。
 */

import type { ReactNode } from "react";
import { Link } from "react-router";

import type { ProblemListItem } from "../../gateways/types";
import { ROUTES } from "../../lib/routes";

interface ProblemLinkProps {
  problem: ProblemListItem;
  /** 标题之后的附加说明（列表页放类型 / 难度）。 */
  meta?: ReactNode;
}

export function ProblemLink({ problem, meta }: ProblemLinkProps) {
  return (
    <Link
      to={ROUTES.problem(problem.problemId)}
      className="problem-link"
      data-problem-id={problem.problemId}
      data-completed={problem.completed ? "true" : "false"}
    >
      <span className="problem-title">{problem.title}</span>
      {meta}
      <span className="problem-tags">
        {problem.completed ? <span className="tag tag-ok">已完成</span> : <span className="tag">未完成</span>}
        {problem.contentUpdated ? (
          <span className="tag tag-warn" title="完成时的内容版本与当前不同，建议重做一次">内容有更新</span>
        ) : null}
      </span>
    </Link>
  );
}
