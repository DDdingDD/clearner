import { beforeEach, describe, expect, it, vi } from "vitest";

import { gateways } from "../gateways";
import type { BootContext } from "../gateways/types";
import { useBootStore } from "./bootStore";

vi.mock("../gateways", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../gateways")>();
  return {
    ...actual,
    gateways: {
      ...actual.gateways,
      boot: { ...actual.gateways.boot, context: vi.fn(), verifyToolchain: vi.fn() },
      user: { ...actual.gateways.user, switch: vi.fn() },
      progress: { ...actual.gateways.progress, clearLearningProgress: vi.fn() },
    },
  };
});

const TOOLCHAIN = {
  state: "ready",
  summary: "编译器就绪",
  dir: "C:/toolchain/ucrt64",
  progress: null,
  verified: null,
  detail: null,
} as const;

function context(userId: string, sessionId: string): BootContext {
  return {
    sessionId,
    user: userId === "" ? null : { userId, displayName: `用户 ${userId}` },
    needsProfile: userId === "",
    dataDir: "C:/data",
    appVersion: "0.1.0",
    contentVersion: "2026.12",
    toolchain: { ...TOOLCHAIN },
    lastShutdownClean: true,
    startupWarnings: [],
  };
}

const ALICE = context("u1", "s1");
const BOB = context("u2", "s2");

describe("bootStore（切换用户 / 清空进度 / 会话失效刷新）", () => {
  beforeEach(() => {
    useBootStore.getState().applyBootContext(ALICE);
    vi.mocked(gateways.user.switch).mockReset();
    vi.mocked(gateways.progress.clearLearningProgress).mockReset();
    vi.mocked(gateways.boot.context).mockReset();
  });

  it("switch_user 用返回的完整上下文替换当前上下文（新 sessionId、用户、工具链）", async () => {
    vi.mocked(gateways.user.switch).mockResolvedValue(BOB);
    const returned = await useBootStore.getState().switchUser("u2");
    expect(returned).toBe(BOB);
    const state = useBootStore.getState();
    expect(state.context).toBe(BOB);
    expect(state.context?.sessionId).toBe("s2");
    expect(state.toolchain).toEqual(BOB.toolchain);
    expect(state.error).toBeNull();
    expect(gateways.user.switch).toHaveBeenCalledWith({ userId: "u1", sessionId: "s1" }, "u2");
  });

  it("USER_SWITCH_BLOCKED 原样抛出，当前上下文不变", async () => {
    vi.mocked(gateways.user.switch).mockRejectedValue({ code: "USER_SWITCH_BLOCKED", message: "判题进行中", retryable: true });
    await expect(useBootStore.getState().switchUser("u2")).rejects.toMatchObject({ code: "USER_SWITCH_BLOCKED" });
    expect(useBootStore.getState().context).toBe(ALICE);
    expect(useBootStore.getState().toolchain).toEqual(ALICE.toolchain);
  });

  it("clear_progress 同样整体替换上下文", async () => {
    const cleared: BootContext = { ...ALICE, sessionId: "s3" };
    vi.mocked(gateways.progress.clearLearningProgress).mockResolvedValue(cleared);
    await useBootStore.getState().clearProgress();
    expect(useBootStore.getState().context).toBe(cleared);
    expect(gateways.progress.clearLearningProgress).toHaveBeenCalledWith({ userId: "u1", sessionId: "s1" });
  });

  it("未建档时切换 / 清空是前端流程错误，不发命令", async () => {
    useBootStore.getState().applyBootContext(context("", "s0"));
    await expect(useBootStore.getState().switchUser("u2")).rejects.toThrow();
    await expect(useBootStore.getState().clearProgress()).rejects.toThrow();
    expect(gateways.user.switch).not.toHaveBeenCalled();
    expect(gateways.progress.clearLearningProgress).not.toHaveBeenCalled();
  });

  it("refresh 成功替换上下文；失败保留现有上下文只记错误", async () => {
    vi.mocked(gateways.boot.context).mockResolvedValueOnce(BOB).mockRejectedValueOnce({ code: "INTERNAL_ERROR", message: "x", retryable: true });
    await useBootStore.getState().refresh();
    expect(useBootStore.getState().context).toBe(BOB);

    await useBootStore.getState().refresh();
    const state = useBootStore.getState();
    expect(state.status).toBe("ready");
    expect(state.context).toBe(BOB);
    expect(state.error?.code).toBe("INTERNAL_ERROR");
  });

  it("verifyToolchain 用返回的最终状态收口（事件途中已推进过进度）", async () => {
    const corrupt: BootContext["toolchain"] = {
      state: "corrupt",
      summary: "GCC 工具链完整性校验未通过",
      dir: "C:/toolchain/ucrt64",
      progress: null,
      verified: null,
      detail: {
        stage: "full",
        reason: null,
        missing: [],
        unreadable: [],
        sizeMismatch: [],
        hashMismatch: ["bin/cc1.exe"],
        truncated: false,
      },
    };
    vi.mocked(gateways.boot.verifyToolchain).mockResolvedValueOnce(corrupt);
    useBootStore.getState().setToolchain({ ...TOOLCHAIN, state: "checking", progress: { done: 1, total: 2 } });
    const returned = await useBootStore.getState().verifyToolchain();
    expect(returned).toBe(corrupt);
    expect(useBootStore.getState().toolchain).toBe(corrupt);
  });
});
