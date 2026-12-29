/**
 * 学习路径状态（LRN-001～014；架构 §9.1）：整棵树与推荐项由后端从进度派生，前端只展示。
 *
 * - 每次 `/` 挂载都重新拉取（判题 AC、标记已读之后状态会变），旧树保留并置 `refreshing`，
 *   页面不闪空白；
 * - 请求序号守卫：连续刷新只采纳最后一次响应。
 */

import { create } from "zustand";

import { toIpcError, type IpcError } from "../gateways/ipc";
import type { LearningPath, UserContext } from "../gateways/types";
import type { LoadStatus } from "./problemStore";

export interface LearningDeps {
  getLearningPath(userContext: UserContext): Promise<LearningPath>;
}

interface LearningStoreState {
  deps: LearningDeps;
  status: LoadStatus;
  path: LearningPath | null;
  /** 已有旧树时的后台刷新。 */
  refreshing: boolean;
  error: IpcError | null;
  configure(deps: LearningDeps): void;
  load(userContext: UserContext): Promise<void>;
  /** 回到初始状态（切换用户 / 测试）。 */
  reset(): void;
}

function unconfigured(): never {
  throw new Error("learningStore 未配置网关");
}

const INITIAL_PATH: Pick<LearningStoreState, "status" | "path" | "refreshing" | "error"> = {
  status: "idle",
  path: null,
  refreshing: false,
  error: null,
};

export const useLearningStore = create<LearningStoreState>()((set, get) => {
  let loadSeq = 0;

  return {
    deps: {
      getLearningPath: async () => unconfigured(),
    },
    ...INITIAL_PATH,

    configure: (deps) => set({ deps }),

    load: async (userContext) => {
      const seq = ++loadSeq;
      const refreshing = get().path !== null;
      set(refreshing ? { refreshing: true, error: null } : { status: "loading", error: null });
      try {
        const path = await get().deps.getLearningPath(userContext);
        if (seq === loadSeq) {
          set({ path, status: "ready", refreshing: false, error: null });
        }
      } catch (error) {
        // 刷新失败保留旧树，错误由页面提示；首次失败才是 failed。
        if (seq !== loadSeq) {
          return;
        }
        const ipcError = toIpcError(error);
        if (refreshing) {
          set({ refreshing: false, error: ipcError });
        } else {
          set({ status: "failed", refreshing: false, error: ipcError });
        }
      }
    },

    reset: () => {
      loadSeq += 1;
      set({ ...INITIAL_PATH });
    },
  };
});
