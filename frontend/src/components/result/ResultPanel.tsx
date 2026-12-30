/**
 * 结果面板（RST-002~006、JDG-011）：运行/提交/取消、阶段提示、用例结果表、诊断列表。
 *
 * - 公开用例显示输入 / 期望 / 实际与首个差异；隐藏用例只显示编号、状态、耗时（架构 §8.3）；
 * - 任务级状态用 `TaskStatus`（中文名与 SRS 7.6 一致），用例级用 `CaseStatus`；
 * - 工具链未就绪时禁用运行/提交并说明原因（INS-003）；
 * - 重启后只剩摘要的任务（`judgeStore.restoredSummary`，来自 `get_judge_result`）显示
 *   `section[data-summary="history"]`：状态 / 模式 / 耗时 / 时间，没有逐用例详情。
 */

import type { IpcError } from "../../gateways/ipc";
import type {
  CaseResult,
  CompileDiagnostic,
  JudgeMode,
  TaskStatus,
  ToolchainState,
} from "../../gateways/types";
import { caseStatusName, formatBytes, formatDateTime, formatDuration, taskStatusName } from "../../lib/format";
import { isJudgeRunning, useJudgeStore } from "../../stores/judgeStore";

interface ResultPanelProps {
  /** 当前页面的题目：只展示属于本题的报告，其它题的任务不算本页结果。 */
  problemId: string;
  toolchainState: ToolchainState;
  toolchainSummary: string;
  onJudge: (mode: JudgeMode) => void;
  onCancel: () => void;
  onJumpTo: (line: number, column: number) => void;
  /** 运行/提交前保存被阻止等操作级提示（SAV-004）。 */
  notice: IpcError | null;
}

const STATUS_CLASS: Record<TaskStatus, string> = {
  AC: "ok",
  PUBLIC_PASSED: "ok",
  WA: "fail",
  TLE: "fail",
  RE: "fail",
  OLE: "fail",
  MLE: "fail",
  CE: "fail",
  COMPILE_TIMEOUT: "fail",
  CANCELLED: "muted",
  SYSTEM_ERROR: "system",
};

function CaseRow({ result }: { result: CaseResult }) {
  const detail = result.isPublic ? (
    <details>
      <summary>查看用例</summary>
      <div className="sample">
        <span className="label">输入</span>
        <pre>{result.input ?? ""}</pre>
        <span className="label">期望输出</span>
        <pre>{result.expected ?? ""}</pre>
        <span className="label">实际输出</span>
        <pre>{result.stdout ?? ""}</pre>
        {result.stderr ? (
          <>
            <span className="label">stderr</span>
            <pre>{result.stderr}</pre>
          </>
        ) : null}
        {result.truncated ? (
          <div className="muted">
            展示内容已截断，原始输出 {formatBytes(result.stdoutOriginalBytes + result.stderrOriginalBytes)}。
          </div>
        ) : null}
        {result.firstDiff ? (
          <div className="diff">
            首个不同：输出第 {result.firstDiff.line} 行第 {result.firstDiff.column} 列
            {result.firstDiff.expectedLine !== null || result.firstDiff.actualLine !== null ? (
              <>
                ：期望 <code>{result.firstDiff.expectedLine ?? "（空）"}</code>，实际{" "}
                <code>{result.firstDiff.actualLine ?? "（空）"}</code>
              </>
            ) : null}
          </div>
        ) : null}
        {result.limitChannel ? <div className="muted">触发上限的通道：{result.limitChannel}</div> : null}
        {result.hint ? <div className="explanation">{result.hint}</div> : null}
      </div>
    </details>
  ) : (
    <span className="muted">隐藏用例{result.hint ? `：${result.hint}` : ""}</span>
  );
  return (
    <tr className={`case-${result.status.toLowerCase()}`}>
      <td>#{result.caseNumber}</td>
      <td>{caseStatusName(result.status)}</td>
      <td>{result.status === "SKIPPED" ? "—" : formatDuration(result.durationMs)}</td>
      <td>{detail}</td>
    </tr>
  );
}

function DiagnosticItem({ diagnostic, onJumpTo }: { diagnostic: CompileDiagnostic; onJumpTo: (line: number, column: number) => void }) {
  const location = `${diagnostic.file}:${diagnostic.line}:${diagnostic.column}`;
  return (
    <li className="diagnostic">
      {diagnostic.file === "main.c" ? (
        <button type="button" className="link" onClick={() => onJumpTo(diagnostic.line, diagnostic.column)}>
          {location}
        </button>
      ) : (
        <span>{location}</span>
      )}
      <span className={`severity severity-${diagnostic.severity}`}>{diagnostic.severity}</span>
      <code>{diagnostic.message}</code>
      {diagnostic.explanation ? <div className="explanation">{diagnostic.explanation}</div> : null}
    </li>
  );
}

export function ResultPanel({ problemId, toolchainState, toolchainSummary, onJudge, onCancel, onJumpTo, notice }: ResultPanelProps) {
  const starting = useJudgeStore((state) => state.starting);
  const taskId = useJudgeStore((state) => state.taskId);
  const taskProblemId = useJudgeStore((state) => state.problemId);
  const phase = useJudgeStore((state) => state.phase);
  const events = useJudgeStore((state) => state.events);
  const restoredReport = useJudgeStore((state) => state.lastReport);
  const restoredSummary = useJudgeStore((state) => state.restoredSummary);
  const error = useJudgeStore((state) => state.error);
  // 运行中任务或上次报告属于别的题：不在本页展示（多题路由后 judgeStore 是全局的）。
  const foreign = taskId !== null && taskProblemId !== null && taskProblemId !== problemId;
  const lastReport = restoredReport?.problemId === problemId ? restoredReport : null;
  const running = !foreign && isJudgeRunning({ taskId, phase });
  // 历史摘要只在既无完整报告也不在运行时显示；新任务一开始（start 成功）store 已清掉它。
  const summary = !lastReport && !running && restoredSummary?.problemId === problemId ? restoredSummary : null;
  const ready = toolchainState === "ready";
  const cases = lastReport?.caseResults ?? (foreign ? [] : events.flatMap((event) => (event.type === "CaseFinished" ? [event.caseResult] : [])));

  const stageLabel = !running
    ? null
    : phase === "cancelling"
      ? "正在取消…"
      : phase === "running"
        ? `正在运行用例（已完成 ${cases.length}）`
        : "正在编译…";

  return (
    <section className="panel result-panel" aria-label="运行结果">
      <header className="panel-header">
        <div className="actions">
          <button type="button" data-judge="RUN" disabled={!ready || running || starting} onClick={() => onJudge("RUN")} title={ready ? "运行全部公开用例" : toolchainSummary}>
            运行
          </button>
          <button type="button" data-judge="SUBMIT" className="primary" disabled={!ready || running || starting} onClick={() => onJudge("SUBMIT")} title={ready ? "提交：运行全部用例，首个失败即停" : toolchainSummary}>
            提交
          </button>
          <button type="button" disabled={!running || phase === "cancelling"} onClick={onCancel}>
            取消
          </button>
        </div>
        {stageLabel ? <span className="stage" role="status">{stageLabel}</span> : null}
        {lastReport ? (
          <span className={`status status-${STATUS_CLASS[lastReport.status]}`} role="status">
            {taskStatusName(lastReport.status)}
            <span className="muted"> · {lastReport.mode === "RUN" ? "运行" : "提交"} · {formatDuration(lastReport.durationMs)}</span>
          </span>
        ) : null}
      </header>

      {!ready ? (
        toolchainState === "corrupt" ? (
          // INS-003：损坏只禁用判题，阅读 / 编辑 / 测验照常；修复入口在设置页。
          <div className="notice muted toolchain-corrupt" role="status">
            {toolchainSummary}（运行/提交不可用）。修复方法见「设置 → 工具链」。
          </div>
        ) : (
          <div className="notice muted" role="status">{toolchainSummary}（运行/提交不可用）</div>
        )
      ) : null}
      {summary ? (
        <section className="history-summary" data-summary="history" aria-label="上次提交摘要">
          <div className="summary-rows">
            <span className={`status status-${STATUS_CLASS[summary.status]}`} data-summary-status={summary.status}>
              {taskStatusName(summary.status)}
            </span>
            <span className="muted">
              · {summary.mode === "RUN" ? "运行" : "提交"} · {formatDuration(summary.durationMs)} · {formatDateTime(summary.createdAt)}
            </span>
            {summary.failedCaseNumber !== null ? <span className="muted"> · 首个失败用例 #{summary.failedCaseNumber}</span> : null}
          </div>
          <div className="muted">这是上次会话留下的提交摘要；逐用例详情只在当次会话可见，重新运行 / 提交可再看完整结果。</div>
        </section>
      ) : null}
      {notice ? <div className="error" role="alert">{notice.message}</div> : null}
      {error ? (
        <div className="error" role="alert">
          {error.message}
          {error.code === "TASK_IN_PROGRESS" ? "（可先取消当前任务）" : ""}
        </div>
      ) : null}

      {lastReport?.status === "SYSTEM_ERROR" ? (
        <div className="system-error" role="alert">
          判题系统错误：{lastReport.systemErrorMessage ?? "未知错误"}
          <span className="muted">（{lastReport.systemErrorCode ?? "UNKNOWN"}）</span>
        </div>
      ) : null}

      {lastReport && lastReport.compileDiagnostics.length > 0 ? (
        <>
          <h3>编译诊断{lastReport.compileExitCode !== null ? `（编译器退出码 ${lastReport.compileExitCode}）` : ""}</h3>
          <ol className="diagnostics">
            {lastReport.compileDiagnostics.map((diagnostic, index) => (
              <DiagnosticItem key={`${diagnostic.file}:${diagnostic.line}:${diagnostic.column}:${index}`} diagnostic={diagnostic} onJumpTo={onJumpTo} />
            ))}
          </ol>
          {lastReport.compileDiagnosticsTruncated ? (
            <div className="muted">诊断过多已截断，原始 {formatBytes(lastReport.compileDiagnosticsOriginalBytes)}。</div>
          ) : null}
        </>
      ) : null}

      {cases.length > 0 ? (
        <table className="results">
          <thead>
            <tr>
              <th>用例</th>
              <th>结果</th>
              <th>耗时</th>
              <th>详情</th>
            </tr>
          </thead>
          <tbody>
            {cases.map((result) => (
              <CaseRow key={result.caseNumber} result={result} />
            ))}
          </tbody>
        </table>
      ) : null}
      {running ? <div className="muted">任务 {taskId}</div> : null}
    </section>
  );
}
