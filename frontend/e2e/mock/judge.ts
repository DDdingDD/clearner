/**
 * 判题事件脚本（架构 §8.4、§9.2；judge-core 的 mock 版）：
 * `JudgeStarted` → `JudgeStageChanged(SAVING)` → `(COMPILING)` → `(RUNNING)` → `CaseFinished`… → `JudgeFinished`，
 * 序号单调递增；RUN 只跑公开用例，SUBMIT 首个失败即停。结果由源码标记决定：
 * 含 `EXPECT_CE` → 编译错误；`EXPECT_TLE` → 第 2 个用例超时；`EXPECT_AC` → 全部通过；否则第 1 个用例 WA。
 * `judge-active` 场景下事件停在第一个用例之后，任务永不结束，直到 `cancel_judge`。
 */

import type { CaseResult, CompileDiagnostic, JudgeEvent, JudgeReport, TaskStatus } from "../../src/gateways/types";
import type { EventBus } from "./bus";
import { CONTENT_VERSION, findProblem, type MockProblem } from "./content";
import type { ActiveTask, MockState } from "./state";
import { now, persist } from "./state";

export type PlannedOutcome = "AC" | "WA" | "TLE" | "CE";

const delay = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

export function planOutcome(source: string): PlannedOutcome {
  if (source.includes("EXPECT_CE")) {
    return "CE";
  }
  if (source.includes("EXPECT_TLE")) {
    return "TLE";
  }
  if (source.includes("EXPECT_AC")) {
    return "AC";
  }
  return "WA";
}

/** 对联合类型逐成员 Omit（直接写 `Omit<JudgeEvent, …>` 会塌成各事件的公共字段）。 */
type DistributiveOmit<T, K extends PropertyKey> = T extends unknown ? Omit<T, K> : never;

function emit(state: MockState, bus: EventBus, task: ActiveTask, event: DistributiveOmit<JudgeEvent, "taskId" | "sequence">): void {
  task.sequence += 1;
  const full = { ...event, taskId: task.taskId, sequence: task.sequence } as JudgeEvent;
  state.judgeEvents.push({ taskId: task.taskId, sequence: task.sequence, type: full.type });
  bus.emit("judge-event", full);
}

/** 公开用例带 I/O 字段，隐藏用例只有编号 / 状态 / 耗时（架构 §8.3）。 */
function caseResult(number: number, input: string, expected: string, isPublic: boolean, outcome: PlannedOutcome, failHere: boolean): CaseResult {
  const base = { caseNumber: number, isPublic, durationMs: 12, truncated: false, stdoutOriginalBytes: 0, stderrOriginalBytes: 0 };
  if (!failHere || outcome === "AC") {
    return { ...base, status: "PASSED", ...(isPublic ? { stdout: expected, stderr: "" } : {}) };
  }
  if (outcome === "TLE") {
    return { ...base, status: "TLE", durationMs: 2000, limitEventAtMs: 2000, hint: "超过用例时间上限", ...(isPublic ? { stdout: "", stderr: "" } : {}) };
  }
  return {
    ...base,
    status: "WA",
    ...(isPublic
      ? {
          input,
          expected,
          stdout: "0\n",
          stderr: "",
          firstDiff: { line: 1, column: 1, expectedLine: expected.split("\n")[0] ?? "", actualLine: "0" },
        }
      : {}),
  };
}

function reportOf(task: ActiveTask, problem: MockProblem, status: TaskStatus, compileExitCode: number | null, diagnostics: CompileDiagnostic[]): JudgeReport {
  const finishedAt = now();
  const firstFailure = task.caseResults.find((result) => result.status !== "PASSED" && result.status !== "SKIPPED");
  const limit = task.caseResults.find((result) => result.limitEventAtMs !== undefined);
  return {
    protocolVersion: 1,
    taskId: task.taskId,
    userId: task.userId,
    problemId: problem.problemId,
    contentVersion: CONTENT_VERSION,
    mode: task.mode,
    status,
    failedCaseNumber: firstFailure?.caseNumber ?? null,
    limitEventAtMs: limit?.limitEventAtMs ?? null,
    compileExitCode,
    compileDiagnostics: diagnostics,
    compileDiagnosticsTruncated: false,
    compileDiagnosticsOriginalBytes: 0,
    caseResults: [...task.caseResults],
    persisted: true,
    systemErrorCode: null,
    systemErrorMessage: null,
    startedAt: task.startedAt,
    finishedAt,
    durationMs: Math.max(1, Date.parse(finishedAt) - Date.parse(task.startedAt)),
  };
}

/** 收尾：会话内保留完整报告，落库摘要，`last_task_id` / 完成事实按 JDG-009 写入。 */
function finish(state: MockState, bus: EventBus, task: ActiveTask, problem: MockProblem, report: JudgeReport): void {
  emit(state, bus, task, { type: "JudgeFinished", finalReport: report });
  const user = state.users.find((entry) => entry.user.userId === task.userId);
  if (user) {
    const progress = user.progress[problem.problemId] ?? { completedContentVersion: null, lastTaskId: null };
    progress.lastTaskId = task.taskId;
    if (task.mode === "SUBMIT" && report.status === "AC") {
      progress.completedContentVersion = CONTENT_VERSION;
    }
    user.progress[problem.problemId] = progress;
  }
  state.summaries[task.taskId] = {
    userId: task.userId,
    summary: {
      taskId: task.taskId,
      problemId: problem.problemId,
      contentVersion: CONTENT_VERSION,
      mode: task.mode,
      status: report.status,
      failedCaseNumber: report.failedCaseNumber,
      limitEventAtMs: report.limitEventAtMs,
      durationMs: report.durationMs,
      createdAt: report.finishedAt,
    },
  };
  state.sessionReports[task.taskId] = report;
  state.sessionLastTaskId = task.taskId;
  state.activeTask = null;
  persist(state);
}

/** 调用方已校验会话 / 版本并保存源码；这里建任务并在后台跑事件脚本。 */
export function beginJudge(
  state: MockState,
  bus: EventBus,
  task: Omit<ActiveTask, "sequence" | "caseResults">,
  problem: MockProblem,
  source: string,
): string {
  const active: ActiveTask = { ...task, sequence: 0, caseResults: [] };
  state.activeTask = active;
  void runScript(state, bus, active, problem, planOutcome(source));
  return active.taskId;
}

async function runScript(state: MockState, bus: EventBus, task: ActiveTask, problem: MockProblem, outcome: PlannedOutcome): Promise<void> {
  const alive = () => state.activeTask === task;
  await delay(40);
  if (!alive()) {
    return;
  }
  emit(state, bus, task, { type: "JudgeStarted", mode: task.mode });
  emit(state, bus, task, { type: "JudgeStageChanged", stage: "SAVING" });
  emit(state, bus, task, { type: "JudgeStageChanged", stage: "COMPILING" });
  await delay(80);
  if (!alive()) {
    return;
  }
  if (outcome === "CE") {
    const diagnostics: CompileDiagnostic[] = [
      {
        file: "main.c",
        line: 2,
        column: 5,
        severity: "error",
        message: "expected ';' before 'return'",
        raw: "main.c:2:5: error: expected ';' before 'return'",
        explanation: "上一行末尾缺少分号。",
      },
    ];
    finish(state, bus, task, problem, reportOf(task, problem, "CE", 1, diagnostics));
    return;
  }
  task.phase = "running";
  emit(state, bus, task, { type: "JudgeStageChanged", stage: "RUNNING" });
  const cases = task.mode === "RUN" ? problem.cases.filter((entry) => entry.isPublic) : problem.cases;
  for (const [index, entry] of cases.entries()) {
    await delay(60);
    if (!alive()) {
      return;
    }
    const failHere = (outcome === "WA" && index === 0) || (outcome === "TLE" && index === 1);
    const result = caseResult(index + 1, entry.input, entry.expected, entry.isPublic, outcome, failHere);
    task.caseResults.push(result);
    emit(state, bus, task, { type: "CaseFinished", caseResult: result });
    if (state.scenario === "judge-active" && task.caseResults.length >= 1) {
      return;
    }
    if (task.mode === "SUBMIT" && failHere) {
      break;
    }
  }
  if (!alive()) {
    return;
  }
  const status: TaskStatus = outcome === "AC" ? (task.mode === "SUBMIT" ? "AC" : "PUBLIC_PASSED") : outcome;
  finish(state, bus, task, problem, reportOf(task, problem, status, 0, []));
}

/** 取消：用已完成的用例发一份 `CANCELLED` 报告收尾（`CANCELLED` 是任务状态，用例状态不变）。 */
export function cancelJudge(state: MockState, bus: EventBus, taskId: string): "cancelled" | "notRunning" {
  const task = state.activeTask;
  if (!task || task.taskId !== taskId) {
    return "notRunning";
  }
  task.phase = "cancelling";
  const problem = findProblem(task.problemId);
  if (problem) {
    finish(state, bus, task, problem, reportOf(task, problem, "CANCELLED", 0, []));
  } else {
    state.activeTask = null;
  }
  return "cancelled";
}
