/**
 * 启动状态（架构 §9.1、§11.4）：`get_boot_context` 决定进建档页还是工作区；
 * 工具链状态随后由 `toolchain-status` 事件异步更新。
 */

import { create } from "zustand";

import { gateways } from "../gateways/local-gateway";
import { toIpcError, type IpcError } from "../gateways/ipc";
import type { BootContext, ToolchainStatus, UserContext, UserSummary } from "../gateways/types";

export type BootStatus = "booting" | "ready" | "failed";

interface BootStoreState {
  status: BootStatus;
  context: BootContext | null;
  toolchain: ToolchainStatus;
  error: IpcError | null;
  load(): Promise<void>;
  createUser(displayName: string): Promise<UserSummary>;
  setToolchain(status: ToolchainStatus): void;
}

const INITIAL_TOOLCHAIN: ToolchainStatus = { state: "checking", summary: "正在检测编译器…", dir: null };

export const useBootStore = create<BootStoreState>()((set) => ({
  status: "booting",
  context: null,
  toolchain: INITIAL_TOOLCHAIN,
  error: null,

  load: async () => {
    try {
      const context = await gateways.boot.context();
      set({ status: "ready", context, toolchain: context.toolchain, error: null });
    } catch (error) {
      set({ status: "failed", error: toIpcError(error) });
    }
  },

  createUser: async (displayName) => {
    const user = await gateways.user.create(displayName);
    set((state) => ({
      context: state.context ? { ...state.context, user, needsProfile: false } : state.context,
    }));
    return user;
  },

  setToolchain: (toolchain) => set({ toolchain }),
}));

/** 当前会话的 `UserContext`；未建档时为 null。 */
export function currentUserContext(): UserContext | null {
  const context = useBootStore.getState().context;
  if (!context?.user) {
    return null;
  }
  return { userId: context.user.userId, sessionId: context.sessionId };
}
