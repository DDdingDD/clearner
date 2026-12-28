/**
 * 练习列表 / 当前题面 / 参考解答 / 重置 的状态（PRB-001～005、RST-007/008）。
 *
 * - 列表筛选直接透传给 `list_problems`，由后端过滤；前端不做二次筛选（PRB-002）；
 * - 提示逐级展开（PRB-005）：一次只多显示一条，切换题目后归零；
 * - 参考解答与重置都是「先确认、后请求」：`request*` 只进入 `confirming`，网关调用只发生在 `confirm*`。
 */

import { create } from "zustand";

import { toIpcError, type IpcError } from "../gateways/ipc";
import type {
  ProblemDetail,
  ProblemFilter,
  ProblemListItem,
  ResetCodeResult,
  Solution,
  UserContext,
} from "../gateways/types";

export type LoadStatus = "idle" | "loading" | "ready" | "failed";

export interface ProblemDeps {
  list(userContext: UserContext, filter: ProblemFilter): Promise<ProblemListItem[]>;
  get(userContext: UserContext, problemId: string): Promise<ProblemDetail>;
  solution(userContext: UserContext, problemId: string): Promise<Solution>;
  reset(userContext: UserContext, problemId: string, generation: number): Promise<ResetCodeResult>;
}

interface ProblemStoreState {
  deps: ProblemDeps;
  filter: ProblemFilter;
  items: ProblemListItem[];
  listStatus: LoadStatus;
  listError: IpcError | null;
  /** 当前题面；离开工作区时清空。 */
  detail: ProblemDetail | null;
  detailStatus: LoadStatus;
  detailError: IpcError | null;
  revealedHints: number;
  solution: Solution | null;
  solutionStatus: LoadStatus | "confirming";
  solutionError: IpcError | null;
  resetStatus: "idle" | "confirming" | "loading" | "failed";
  resetError: IpcError | null;
  configure(deps: ProblemDeps): void;
  setFilter(filter: ProblemFilter): void;
  load(userContext: UserContext): Promise<void>;
  loadDetail(userContext: UserContext, problemId: string): Promise<void>;
  clearDetail(): void;
  revealHint(): void;
  requestSolution(): void;
  cancelSolution(): void;
  confirmSolution(userContext: UserContext): Promise<Solution | null>;
  requestReset(): void;
  cancelReset(): void;
  confirmReset(userContext: UserContext, problemId: string, generation: number): Promise<ResetCodeResult | null>;
  /** 回到初始状态（切换用户 / 测试）。 */
  reset(): void;
}

const INITIAL_FILTER: ProblemFilter = {};

function unconfigured(): never {
  throw new Error("problemStore 未配置网关");
}

export const useProblemStore = create<ProblemStoreState>()((set, get) => {
  // 请求序号：筛选 / 切换题目很快连续发生时，只采纳最后一次请求的结果。
  let listSeq = 0;
  let detailSeq = 0;

  return {
    deps: {
      list: async () => unconfigured(),
      get: async () => unconfigured(),
      solution: async () => unconfigured(),
      reset: async () => unconfigured(),
    },
    filter: INITIAL_FILTER,
    items: [],
    listStatus: "idle",
    listError: null,
    detail: null,
    detailStatus: "idle",
    detailError: null,
    revealedHints: 0,
    solution: null,
    solutionStatus: "idle",
    solutionError: null,
    resetStatus: "idle",
    resetError: null,

    configure: (deps) => set({ deps }),

    setFilter: (filter) => set({ filter }),

    load: async (userContext) => {
      const seq = ++listSeq;
      set({ listStatus: "loading", listError: null });
      try {
        const items = await get().deps.list(userContext, get().filter);
        if (seq === listSeq) {
          set({ items, listStatus: "ready" });
        }
      } catch (error) {
        if (seq === listSeq) {
          set({ listStatus: "failed", listError: toIpcError(error) });
        }
      }
    },

    loadDetail: async (userContext, problemId) => {
      const seq = ++detailSeq;
      set({
        detailStatus: "loading",
        detailError: null,
        revealedHints: 0,
        solution: null,
        solutionStatus: "idle",
        solutionError: null,
      });
      try {
        const detail = await get().deps.get(userContext, problemId);
        if (seq === detailSeq) {
          set({ detail, detailStatus: "ready" });
        }
      } catch (error) {
        if (seq === detailSeq) {
          set({ detailStatus: "failed", detailError: toIpcError(error) });
        }
      }
    },

    clearDetail: () => {
      detailSeq += 1;
      set({
        detail: null,
        detailStatus: "idle",
        detailError: null,
        revealedHints: 0,
        solution: null,
        solutionStatus: "idle",
        solutionError: null,
        resetStatus: "idle",
        resetError: null,
      });
    },

    revealHint: () =>
      set((state) => ({
        revealedHints: Math.min(state.revealedHints + 1, state.detail?.hints.length ?? 0),
      })),

    requestSolution: () => set({ solutionStatus: "confirming", solutionError: null }),
    cancelSolution: () => set({ solutionStatus: "idle" }),

    // 只有经 `requestSolution` 进入 confirming 后才调用网关：二次确认不只是 UI 装饰。
    confirmSolution: async (userContext) => {
      const { detail, solutionStatus } = get();
      if (!detail || solutionStatus !== "confirming") {
        return null;
      }
      set({ solutionStatus: "loading" });
      try {
        const solution = await get().deps.solution(userContext, detail.problemId);
        set({ solution, solutionStatus: "ready" });
        return solution;
      } catch (error) {
        set({ solutionStatus: "failed", solutionError: toIpcError(error) });
        return null;
      }
    },

    requestReset: () => set({ resetStatus: "confirming", resetError: null }),
    cancelReset: () => set({ resetStatus: "idle" }),

    confirmReset: async (userContext, problemId, generation) => {
      if (get().resetStatus !== "confirming") {
        return null;
      }
      set({ resetStatus: "loading" });
      try {
        const result = await get().deps.reset(userContext, problemId, generation);
        set({ resetStatus: "idle", resetError: null });
        return result;
      } catch (error) {
        set({ resetStatus: "failed", resetError: toIpcError(error) });
        return null;
      }
    },

    reset: () => {
      listSeq += 1;
      detailSeq += 1;
      set({
        filter: INITIAL_FILTER,
        items: [],
        listStatus: "idle",
        listError: null,
        detail: null,
        detailStatus: "idle",
        detailError: null,
        revealedHints: 0,
        solution: null,
        solutionStatus: "idle",
        solutionError: null,
        resetStatus: "idle",
        resetError: null,
      });
    },
  };
});
