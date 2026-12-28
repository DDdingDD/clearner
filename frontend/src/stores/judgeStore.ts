/**
 * 判题会话状态（架构 §8.4、§9.2）：事件驱动 UI。
 *
 * - 只接收当前 `taskId` 的事件，并按 `sequence` 去重/保证单调；
 * - 终态以 `JudgeFinished.finalReport` 为准；`JudgeFailed` 只是先行的系统错误提示；
 * - 重连/刷新后用 `get_current_judge` 兜底恢复 `lastReport`。
 */

import { create } from "zustand";

import { toIpcError, type IpcError } from "../gateways/ipc";
import type {
  CancelOutcome,
  CurrentJudge,
  JudgeEvent,
  JudgeMode,
  JudgeReport,
  StartJudgeRequest,
  StartJudgeResult,
  TaskPhase,
  UserContext,
} from "../gateways/types";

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
      });
      return result;
    } catch (error) {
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
        set({ phase: "cancelling" });
      }
      return outcome;
    } catch (error) {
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

  reset: () =>
    set({
      starting: false,
      taskId: null,
      problemId: null,
      mode: null,
      phase: null,
      events: [],
      lastReport: null,
      error: null,
    }),
}));

/** 有任务在跑（终态后 `phase` 为 null）。 */
export function isJudgeRunning(state: Pick<JudgeStoreState, "taskId" | "phase">): boolean {
  return state.taskId !== null && state.phase !== null;
}
