/**
 * 启动状态（架构 §9.1、§11.4）：`get_boot_context` 决定进建档页还是工作区；
 * 工具链状态随后由 `toolchain-status` 事件异步更新。
 *
 * 切换用户 / 清空进度（1c）都返回完整 `BootContext`：`applyBootContext` 与首次启动、
 * `SESSION_EXPIRED` 后的 `refresh` 共用一条路，页面随 `sessionId` 变化由 `Root` 重载。
 */

import { create } from "zustand";

import { gateways, toIpcError, type IpcError } from "../gateways";
import type { BootContext, ToolchainStatus, UserContext, UserSummary } from "../gateways/types";

export type BootStatus = "booting" | "ready" | "failed";

interface BootStoreState {
  status: BootStatus;
  context: BootContext | null;
  toolchain: ToolchainStatus;
  error: IpcError | null;
  load(): Promise<void>;
  createUser(displayName: string): Promise<UserSummary>;
  /** 用后端返回的上下文整体替换（新 `sessionId` 在内）；工具链状态一并更新。 */
  applyBootContext(context: BootContext): void;
  /** 会话失效后的重新拉取：失败保留现有上下文，下次操作仍会收到 `SESSION_EXPIRED` 再触发。 */
  refresh(): Promise<void>;
  /** 切换当前用户（USR-005）；`USER_SWITCH_BLOCKED` 等错误原样抛出，当前上下文不变。 */
  switchUser(userId: string): Promise<BootContext>;
  /** 清空当前用户的学习进度（DAT-003/004）；调用方负责双重确认。 */
  clearProgress(): Promise<BootContext>;
  setToolchain(status: ToolchainStatus): void;
}

const INITIAL_TOOLCHAIN: ToolchainStatus = { state: "checking", summary: "正在检测编译器…", dir: null };

const CONTEXT_STATE = (context: BootContext): Pick<BootStoreState, "status" | "context" | "toolchain" | "error"> => ({
  status: "ready",
  context,
  toolchain: context.toolchain,
  error: null,
});

/** 切换 / 清空命令都要求当前会话上下文；未建档时是前端流程错误，不是后端错误码。 */
function requireContext(context: BootContext | null): UserContext {
  if (!context?.user) {
    throw new Error("尚未建档，不能切换用户或清空进度");
  }
  return { userId: context.user.userId, sessionId: context.sessionId };
}

export const useBootStore = create<BootStoreState>()((set, get) => ({
  status: "booting",
  context: null,
  toolchain: INITIAL_TOOLCHAIN,
  error: null,

  load: async () => {
    try {
      const context = await gateways.boot.context();
      set(CONTEXT_STATE(context));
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

  applyBootContext: (context) => set(CONTEXT_STATE(context)),

  refresh: async () => {
    try {
      const context = await gateways.boot.context();
      set(CONTEXT_STATE(context));
    } catch (error) {
      set({ error: toIpcError(error) });
    }
  },

  switchUser: async (userId) => {
    const next = await gateways.user.switch(requireContext(get().context), userId);
    set(CONTEXT_STATE(next));
    return next;
  },

  clearProgress: async () => {
    const next = await gateways.progress.clearLearningProgress(requireContext(get().context));
    set(CONTEXT_STATE(next));
    return next;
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
