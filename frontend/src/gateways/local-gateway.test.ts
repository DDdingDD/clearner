import { describe, expect, it } from "vitest";

import type { Invoke } from "./ipc";
import { createGateways } from "./local-gateway";

const CTX = { userId: "u1", sessionId: "s1" };

const RESPONSES: Record<string, unknown> = {
  get_learning_path: { units: [], recommendedItem: null, allCompleted: true },
  get_tutorial: { tutorialId: "t", read: false },
  update_tutorial_progress: { tutorialId: "t", read: true, lastAnchor: null },
  get_settings: { fontSize: 15 },
  set_settings: { fontSize: 15 },
};

/** 命令名与平铺参数必须与 `commands.rs` 的签名一字不差，TS 类型系统管不到这里。 */
describe("local-gateway（阶段 1b 新增命令）", () => {
  it("学习路径 / 教程 / 设置命令：命令名与平铺参数对齐 commands.rs", async () => {
    const calls: Array<[string, Record<string, unknown> | undefined]> = [];
    const call: Invoke = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push([cmd, args]);
      return RESPONSES[cmd] as T;
    };
    const gateways = createGateways(call);

    await gateways.learning.getLearningPath(CTX);
    await gateways.tutorial.getTutorial(CTX, "printf-and-variables");
    await gateways.tutorial.saveReadingPosition(CTX, "printf-and-variables", { readState: true, anchorId: null });
    await gateways.tutorial.saveReadingPosition(CTX, "printf-and-variables", { readState: false, anchorId: "types" });
    await gateways.progress.getSettings(CTX);
    await gateways.progress.updateSettings(CTX, {});
    await gateways.progress.updateSettings(CTX, { fontSize: 18 });

    expect(calls.map(([cmd]) => cmd)).toEqual([
      "get_learning_path",
      "get_tutorial",
      "update_tutorial_progress",
      "update_tutorial_progress",
      "get_settings",
      "set_settings",
      "set_settings",
    ]);
    expect(calls[0]?.[1]).toEqual({ userContext: CTX });
    expect(calls[1]?.[1]).toEqual({ userContext: CTX, tutorialId: "printf-and-variables" });
    // anchorId 原样透传：null 表示不动位置，不能被省略或改成 undefined。
    expect(calls[2]?.[1]).toEqual({
      userContext: CTX,
      tutorialId: "printf-and-variables",
      readState: true,
      anchorId: null,
    });
    expect(calls[3]?.[1]).toEqual({
      userContext: CTX,
      tutorialId: "printf-and-variables",
      readState: false,
      anchorId: "types",
    });
    // 省略的键发 null：后端 `Option<u32>` 把 null 当「不改」。
    expect(calls[5]?.[1]).toEqual({ userContext: CTX, fontSize: null });
    expect(calls[6]?.[1]).toEqual({ userContext: CTX, fontSize: 18 });
  });
});
