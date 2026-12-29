import { beforeEach, describe, expect, it, vi } from "vitest";

import type { UserContext } from "../gateways/types";
import { FONT_DEFAULT, FONT_MAX, FONT_MIN, clampFontSize, type SettingsDeps, useSettingsStore } from "./settingsStore";

const CTX: UserContext = { userId: "u1", sessionId: "s1" };

function configure(getSettings: SettingsDeps["getSettings"], updateSettings: SettingsDeps["updateSettings"]) {
  useSettingsStore.getState().configure({ getSettings, updateSettings });
}

describe("clampFontSize", () => {
  it("夹到 [12, 28] 并取整；非有限值回默认（EDT-003）", () => {
    expect(FONT_MIN).toBe(12);
    expect(FONT_MAX).toBe(28);
    expect(FONT_DEFAULT).toBe(15);
    expect(clampFontSize(8)).toBe(12);
    expect(clampFontSize(40)).toBe(28);
    expect(clampFontSize(15.6)).toBe(16);
    expect(clampFontSize(Number.NaN)).toBe(FONT_DEFAULT);
    expect(clampFontSize(Number.POSITIVE_INFINITY)).toBe(FONT_DEFAULT);
  });
});

describe("settingsStore", () => {
  beforeEach(() => {
    useSettingsStore.getState().reset();
  });

  it("load 取后端字号；失败记 failed 与 IpcError", async () => {
    const getSettings = vi
      .fn()
      .mockResolvedValueOnce({ fontSize: 18 })
      .mockRejectedValueOnce({ code: "SESSION_EXPIRED", message: "会话过期", retryable: false });
    configure(getSettings, vi.fn());

    expect(useSettingsStore.getState().fontSize).toBe(FONT_DEFAULT);
    await useSettingsStore.getState().load(CTX);
    expect(useSettingsStore.getState().status).toBe("ready");
    expect(useSettingsStore.getState().fontSize).toBe(18);

    await useSettingsStore.getState().load(CTX);
    expect(useSettingsStore.getState().status).toBe("failed");
    expect(useSettingsStore.getState().error?.code).toBe("SESSION_EXPIRED");
  });

  it("setFontSize 乐观更新、成功采用后端值；相同值不再发请求", async () => {
    let resolve!: (value: { fontSize: number }) => void;
    const updateSettings = vi.fn<SettingsDeps["updateSettings"]>(
      () => new Promise<{ fontSize: number }>((r) => (resolve = r)),
    );
    configure(vi.fn(async () => ({ fontSize: 15 })), updateSettings);
    await useSettingsStore.getState().load(CTX);

    const pending = useSettingsStore.getState().setFontSize(CTX, 16);
    expect(useSettingsStore.getState().fontSize).toBe(16);
    expect(updateSettings).toHaveBeenCalledTimes(1);
    expect(updateSettings.mock.calls[0]?.[1]).toEqual({ fontSize: 16 });

    resolve({ fontSize: 16 });
    expect(await pending).toBe(true);
    expect(useSettingsStore.getState().fontSize).toBe(16);

    expect(await useSettingsStore.getState().setFontSize(CTX, 16)).toBe(true);
    expect(updateSettings).toHaveBeenCalledTimes(1);
  });

  it("失败回滚到请求前的字号并记 IpcError；期间有新请求时不回滚", async () => {
    const gates: Array<(value: { fontSize: number }) => void> = [];
    const rejecters: Array<((error: unknown) => void)> = [];
    const updateSettings = vi.fn<SettingsDeps["updateSettings"]>(
      () => new Promise<{ fontSize: number }>((r, j) => { gates.push(r); rejecters.push(j); }),
    );
    configure(vi.fn(async () => ({ fontSize: 15 })), updateSettings);
    await useSettingsStore.getState().load(CTX);

    const first = useSettingsStore.getState().setFontSize(CTX, 20);
    rejecters[0]?.({ code: "INTERNAL_ERROR", message: "invalid-font-size", retryable: false });
    expect(await first).toBe(false);
    expect(useSettingsStore.getState().fontSize).toBe(15);
    expect(useSettingsStore.getState().error?.code).toBe("INTERNAL_ERROR");

    const second = useSettingsStore.getState().setFontSize(CTX, 18);
    const third = useSettingsStore.getState().setFontSize(CTX, 22);
    rejecters[1]?.({ code: "INTERNAL_ERROR", message: "boom", retryable: false });
    expect(await second).toBe(false);
    expect(useSettingsStore.getState().fontSize).toBe(22);
    gates[2]?.({ fontSize: 22 });
    expect(await third).toBe(true);
    expect(useSettingsStore.getState().fontSize).toBe(22);
    expect(useSettingsStore.getState().error).toBeNull();
  });

  it("越界值先夹再发；未加载前即使等于默认值也会写", async () => {
    const updateSettings = vi.fn(async (_ctx: UserContext, patch: { fontSize?: number }) => ({
      fontSize: patch.fontSize ?? FONT_DEFAULT,
    }));
    configure(vi.fn(), updateSettings);

    expect(await useSettingsStore.getState().setFontSize(CTX, 99)).toBe(true);
    expect(updateSettings.mock.calls[0]?.[1]).toEqual({ fontSize: 28 });
    expect(useSettingsStore.getState().fontSize).toBe(28);

    useSettingsStore.getState().reset();
    expect(await useSettingsStore.getState().setFontSize(CTX, FONT_DEFAULT)).toBe(true);
    expect(updateSettings.mock.calls[1]?.[1]).toEqual({ fontSize: 15 });
  });
});
