/** 题面面板（RST-001）：标题、限制、题面、公开样例；隐藏用例永不出现在任何 DTO 里。 */

import type { ProblemSummary } from "../../gateways/types";
import { formatDuration } from "../../lib/format";

interface ProblemPanelProps {
  problem: ProblemSummary;
}

export function ProblemPanel({ problem }: ProblemPanelProps) {
  return (
    <section className="panel problem-panel" aria-label="题目">
      <header className="panel-header">
        <h2>{problem.title}</h2>
        <span className="muted">
          时间上限 {formatDuration(problem.caseTimeoutMs)} · 内存上限 {problem.memoryLimitMiB} MiB · 内容版本{" "}
          {problem.contentVersion}
        </span>
      </header>
      <pre className="statement">{problem.statement}</pre>
      <h3>公开样例</h3>
      <ol className="cases">
        {problem.publicCases.map((sample) => (
          <li key={sample.number}>
            <div className="sample">
              <span className="label">输入</span>
              <pre>{sample.input}</pre>
              <span className="label">输出</span>
              <pre>{sample.expectedStdout}</pre>
            </div>
          </li>
        ))}
      </ol>
    </section>
  );
}
