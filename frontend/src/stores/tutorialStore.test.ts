import { beforeEach, describe, expect, it, vi } from "vitest";

import type { TutorialDetail, TutorialProgressResult, UserContext } from "../gateways/types";
import { type TutorialDeps, useTutorialStore } from "./tutorialStore";

const CTX: UserContext = { userId: "u1", sessionId: "s1" };
const TUTORIAL = "printf-and-variables";

function detail(read = false, lastAnchor: string | null = null): TutorialDetail {
  return {
    tutorialId: TUTORIAL,
    lessonId: "variables-output",
    unitId: "intro-c",
    title: "printf 与变量",
    readingMinutes: 8,
    markdown: "## 变量 {#variables}\n\n正文\n\n## 声明 {#declare}\n",
    headings: [
      { level: 2, text: "变量", anchor: "variables" },
      { level: 2, text: "声明", anchor: "declare" },
    ],
    read,
    lastAnchor,
    problems: [],
    contentVersion: "2026.12.1",
  };
}

function result(read: boolean, lastAnchor: string | null): TutorialProgressResult {
  return { tutorialId: TUTORIAL, read, lastAnchor };
}

function configure(getTutorial: TutorialDeps["getTutorial"], saveReadingPosition: TutorialDeps["saveReadingPosition"]) {
  useTutorialStore.getState().configure({ getTutorial, saveReadingPosition });
}

describe("tutorialStore", () => {
  beforeEach(() => {
    useTutorialStore.getState().reset();
  });

  it("load 成功后条目就绪并带已读 / 阅读位置；失败记 IpcError", async () => {
    const getTutorial = vi
      .fn()
      .mockResolvedValueOnce(detail(true, "declare"))
      .mockRejectedValueOnce({ code: "CONTENT_NOT_FOUND", message: "教程不存在", retryable: false });
    configure(getTutorial, vi.fn());

    await useTutorialStore.getState().load(CTX, TUTORIAL);
    const entry = useTutorialStore.getState().tutorials[TUTORIAL];
    expect(entry?.status).toBe("ready");
    expect(entry?.read).toBe(true);
    expect(entry?.lastAnchor).toBe("declare");

    await useTutorialStore.getState().load(CTX, TUTORIAL);
    expect(useTutorialStore.getState().tutorials[TUTORIAL]?.status).toBe("failed");
    expect(useTutorialStore.getState().tutorials[TUTORIAL]?.error?.code).toBe("CONTENT_NOT_FOUND");
  });

  it("markRead 发 {readState: true, anchorId: null}；已读后不再发（LRN-010）", async () => {
    const getTutorial = vi.fn(async () => detail());
    const saveReadingPosition = vi.fn<TutorialDeps["saveReadingPosition"]>(async () => result(true, null));
    configure(getTutorial, saveReadingPosition);
    await useTutorialStore.getState().load(CTX, TUTORIAL);

    expect(await useTutorialStore.getState().markRead(CTX, TUTORIAL)).toBe(true);
    expect(saveReadingPosition).toHaveBeenCalledTimes(1);
    expect(saveReadingPosition.mock.calls[0]?.[2]).toEqual({ readState: true, anchorId: null });
    const entry = useTutorialStore.getState().tutorials[TUTORIAL];
    expect(entry?.read).toBe(true);
    expect(entry?.detail?.read).toBe(true);
    expect(entry?.saving).toBe(false);

    expect(await useTutorialStore.getState().markRead(CTX, TUTORIAL)).toBe(true);
    expect(saveReadingPosition).toHaveBeenCalledTimes(1);
  });

  it("savePosition 与本地位置相同不发；不同则发并推进；失败保留位置与 IpcError（LRN-011）", async () => {
    const getTutorial = vi.fn(async () => detail(false, "variables"));
    const saveReadingPosition = vi
      .fn<TutorialDeps["saveReadingPosition"]>()
      .mockResolvedValueOnce(result(false, "declare"))
      .mockRejectedValueOnce({ code: "INTERNAL_ERROR", message: "shutting-down", retryable: false });
    configure(getTutorial, saveReadingPosition);
    await useTutorialStore.getState().load(CTX, TUTORIAL);

    expect(await useTutorialStore.getState().savePosition(CTX, TUTORIAL, "variables")).toBe(false);
    expect(await useTutorialStore.getState().savePosition(CTX, TUTORIAL, null)).toBe(false);
    expect(saveReadingPosition).not.toHaveBeenCalled();

    expect(await useTutorialStore.getState().savePosition(CTX, TUTORIAL, "declare")).toBe(true);
    expect(saveReadingPosition).toHaveBeenCalledTimes(1);
    expect(saveReadingPosition.mock.calls[0]?.[2]).toEqual({ readState: false, anchorId: "declare" });
    expect(useTutorialStore.getState().tutorials[TUTORIAL]?.lastAnchor).toBe("declare");
    expect(useTutorialStore.getState().tutorials[TUTORIAL]?.detail?.lastAnchor).toBe("declare");

    expect(await useTutorialStore.getState().savePosition(CTX, TUTORIAL, "variables")).toBe(false);
    expect(useTutorialStore.getState().tutorials[TUTORIAL]?.lastAnchor).toBe("declare");
    expect(useTutorialStore.getState().tutorials[TUTORIAL]?.saveError?.code).toBe("INTERNAL_ERROR");
    expect(useTutorialStore.getState().tutorials[TUTORIAL]?.saving).toBe(false);
  });

  it("未加载的教程不写；标记已读失败返回 false 并保留错误", async () => {
    const getTutorial = vi.fn(async () => detail());
    const saveReadingPosition = vi.fn(async () => {
      throw { code: "CONTENT_CORRUPT", message: "unknown-anchor", retryable: false };
    });
    configure(getTutorial, saveReadingPosition);

    expect(await useTutorialStore.getState().savePosition(CTX, "never-loaded", "x")).toBe(false);
    expect(await useTutorialStore.getState().markRead(CTX, "never-loaded")).toBe(false);
    expect(saveReadingPosition).not.toHaveBeenCalled();

    await useTutorialStore.getState().load(CTX, TUTORIAL);
    expect(await useTutorialStore.getState().markRead(CTX, TUTORIAL)).toBe(false);
    expect(useTutorialStore.getState().tutorials[TUTORIAL]?.read).toBe(false);
    expect(useTutorialStore.getState().tutorials[TUTORIAL]?.detail?.read).toBe(false);
    expect(useTutorialStore.getState().tutorials[TUTORIAL]?.saveError?.code).toBe("CONTENT_CORRUPT");
  });
});
