/**
 * 教程正文与阅读进度（LRN-004/010/011；架构 §9.1）：按 tutorialId 存放，互不影响。
 *
 * - `load` 读 `get_tutorial`（正文 + 标题锚点 + 已读 + 最近位置）；
 * - `markRead` / `savePosition` 是两次独立的写：已读只升不降由后端保证，
 *   阅读位置「与本地已写值相同就不发」，避免滚动时反复请求；
 * - 写失败不阻止导航，错误留在条目里由页面提示。
 */

import { create } from "zustand";

import { toIpcError, type IpcError } from "../gateways/ipc";
import type {
  TutorialDetail,
  TutorialProgressResult,
  TutorialProgressUpdate,
  UserContext,
} from "../gateways/types";
import { notifySessionExpired } from "../lib/session";
import type { LoadStatus } from "./problemStore";

export interface TutorialDeps {
  getTutorial(userContext: UserContext, tutorialId: string): Promise<TutorialDetail>;
  saveReadingPosition(
    userContext: UserContext,
    tutorialId: string,
    update: TutorialProgressUpdate,
  ): Promise<TutorialProgressResult>;
}

export interface TutorialEntry {
  status: LoadStatus;
  detail: TutorialDetail | null;
  error: IpcError | null;
  /** 本地视角的已读与最近阅读位置；写成功后推进，与 `detail` 同步。 */
  read: boolean;
  lastAnchor: string | null;
  saving: boolean;
  saveError: IpcError | null;
}

interface TutorialStoreState {
  deps: TutorialDeps;
  /** tutorialId → 条目；变更时替换对象以触发订阅。 */
  tutorials: Record<string, TutorialEntry>;
  configure(deps: TutorialDeps): void;
  load(userContext: UserContext, tutorialId: string): Promise<void>;
  /** 「标记为已读」（LRN-010 b）：已读时不再发请求。返回是否已处于已读状态。 */
  markRead(userContext: UserContext, tutorialId: string): Promise<boolean>;
  /**
   * 写回阅读位置（LRN-011）：与本地已写值相同、或没有可写的位置（null）时不发。
   * 返回是否写入成功；条目未加载时什么都不做。
   */
  savePosition(userContext: UserContext, tutorialId: string, anchorId: string | null): Promise<boolean>;
  /** 回到初始状态（切换用户 / 测试）。 */
  reset(): void;
}

function unconfigured(): never {
  throw new Error("tutorialStore 未配置网关");
}

const IDLE_ENTRY: TutorialEntry = {
  status: "idle",
  detail: null,
  error: null,
  read: false,
  lastAnchor: null,
  saving: false,
  saveError: null,
};

function entryOf(state: TutorialStoreState, tutorialId: string): TutorialEntry {
  return state.tutorials[tutorialId] ?? IDLE_ENTRY;
}

export const useTutorialStore = create<TutorialStoreState>()((set, get) => {
  const loadSeqs = new Map<string, number>();

  const patchEntry = (tutorialId: string, patch: Partial<TutorialEntry>) =>
    set((state) => ({
      tutorials: { ...state.tutorials, [tutorialId]: { ...entryOf(state, tutorialId), ...patch } },
    }));

  /** 统一的写入口：成功后把后端合并结果同步到条目与 detail。 */
  const write = async (
    userContext: UserContext,
    tutorialId: string,
    update: TutorialProgressUpdate,
  ): Promise<boolean> => {
    if (!get().tutorials[tutorialId]) {
      return false;
    }
    patchEntry(tutorialId, { saving: true, saveError: null });
    try {
      const result = await get().deps.saveReadingPosition(userContext, tutorialId, update);
      set((state) => {
        const entry = entryOf(state, tutorialId);
        return {
          tutorials: {
            ...state.tutorials,
            [tutorialId]: {
              ...entry,
              read: result.read,
              lastAnchor: result.lastAnchor,
              saving: false,
              detail: entry.detail
                ? { ...entry.detail, read: result.read, lastAnchor: result.lastAnchor }
                : null,
            },
          },
        };
      });
      return true;
    } catch (error) {
      notifySessionExpired(error);
      patchEntry(tutorialId, { saving: false, saveError: toIpcError(error) });
      return false;
    }
  };

  return {
    deps: {
      getTutorial: async () => unconfigured(),
      saveReadingPosition: async () => unconfigured(),
    },
    tutorials: {},

    configure: (deps) => set({ deps }),

    load: async (userContext, tutorialId) => {
      const seq = (loadSeqs.get(tutorialId) ?? 0) + 1;
      loadSeqs.set(tutorialId, seq);
      patchEntry(tutorialId, { status: "loading", error: null });
      try {
        const detail = await get().deps.getTutorial(userContext, tutorialId);
        if (loadSeqs.get(tutorialId) === seq) {
          patchEntry(tutorialId, {
            detail,
            status: "ready",
            error: null,
            read: detail.read,
            lastAnchor: detail.lastAnchor,
            saving: false,
            saveError: null,
          });
        }
      } catch (error) {
        if (loadSeqs.get(tutorialId) === seq) {
          patchEntry(tutorialId, { status: "failed", error: toIpcError(error) });
        }
      }
    },

    markRead: async (userContext, tutorialId) => {
      if (entryOf(get(), tutorialId).read) {
        return true;
      }
      return write(userContext, tutorialId, { readState: true, anchorId: null });
    },

    savePosition: async (userContext, tutorialId, anchorId) => {
      const entry = get().tutorials[tutorialId];
      if (!entry || anchorId === null || anchorId === entry.lastAnchor) {
        return false;
      }
      return write(userContext, tutorialId, { readState: entry.read, anchorId });
    },

    reset: () => {
      loadSeqs.clear();
      set({ tutorials: {} });
    },
  };
});
