import { beforeEach, describe, expect, it, vi } from "vitest";

import type { OperationError } from "../gateways/types";
import type { CodeRow, SaveCodeRequest, UserContext } from "../gateways/types";
import { useSaveStore } from "./saveStore";

const CTX_A: UserContext = { userId: "u1", sessionId: "s-a" };
const CTX_B: UserContext = { userId: "u1", sessionId: "s-b" };

interface Deferred<T> {
  promise: Promise<T>;
  resolve(value: T): void;
  reject(error: unknown): void;
}

function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

/** 冲刷微任务链（drain 由 Promise.resolve().then 启动）。 */
const tick = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

function row(problemId: string, revision: number): CodeRow {
  return {
    problemId,
    generation: 1,
    revision,
    codePath: `C:/data/users/u1/code/${problemId}/main.c`,
    contentVersion: "2026.12",
    updatedAt: "2026-12-28T00:00:00Z",
  };
}

function operationError(code: OperationError["code"]): OperationError {
  return { code, message: `模拟 ${code}`, retryable: false, detail: { simulated: true } };
}

describe("saveStore", () => {
  beforeEach(() => {
    useSaveStore.getState().reset();
  });

  it("同题串行：第二次保存在第一次完成后才开始，且只保存最新文本", async () => {
    const first = deferred<CodeRow>();
    const second = deferred<CodeRow>();
    const sources: string[] = [];
    let calls = 0;
    const save = vi.fn((_ctx: UserContext, request: SaveCodeRequest) => {
      calls += 1;
      sources.push(request.source);
      return calls === 1 ? first.promise : second.promise;
    });
    const store = useSaveStore.getState();
    store.configure({ save });
    store.bind("serial", CTX_A, 1, 0);

    store.enqueue("serial", "v1");
    store.enqueue("serial", "v1-merged");
    await tick();
    // 同一事件循环内的两次修改合并为一次保存。
    expect(save).toHaveBeenCalledTimes(1);
    expect(sources).toEqual(["v1-merged"]);
    expect(useSaveStore.getState().snapshots["serial"]?.state).toBe("saving");

    store.enqueue("serial", "v2");
    store.enqueue("serial", "v3");
    expect(save).toHaveBeenCalledTimes(1);

    first.resolve(row("serial", 1));
    await tick();
    expect(save).toHaveBeenCalledTimes(2);
    expect(sources).toEqual(["v1-merged", "v3"]);
    expect(useSaveStore.getState().snapshots["serial"]?.state).toBe("saving");

    second.resolve(row("serial", 2));
    await store.flush("serial");
    const snapshot = useSaveStore.getState().snapshots["serial"];
    expect(snapshot?.state).toBe("saved");
    expect(snapshot?.revision).toBe(2);
  });

  it("入队瞬间冻结 UserContext，之后重新绑定不影响已入队的保存", async () => {
    const first = deferred<CodeRow>();
    const second = deferred<CodeRow>();
    const contexts: UserContext[] = [];
    let calls = 0;
    const save = vi.fn((ctx: UserContext) => {
      calls += 1;
      contexts.push(ctx);
      return calls === 1 ? first.promise : second.promise;
    });
    const store = useSaveStore.getState();
    store.configure({ save });
    store.bind("freeze", CTX_A, 1, 0);

    store.enqueue("freeze", "v1");
    await tick();
    store.enqueue("freeze", "v2");
    store.bind("freeze", CTX_B, 1, 0);

    first.resolve(row("freeze", 1));
    second.resolve(row("freeze", 2));
    await store.flush("freeze");
    expect(contexts).toEqual([CTX_A, CTX_A]);
  });

  it("STALE_REVISION → needsReload，flush 抛出同一错误，且不再自动重试", async () => {
    const save = vi.fn(async () => {
      throw operationError("STALE_REVISION");
    });
    const store = useSaveStore.getState();
    store.configure({ save });
    store.bind("stale", CTX_A, 1, 5);

    store.enqueue("stale", "v1");
    await expect(store.flush("stale")).rejects.toMatchObject({ code: "STALE_REVISION" });
    const snapshot = useSaveStore.getState().snapshots["stale"];
    expect(snapshot?.state).toBe("needsReload");
    expect(snapshot?.revision).toBe(5);
    expect(save).toHaveBeenCalledTimes(1);
  });

  it("可重试失败 → failed；下一次修改保存成功后恢复 saved 并清除错误", async () => {
    let fail = true;
    const save = vi.fn(async (_ctx: UserContext, request: SaveCodeRequest) => {
      if (fail) {
        throw operationError("SAVE_FAILED");
      }
      return row(request.problemId, request.revision + 1);
    });
    const store = useSaveStore.getState();
    store.configure({ save });
    store.bind("retry", CTX_A, 1, 0);

    store.enqueue("retry", "v1");
    await expect(store.flush("retry")).rejects.toMatchObject({ code: "SAVE_FAILED" });
    expect(useSaveStore.getState().snapshots["retry"]?.state).toBe("failed");

    fail = false;
    store.enqueue("retry", "v2");
    await store.flush("retry");
    const snapshot = useSaveStore.getState().snapshots["retry"];
    expect(snapshot?.state).toBe("saved");
    expect(snapshot?.error).toBeNull();
    expect(snapshot?.revision).toBe(1);
  });

  it("不同题目各自串行可并发；flushAll 等待全部完成，任一失败则抛出第一个错误", async () => {
    const order: string[] = [];
    const gates = new Map<string, Deferred<CodeRow>>();
    const save = vi.fn((_ctx: UserContext, request: SaveCodeRequest) => {
      order.push(request.problemId);
      const gate = deferred<CodeRow>();
      gates.set(request.problemId, gate);
      return gate.promise;
    });
    const store = useSaveStore.getState();
    store.configure({ save });
    store.bind("all-1", CTX_A, 1, 0);
    store.bind("all-2", CTX_A, 1, 0);
    store.bind("all-3", CTX_A, 1, 0);

    store.enqueue("all-1", "a");
    store.enqueue("all-2", "b");
    await tick();
    // 两题各自一条队列，互不阻塞；启动顺序即绑定顺序。
    expect(order).toEqual(["all-1", "all-2"]);

    const pending = store.flushAll();
    // 先挂上断言，避免 flushAll 在后续 tick 中先拒绝而触发 unhandled rejection。
    const rejection = expect(pending).rejects.toMatchObject({ code: "DISK_FULL" });
    gates.get("all-1")?.resolve(row("all-1", 1));
    gates.get("all-2")?.reject(operationError("DISK_FULL"));
    await tick();
    store.enqueue("all-3", "c");
    await tick();
    expect(order).toEqual(["all-1", "all-2", "all-3"]);

    gates.get("all-3")?.resolve(row("all-3", 1));
    await rejection;
    expect(useSaveStore.getState().snapshots["all-3"]?.state).toBe("saved");
  });

  it("adopt 推进 revision，后续保存携带新的 revision", async () => {
    const revisions: number[] = [];
    const save = vi.fn(async (_ctx: UserContext, request: SaveCodeRequest) => {
      revisions.push(request.revision);
      return row(request.problemId, request.revision + 1);
    });
    const store = useSaveStore.getState();
    store.configure({ save });
    store.bind("adopt", CTX_A, 1, 0);
    store.adopt("adopt", row("adopt", 7));

    store.enqueue("adopt", "after-judge");
    await store.flush("adopt");
    expect(revisions).toEqual([7]);
    expect(useSaveStore.getState().snapshots["adopt"]?.revision).toBe(8);
  });

  it("flushAll 先等待异步刷盘钩子（教程阅读位置一类的写回），再等待队列清空", async () => {
    const sources: string[] = [];
    const save = vi.fn(async (_ctx: UserContext, request: SaveCodeRequest) => {
      sources.push(request.source);
      return row(request.problemId, 1);
    });
    const store = useSaveStore.getState();
    store.configure({ save });
    store.bind("hooked", CTX_A, 1, 0);
    // 钩子在异步等待之后才把最后的文本入队：flushAll 必须等它，而不是先去等空队列。
    const unregister = store.registerFlushHook(async () => {
      await tick();
      store.enqueue("hooked", "late");
    });

    await store.flushAll();
    expect(sources).toEqual(["late"]);
    expect(useSaveStore.getState().snapshots["hooked"]?.state).toBe("saved");

    unregister();
    store.enqueue("hooked", "after-unregister");
    await store.flushAll();
    expect(sources).toEqual(["late", "after-unregister"]);
  });

  it("刷盘钩子失败同样算 flushAll 失败；取消注册后不再调用", async () => {
    const hook = vi.fn(async () => {
      throw operationError("DISK_FULL");
    });
    const store = useSaveStore.getState();
    store.configure({ save: vi.fn() });
    const unregister = store.registerFlushHook(hook);

    await expect(store.flushAll()).rejects.toMatchObject({ code: "DISK_FULL" });
    expect(hook).toHaveBeenCalledTimes(1);

    unregister();
    await store.flushAll();
    expect(hook).toHaveBeenCalledTimes(1);
  });
});
