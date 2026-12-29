/**
 * 题面面板（RST-001）：标题、限制、Markdown 题面（含公开样例）。
 * 隐藏用例永不出现在任何 DTO 里；题面用 react-markdown 渲染，不启用 rehype-raw（内容包里的 HTML 不执行）。
 * 公开样例来自题面的 ```sample-input / ```sample-expected 围栏（content-lint ⑥ 保证与 public.json 一致），
 * 这里只负责把它们渲染成带标签的代码块，不再另外列一遍 publicCases。
 */

import React, { type ReactElement, type ReactNode } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";

import type { ProblemDetail } from "../../gateways/types";
import { formatDuration } from "../../lib/format";
import { MarkdownLink } from "../markdown/MarkdownLink";

interface ProblemPanelProps {
  problem: ProblemDetail;
}

const SAMPLE_LANGUAGES: Record<string, "input" | "expected"> = {
  "language-sample-input": "input",
  "language-sample-expected": "expected",
};

/** 围栏代码块：样例围栏换成带 `data-sample` 的 `<pre>`（标签由 CSS 伪元素绘制），其余原样。 */
function CodeBlock({ children }: { children?: ReactNode }) {
  const only = React.Children.toArray(children);
  if (only.length === 1) {
    const child = only[0] as ReactElement<{ className?: string; children?: ReactNode }>;
    const className = child.props?.className ?? "";
    const sample = Object.entries(SAMPLE_LANGUAGES).find(([token]) => className.split(/\s+/).includes(token))?.[1];
    if (sample) {
      const text = String(child.props.children ?? "").replace(/\n$/, "");
      return (
        <pre className={`sample-block sample-${sample}`} data-sample={sample}>
          {text === "" ? "（本题没有输入）" : text}
        </pre>
      );
    }
  }
  return <pre>{children}</pre>;
}

export function ProblemPanel({ problem }: ProblemPanelProps) {
  return (
    <section className="panel problem-panel" aria-label="题目" data-problem-id={problem.problemId}>
      <header className="panel-header">
        <h2>{problem.title}</h2>
        <span className="muted">
          时间上限 {formatDuration(problem.caseTimeoutMs)} · 内存上限 {problem.memoryLimitMiB} MiB · 内容版本{" "}
          {problem.contentVersion}
        </span>
        <span className="problem-tags">
          {problem.completed ? <span className="tag tag-ok">已完成</span> : <span className="tag">未完成</span>}
          {problem.contentUpdated ? <span className="tag tag-warn" title="完成时的内容版本与当前不同，建议重做一次">内容有更新</span> : null}
        </span>
      </header>
      <div className="statement markdown">
        <ReactMarkdown remarkPlugins={[remarkGfm]} components={{ pre: CodeBlock, a: MarkdownLink }}>
          {problem.statement}
        </ReactMarkdown>
      </div>
    </section>
  );
}
