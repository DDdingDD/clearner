import { beforeEach, describe, expect, it, vi } from "vitest";

import type {
  CaseResult,
  CancelOutcome,
  JudgeEvent,
  JudgeReport,
  OperationError,
  StartJudgeResult,
  UserContext,
} from "../gateways/types";
import { isJudgeRunning, useJudgeStore, type JudgeDeps } from "./judgeStore";

const CTX: UserContext = { userId: "u1", sessionId: "s1" };

const CASE: CaseResult = {
  caseNumber: 1,
  isPublic: true,
  status: "PASSED",
  durationMs: 12,
  truncated: false,
  stdoutOriginalBytes: 2,
  stderrOriginalBytes: 0,
  input: "1 2\n",
  expected: "3\n",
  stdout: "3\n",
};

function report(taskId: string): JudgeReport {
  return {
    protocolVersion: 1,
    taskId,
    userId: "u1",
    problemId: "sum-two-numbers",
    contentVersion: "2026.12",
    mode: "RUN",
    status: "PUBLIC_PASSED",
    failedCaseNumber: null,
    limitEventAtMs: null,
    compileExitCode: null,
    compileDiagnostics: [],
    compileDiagnosticsTruncated: false,
    compileDiagnosticsOriginalBytes: 0,
    caseResults: [CASE],
    persisted: false,
    systemErrorCode: null,
    systemErrorMessage: null,
    startedAt: "2026-12-28T00:00:00Z",
    finishedAt: "2026-12-28T00:00:01Z",
    durationMs: 1000,
  };
}

function result(taskId: string): StartJudgeResult {
  return {
    taskId,
    mode: "RUN",
    code: {
      problemId: "sum-two-numbers",
      generation: 1,
      revision: 1,
      codePath: "C:/data/main.c",
      contentVersion: "2026.12",
      updatedAt: "2026-12-28T00:00:00Z",
    },
  };
}

function configure(start?: JudgeDeps["start"], cancel?: JudgeDeps["cancel"]) {
  useJudgeStore.getState().configure({
    start: start ?? vi.fn(async () => result("t1")),
    cancel: cancel ?? vi.fn(async (): Promise<CancelOutcome> => "cancelled"),
  });
}

describe("judgeStore", () => {
  beforeEach(() => {
    useJudgeStore.getState().reset();
  });

  it("只接收当前 taskId 的事件，并按 sequence 去重", async () => {
    configure();
    const store = useJudgeStore.getState();
    await store.start(CTX, "RUN", {
      problemId: "sum-two-numbers",
      source: "int main(){}",
      generation: 1,
      revision: 0,
    });
    expect(useJudgeStore.getState().taskId).toBe("t1");
    expect(isJudgeRunning(useJudgeStore.getState())).toBe(true);

    const other: JudgeEvent = {
      type: "JudgeStarted",
      taskId: "t2",
      sequence: 1,
      mode: "RUN",
    };
    useJudgeStore.getState().accept(other);
    expect(useJudgeStore.getState().events).toEqual([]);

    useJudgeStore.getState().accept({
      type: "JudgeStageChanged",
      taskId: "t1",
      sequence: 2,
      stage: "RUNNING",
    });
    useJudgeStore.getState().accept({
      type: "JudgeStageChanged",
      taskId: "t1",
      sequence: 1,
      stage: "COMPILING",
    });
    useJudgeStore.getState().accept({
      type: "JudgeStageChanged",
      taskId: "t1",
      sequence: 2,
      stage: "RUNNING",
    });
    const events = useJudgeStore.getState().events;
    expect(events.map((event) => event.sequence)).toEqual([2]);
    expect(useJudgeStore.getState().phase).toBe("running");
  });

  it("终态以 JudgeFinished.finalReport 为准，之后视为未运行", async () => {
    configure();
    await useJudgeStore.getState().start(CTX, "RUN", {
      problemId: "sum-two-numbers",
      source: "int main(){}",
      generation: 1,
      revision: 0,
    });
    useJudgeStore.getState().accept({
      type: "JudgeFailed",
      taskId: "t1",
      sequence: 3,
      systemErrorCode: "CLEANUP_TIMEOUT",
      message: "取消超时",
    });
    useJudgeStore.getState().accept({
      type: "JudgeFinished",
      taskId: "t1",
      sequence: 4,
      finalReport: report("t1"),
    });
    const state = useJudgeStore.getState();
    expect(state.lastReport?.status).toBe("PUBLIC_PASSED");
    expect(state.phase).toBeNull();
    expect(isJudgeRunning(state)).toBe(false);
    expect(state.events.map((event) => event.type)).toEqual(["JudgeFailed", "JudgeFinished"]);
  });

  it("start 失败（TASK_IN_PROGRESS）时记录错误并保留当前任务", async () => {
    configure();
    await useJudgeStore.getState().start(CTX, "RUN", {
      problemId: "sum-two-numbers",
      source: "int main(){}",
      generation: 1,
      revision: 0,
    });

    const busy: OperationError = {
      code: "TASK_IN_PROGRESS",
      message: "已有判题任务正在进行",
      retryable: true,
    };
    configure(
      vi.fn(async () => {
        throw busy;
      }),
    );
    const outcome = await useJudgeStore.getState().start(CTX, "SUBMIT", {
      problemId: "sum-two-numbers",
      source: "int main(){}",
      generation: 1,
      revision: 0,
    });
    expect(outcome).toBeNull();
    const state = useJudgeStore.getState();
    expect(state.error?.code).toBe("TASK_IN_PROGRESS");
    expect(state.taskId).toBe("t1");
    expect(state.starting).toBe(false);
  });

  it("cancel 后进入 cancelling；restore 只在没有任务时生效", async () => {
    configure();
    const store = useJudgeStore.getState();
    const outcome = await store.cancel(CTX);
    expect(outcome).toBe("notRunning");

    await store.start(CTX, "RUN", {
      problemId: "sum-two-numbers",
      source: "int main(){}",
      generation: 1,
      revision: 0,
    });
    useJudgeStore.getState().restore({
      task: null,
      lastReport: report("old"),
    });
    expect(useJudgeStore.getState().lastReport).toBeNull();

    expect(await useJudgeStore.getState().cancel(CTX)).toBe("cancelled");
    expect(useJudgeStore.getState().phase).toBe("cancelling");
  });

  it("JudgeFinished 先于 cancel 的返回到达时，不把已结束的任务标回「取消中」", async () => {
    configure();
    await useJudgeStore.getState().start(CTX, "RUN", {
      problemId: "sum-two-numbers",
      source: "int main(){}",
      generation: 1,
      revision: 0,
    });
    // 事件与命令是两条通道：终态报告在 cancel 命令返回之前就已送达。
    configure(undefined, vi.fn(async (): Promise<CancelOutcome> => {
      useJudgeStore.getState().accept({
        type: "JudgeFinished",
        taskId: "t1",
        sequence: 2,
        finalReport: { ...report("t1"), status: "CANCELLED" },
      });
      return "cancelled";
    }));
    expect(await useJudgeStore.getState().cancel(CTX)).toBe("cancelled");
    const state = useJudgeStore.getState();
    expect(state.lastReport?.status).toBe("CANCELLED");
    expect(state.phase).toBeNull();
    expect(isJudgeRunning(state)).toBe(false);
  });
});
