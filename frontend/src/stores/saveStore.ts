/**
 * 保存队列（SRS 7.3、SAV-001~004；架构 §7.3 末段、§8.2）。
 *
 * - 每题一条串行队列：同一时刻只有一个保存在途，后续修改合并为最新文本；
 * - 入队瞬间冻结 `UserContext{userId, sessionId}` 与 generation/revision，之后重新绑定不影响已入队的保存；
 * - `STALE_REVISION` / `STALE_GENERATION` → `needsReload`（不是系统故障，需用户刷新编辑器），
 *   其余失败 → `failed`（可重试，下一次保存成功即恢复）；
 * - `flush(problemId)` / `flushAll()` 等待队列清空，最近一次失败则抛出 `IpcError`，
 *   运行/提交与关闭握手据此阻止（SAV-004）；`flushAll` 先逐个 `await` 页面级刷盘钩子
 *   （编辑器去抖、教程阅读位置），钩子失败同样算刷盘失败。
 */

import { create } from "zustand";

import { toIpcError, type IpcError } from "../gateways/ipc";
import type { CodeRow, SaveCodeRequest, UserContext } from "../gateways/types";
import { notifySessionExpired } from "../lib/session";

export type SaveState = "idle" | "saving" | "saved" | "failed" | "needsReload";

export interface SaveDeps {
  save(userContext: UserContext, request: SaveCodeRequest): Promise<CodeRow>;
}

/** 供 React 使用的只读快照。 */
export interface SaveSnapshot {
  state: SaveState;
  error: IpcError | null;
  generation: number;
  revision: number;
}

interface PendingSave {
  source: string;
  userContext: UserContext;
  generation: number;
  revision: number;
}

interface Entry {
  userContext: UserContext;
  generation: number;
  revision: number;
  state: SaveState;
  error: IpcError | null;
  pending: PendingSave | null;
  chain: Promise<void> | null;
}

interface SaveStoreState {
  /** problemId → 快照；变更时替换对象以触发订阅。 */
  snapshots: Record<string, SaveSnapshot>;
  configure(deps: SaveDeps): void;
  /**
   * 页面级刷盘钩子（编辑器的去抖 → 入队、教程阅读位置写回）：`flushAll` 按注册顺序
   * 逐个 `await`，再等待队列清空。返回取消注册函数；关闭握手与路由离开都依赖它把
   * 尚在去抖中的内容送出去。钩子抛出视为刷盘失败（需要「失败不阻止」的调用方自行捕获）。
   */
  registerFlushHook(hook: () => void | Promise<void>): () => void;
  bind(problemId: string, userContext: UserContext, generation: number, revision: number): void;
  /** 由 `AutosaveController.onSave` 调用；永不抛出，失败记在快照里。 */
  enqueue(problemId: string, source: string): void;
  /** 等待该题队列清空；最近一次失败则抛出。 */
  flush(problemId: string): Promise<void>;
  /** 按题目绑定顺序逐题 flush；任一失败在全部等待完后抛出第一个错误。 */
  flushAll(): Promise<void>;
  /** 判题前保存已由后端完成：推进版本号，避免本地再保存同一文本。 */
  adopt(problemId: string, row: CodeRow): void;
  /** 丢弃全部队列与快照（切换用户 / 测试）。在途保存会被放弃观察，但不取消。 */
  reset(): void;
}

const STALE_CODES = new Set(["STALE_REVISION", "STALE_GENERATION"]);

export const useSaveStore = create<SaveStoreState>()((set, get) => {
  let deps: SaveDeps | null = null;
  const entries = new Map<string, Entry>();
  const flushHooks = new Set<() => void | Promise<void>>();

  const publish = (problemId: string, patch: Partial<SaveSnapshot>) => {
    set((state) => {
      const previous = state.snapshots[problemId] ?? {
        state: "idle" as SaveState,
        error: null,
        generation: 0,
        revision: 0,
      };
      return { snapshots: { ...state.snapshots, [problemId]: { ...previous, ...patch } } };
    });
  };

  const snapshotOf = (problemId: string): SaveSnapshot =>
    get().snapshots[problemId] ?? { state: "idle", error: null, generation: 0, revision: 0 };

  const setState = (problemId: string, state: SaveState) => publish(problemId, { state });

  /** 串行 drain：循环直到没有待保存文本。 */
  const drain = async (problemId: string): Promise<void> => {
    const entry = entries.get(problemId);
    if (!entry || !deps) {
      return;
    }
    while (entry.pending) {
      const item = entry.pending;
      entry.pending = null;
      setState(problemId, "saving");
      try {
        const row = await deps.save(item.userContext, {
          problemId,
          source: item.source,
          generation: item.generation,
          revision: item.revision,
        });
        entry.generation = row.generation;
        entry.revision = row.revision;
        entry.error = null;
        publish(problemId, {
          error: null,
          generation: row.generation,
          revision: row.revision,
          state: entry.pending ? "saving" : "saved",
        });
      } catch (error) {
        const ipcError = toIpcError(error);
        // 旧会话的保存在切换 / 清空后回来就是 SESSION_EXPIRED：交给集中处理刷新上下文。
        notifySessionExpired(ipcError);
        entry.error = ipcError;
        // 失败后丢弃待保存文本：陈旧版本需要用户刷新，其它错误等待下一次修改再试。
        entry.pending = null;
        setState(problemId, STALE_CODES.has(ipcError.code) ? "needsReload" : "failed");
        publish(problemId, { error: ipcError });
        return;
      }
    }
  };

  const flushEntry = async (problemId: string): Promise<void> => {
    const entry = entries.get(problemId);
    if (entry?.chain) {
      await entry.chain;
    }
    const snapshot = snapshotOf(problemId);
    if (snapshot.error) {
      throw snapshot.error;
    }
  };

  return {
    snapshots: {},

    configure: (next) => {
      deps = next;
    },

    registerFlushHook: (hook) => {
      flushHooks.add(hook);
      return () => {
        flushHooks.delete(hook);
      };
    },

    bind: (problemId, userContext, generation, revision) => {
      const existing = entries.get(problemId);
      if (existing?.chain) {
        // 已有保存在途：只更新后续入队使用的上下文，不动在途请求（入队时已冻结）。
        Object.assign(existing, { userContext, generation, revision });
      } else {
        entries.set(problemId, {
          userContext,
          generation,
          revision,
          state: "idle",
          error: null,
          pending: null,
          chain: null,
        });
      }
      publish(problemId, { state: "idle", error: null, generation, revision });
    },

    enqueue: (problemId, source) => {
      const entry = entries.get(problemId);
      if (!entry) {
        return;
      }
      entry.pending = {
        source,
        userContext: { ...entry.userContext },
        generation: entry.generation,
        revision: entry.revision,
      };
      if (!entry.chain) {
        // 以微任务启动，保证同一个事件循环内的多次 enqueue 合并后再发请求。
        entry.chain = Promise.resolve()
          .then(() => drain(problemId))
          .finally(() => {
            entry.chain = null;
          });
      }
    },

    flush: flushEntry,

    flushAll: async () => {
      // 先让各页面把去抖中的文本 / 阅读位置送出去（异步钩子逐个等待），再等待队列；
      // 顺序不能反，否则会漏掉最后的修改。
      let firstError: IpcError | null = null;
      for (const hook of flushHooks) {
        try {
          await hook();
        } catch (error) {
          firstError ??= toIpcError(error);
        }
      }
      for (const problemId of entries.keys()) {
        try {
          await flushEntry(problemId);
        } catch (error) {
          firstError ??= toIpcError(error);
        }
      }
      if (firstError) {
        throw firstError;
      }
    },

    adopt: (problemId, row) => {
      const entry = entries.get(problemId);
      if (entry) {
        entry.generation = row.generation;
        entry.revision = row.revision;
      }
      publish(problemId, { generation: row.generation, revision: row.revision });
    },

    reset: () => {
      for (const entry of entries.values()) {
        entry.pending = null;
      }
      entries.clear();
      set({ snapshots: {} });
    },
  };
});
