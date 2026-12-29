import { beforeEach, describe, expect, it, vi } from "vitest";

import type { LearningPath, RecommendedItem, UnitNode, UserContext } from "../gateways/types";
import { type LearningDeps, useLearningStore } from "./learningStore";

const CTX: UserContext = { userId: "u1", sessionId: "s1" };

function unit(): UnitNode {
  return {
    unitId: "intro-c",
    title: "C 语言入门",
    summary: "第一个程序",
    status: "NOT_STARTED",
    lessons: [
      {
        lessonId: "variables-output",
        title: "变量与输出",
        status: "NOT_STARTED",
        tutorial: {
          tutorialId: "printf-and-variables",
          title: "printf 与变量",
          readingMinutes: 8,
          read: false,
          lastAnchor: null,
        },
        problems: [
          {
            problemId: "hello-again",
            title: "再见",
            unitId: "intro-c",
            lessonId: "variables-output",
            problemType: "LESSON",
            difficulty: "INTRO",
            completed: false,
            contentUpdated: false,
            contentVersion: "2026.12.1",
          },
        ],
      },
    ],
    comprehensiveProblems: [],
    quiz: {
      quizId: "intro-c-quiz",
      title: "入门测验",
      status: "NOT_PASSED",
      lastScore: null,
      bestScore: null,
      totalScore: 100,
      passingScore: 60,
    },
  };
}

/** 推荐项不同即可区分两次响应。 */
function path(recommended: RecommendedItem | null): LearningPath {
  return { units: [unit()], recommendedItem: recommended, allCompleted: recommended === null };
}

describe("learningStore", () => {
  beforeEach(() => {
    useLearningStore.getState().reset();
  });

  it("首次加载 loading → ready；再次加载保留旧树并置 refreshing（LRN-014）", async () => {
    let resolveFirst!: (value: LearningPath) => void;
    let resolveSecond!: (value: LearningPath) => void;
    const getLearningPath = vi
      .fn()
      .mockImplementationOnce(() => new Promise<LearningPath>((resolve) => (resolveFirst = resolve)))
      .mockImplementationOnce(() => new Promise<LearningPath>((resolve) => (resolveSecond = resolve)));
    const store = useLearningStore.getState();
    store.configure({ getLearningPath });

    const first = store.load(CTX);
    expect(useLearningStore.getState().status).toBe("loading");
    expect(useLearningStore.getState().path).toBeNull();
    resolveFirst(path({ type: "LESSON", lessonId: "variables-output" }));
    await first;
    expect(useLearningStore.getState().status).toBe("ready");
    const loaded = useLearningStore.getState().path;

    const second = useLearningStore.getState().load(CTX);
    expect(useLearningStore.getState().refreshing).toBe(true);
    expect(useLearningStore.getState().status).toBe("ready");
    expect(useLearningStore.getState().path).toBe(loaded);
    resolveSecond(path({ type: "COMPREHENSIVE_PROBLEM", problemId: "first-program-summary" }));
    await second;
    expect(useLearningStore.getState().refreshing).toBe(false);
    expect(useLearningStore.getState().path?.recommendedItem).toEqual({
      type: "COMPREHENSIVE_PROBLEM",
      problemId: "first-program-summary",
    });
  });

  it("刷新失败保留旧树并记 IpcError；首次失败才是 failed", async () => {
    const getLearningPath = vi
      .fn<LearningDeps["getLearningPath"]>()
      .mockResolvedValueOnce(path({ type: "QUIZ", quizId: "intro-c-quiz" }))
      .mockRejectedValue({ code: "DB_CORRUPT", message: "数据库损坏", retryable: false });
    const store = useLearningStore.getState();
    store.configure({ getLearningPath });

    await store.load(CTX);
    const loaded = useLearningStore.getState().path;
    await useLearningStore.getState().load(CTX);
    expect(useLearningStore.getState().status).toBe("ready");
    expect(useLearningStore.getState().path).toBe(loaded);
    expect(useLearningStore.getState().error?.code).toBe("DB_CORRUPT");

    useLearningStore.getState().reset();
    await useLearningStore.getState().load(CTX);
    expect(useLearningStore.getState().status).toBe("failed");
    expect(useLearningStore.getState().path).toBeNull();
    expect(useLearningStore.getState().error?.code).toBe("DB_CORRUPT");
  });

  it("连续刷新只采纳最后一次响应", async () => {
    const gates: Array<(value: LearningPath) => void> = [];
    const getLearningPath = vi.fn(
      () => new Promise<LearningPath>((resolve) => gates.push(resolve)),
    );
    const store = useLearningStore.getState();
    store.configure({ getLearningPath });

    const first = store.load(CTX);
    const second = useLearningStore.getState().load(CTX);
    gates[1]?.(path({ type: "LESSON", lessonId: "variables-output" }));
    await second;
    gates[0]?.(path(null));
    await first;
    expect(useLearningStore.getState().path?.recommendedItem).toEqual({
      type: "LESSON",
      lessonId: "variables-output",
    });
    expect(useLearningStore.getState().path?.allCompleted).toBe(false);
  });
});
