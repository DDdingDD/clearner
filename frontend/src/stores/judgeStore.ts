/**
 * 判题会话状态（架构 §8.4、§9.2）：事件驱动 UI。
 *
 * - 只接收当前 `taskId` 的事件，并按 `sequence` 去重/保证单调；
 * - 终态以 `JudgeFinished.finalReport` 为准；`JudgeFailed` 只是先行的系统错误提示；
 * - 重连/刷新后用 `get_current_judge` 兜底恢复 `lastReport`；
 * - 重启后较早的任务只剩摘要：`ProblemDetail.lastTaskId` → `get_judge_result` → `restoreSummary`（JDG-011）。
 */

import { create } from "zustand";

import { toIpcError, type IpcError } from "../gateways/ipc";
import type {
  CancelOutcome,
  CurrentJudge,
  JudgeEvent,
  JudgeMode,
  JudgeReport,
  JudgeResult,
  StartJudgeRequest,
  StartJudgeResult,
  SubmissionSummary,
  TaskPhase,
  UserContext,
} from "../gateways/types";
import { notifySessionExpired } from "../lib/session";

export interface JudgeDeps {
  start(
    userContext: UserContext,
    mode: JudgeMode,
    request: Omit<StartJudgeRequest, "mode">,
  ): Promise<StartJudgeResult>;
  cancel(userContext: UserContext, taskId: string): Promise<CancelOutcome>;
}

interface JudgeStoreState {
  deps: JudgeDeps;
  starting: boolean;
  taskId: string | null;
  problemId: string | null;
  mode: JudgeMode | null;
  phase: TaskPhase | null;
  events: JudgeEvent[];
  lastReport: JudgeReport | null;
  /** 重启后恢复的历史摘要（`get_judge_result` 只剩 `summary` 时）；本会话一旦有报告即清空。 */
  restoredSummary: SubmissionSummary | null;
  /** 最近一次 `start` 的 `OperationError`（如 `TASK_IN_PROGRESS`），由 UI 按 code 提示。 */
  error: IpcError | null;
  configure(deps: JudgeDeps): void;
  start(
    userContext: UserContext,
    mode: JudgeMode,
    request: Omit<StartJudgeRequest, "mode">,
  ): Promise<StartJudgeResult | null>;
  cancel(userContext: UserContext): Promise<CancelOutcome | null>;
  /** `judge-event` 订阅的入口。 */
  accept(event: JudgeEvent): void;
  /** 重连兜底：`get_current_judge` 的结果。 */
  restore(current: CurrentJudge): void;
  /** `get_judge_result` 的结果：有完整报告则当作 `lastReport`，只剩摘要则记 `restoredSummary`。 */
  restoreSummary(result: JudgeResult | null): void;
  /** 回到初始状态（切换用户 / 测试）。 */
  reset(): void;
}

const PHASE_BY_STAGE: Record<string, TaskPhase> = {
  SAVING: "compiling",
  COMPILING: "compiling",
  RUNNING: "running",
};

export const useJudgeStore = create<JudgeStoreState>()((set, get) => ({
  deps: {
    // 占位：App 启动时用真实网关 configure；测试注入假实现。
    start: async () => {
      throw new Error("judgeStore 未配置网关");
    },
    cancel: async () => {
      throw new Error("judgeStore 未配置网关");
    },
  },
  starting: false,
  taskId: null,
  problemId: null,
  mode: null,
  phase: null,
  events: [],
  lastReport: null,
  restoredSummary: null,
  error: null,

  configure: (deps) => set({ deps }),

  start: async (userContext, mode, request) => {
    set({ starting: true, error: null });
    try {
      const result = await get().deps.start(userContext, mode, request);
      set({
        starting: false,
        taskId: result.taskId,
        problemId: request.problemId,
        mode: result.mode,
        phase: "compiling",
        events: [],
        lastReport: null,
        restoredSummary: null,
      });
      return result;
    } catch (error) {
      notifySessionExpired(error);
      set({ starting: false, error: toIpcError(error) });
      return null;
    }
  },

  cancel: async (userContext) => {
    const { taskId } = get();
    if (!taskId) {
      return "notRunning";
    }
    try {
      const outcome = await get().deps.cancel(userContext, taskId);
      if (outcome === "cancelled") {
        // 事件与命令走两条通道：`JudgeFinished` 可能先于 cancel 的返回到达，此时任务已结束，不能再标回「取消中」。
        set((state) => (state.taskId === taskId && state.phase !== null ? { phase: "cancelling" } : {}));
      }
      return outcome;
    } catch (error) {
      notifySessionExpired(error);
      set({ error: toIpcError(error) });
      return null;
    }
  },

  accept: (event) => {
    const state = get();
    if (!state.taskId || event.taskId !== state.taskId) {
      return;
    }
    const lastSequence = state.events.at(-1)?.sequence ?? 0;
    if (event.sequence <= lastSequence) {
      return;
    }
    const patch: Partial<JudgeStoreState> = { events: [...state.events, event] };
    if (event.type === "JudgeStageChanged") {
      patch.phase = PHASE_BY_STAGE[event.stage] ?? state.phase;
    }
    if (event.type === "JudgeFinished") {
      patch.lastReport = event.finalReport;
      patch.phase = null;
    }
    set(patch);
  },

  restore: (current) => {
    const state = get();
    if (state.taskId) {
      return;
    }
    set({
      lastReport: current.lastReport,
      taskId: current.task?.taskId ?? null,
      problemId: current.task?.problemId ?? null,
      mode: current.task?.mode ?? null,
      phase: current.task?.phase ?? null,
    });
  },

  restoreSummary: (result) => {
    if (result?.report) {
      set({ lastReport: result.report, restoredSummary: null });
      return;
    }
    set({ restoredSummary: result?.summary ?? null });
  },

  reset: () =>
    set({
      starting: false,
      taskId: null,
      problemId: null,
      mode: null,
      phase: null,
      events: [],
      lastReport: null,
      restoredSummary: null,
      error: null,
    }),
}));

/** 有任务在跑（终态后 `phase` 为 null）。 */
export function isJudgeRunning(state: Pick<JudgeStoreState, "taskId" | "phase">): boolean {
  return state.taskId !== null && state.phase !== null;
}
