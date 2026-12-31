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
describe("local-gateway（阶段 1b 命令）", () => {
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

describe("local-gateway（阶段 1c 新增命令）", () => {
  it("用户切换 / 清空进度 / 许可 / 测验命令：命令名与平铺参数对齐 commands.rs", async () => {
    const calls: Array<[string, Record<string, unknown> | undefined]> = [];
    const call: Invoke = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push([cmd, args]);
      return RESPONSES_1C[cmd] as T;
    };
    const gateways = createGateways(call);
    const answers = { q1: ["a"], q2: ["a", "b"] };

    await gateways.user.list(CTX);
    await gateways.user.switch(CTX, "u2");
    await gateways.progress.clearLearningProgress(CTX);
    await gateways.progress.getThirdPartyNotices();
    await gateways.progress.getLicenseText("webview2", "Microsoft Edge WebView2 Fixed Version Runtime", "159.0.4402.78");
    await gateways.quiz.getQuiz(CTX, "intro-c-quiz");
    await gateways.quiz.submitQuiz(CTX, "intro-c-quiz", "client-1", answers);
    await gateways.quiz.getQuizHistory(CTX, "intro-c-quiz");
    await gateways.quiz.getQuizResult(CTX, "attempt-1");
    await gateways.quiz.saveQuizDraft(CTX, "intro-c-quiz", answers);

    expect(calls.map(([cmd]) => cmd)).toEqual([
      "list_users",
      "switch_user",
      "clear_progress",
      "get_third_party_notices",
      "get_license_text",
      "get_quiz",
      "submit_quiz",
      "get_quiz_history",
      "get_quiz_result",
      "save_quiz_draft",
    ]);
    expect(calls[0]?.[1]).toEqual({ userContext: CTX });
    expect(calls[1]?.[1]).toEqual({ userContext: CTX, userId: "u2" });
    expect(calls[2]?.[1]).toEqual({ userContext: CTX });
    // 许可清单与用户无关：不带任何参数
    expect(calls[3]?.[1]).toBeUndefined();
    // 许可全文（阶段 2b）：组 / 名 / 版本平铺，不带 userContext
    expect(calls[4]?.[1]).toEqual({
      group: "webview2",
      name: "Microsoft Edge WebView2 Fixed Version Runtime",
      version: "159.0.4402.78",
    });
    expect(calls[5]?.[1]).toEqual({ userContext: CTX, quizId: "intro-c-quiz" });
    expect(calls[6]?.[1]).toEqual({ userContext: CTX, quizId: "intro-c-quiz", clientAttemptId: "client-1", answers });
    expect(calls[7]?.[1]).toEqual({ userContext: CTX, quizId: "intro-c-quiz" });
    expect(calls[8]?.[1]).toEqual({ userContext: CTX, attemptId: "attempt-1" });
    expect(calls[9]?.[1]).toEqual({ userContext: CTX, quizId: "intro-c-quiz", answers });
  });
});

const RESPONSES_1C: Record<string, unknown> = {
  list_users: [],
  switch_user: { sessionId: "s2", user: { userId: "u2", displayName: "乙" }, needsProfile: false },
  clear_progress: { sessionId: "s3", user: { userId: "u1", displayName: "甲" }, needsProfile: false },
  get_third_party_notices: { available: false, text: null, appVersion: "0.1.0", contentVersion: "2026.12", toolchain: [], rust: [], npm: [], webview2: [] },
  get_license_text: { textId: "webview2-license-txt-6f8faeb6", fileName: "webview2-license.txt", text: "===== MICROSOFT EDGE WEBVIEW2 RUNTIME (FIXED VERSION) - LICENSE TERMS (en-US) =====\n…" },
  get_quiz: { quizId: "intro-c-quiz", questions: [], draft: null },
  submit_quiz: { attemptId: "attempt-1", questions: [] },
  get_quiz_history: [],
  get_quiz_result: null,
  save_quiz_draft: null,
};
