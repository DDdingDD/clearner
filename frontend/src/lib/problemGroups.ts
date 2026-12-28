/**
 * 练习列表分组（LRN-006）：后端已按学习路径顺序返回，这里只把连续相同的
 * `(unitId, lessonId)` 归为一组，不做排序。纯逻辑，Vitest 在 node 环境直接测。
 */

import type { ProblemListItem } from "../gateways/types";

export interface ProblemGroup {
  key: string;
  label: string;
  items: ProblemListItem[];
}

export function groupProblems(items: ProblemListItem[]): ProblemGroup[] {
  const groups: ProblemGroup[] = [];
  for (const item of items) {
    const key = `${item.unitId} ${item.lessonId ?? ""}`;
    const last = groups.at(-1);
    if (last && last.key === key) {
      last.items.push(item);
    } else {
      groups.push({
        key,
        label: item.lessonId
          ? `大单元 ${item.unitId} · 小单元 ${item.lessonId}`
          : `大单元 ${item.unitId} · 综合练习`,
        items: [item],
      });
    }
  }
  return groups;
}
