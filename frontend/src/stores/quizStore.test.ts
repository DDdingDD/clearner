import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { QuizAttemptDetail, QuizAttemptSummary, QuizQuestion, QuizView, UserContext } from "../gateways/types";
import { AUTOSAVE_DELAY_MS } from "../lib/autosave";
import { onSessionExpired } from "../lib/session";
import { toggleOption } from "../lib/quiz-view";
import { type QuizDeps, useQuizStore } from "./quizStore";

const CTX: UserContext = { userId: "u1", sessionId: "s1" };
const QUIZ = "intro-c-quiz";
const VERSION = "2026.12";

const QUESTIONS: QuizQuestion[] = [
  {
    questionId: "q1",
    kind: "SINGLE_CHOICE",
    text: "单选",
    options: [
      { id: "a", text: "甲" },
      { id: "b", text: "乙" },
    ],
    points: 10,
  },
  {
    questionId: "q2",
    kind: "MULTIPLE_CHOICE",
    text: "多选",
    options: [
      { id: "a", text: "甲" },
      { id: "b", text: "乙" },
      { id: "c", text: "丙" },
    ],
    points: 10,
  },
];

function view(draft: QuizView["draft"] = null): QuizView {
  return {
    quizId: QUIZ,
    unitId: "intro-c",
    title: "入门测验",
    instructions: "先读题",
    contentVersion: VERSION,
    totalScore: 20,
    passingScore: 12,
    questions: QUESTIONS,
    draft,
  };
}

function detail(attemptId: string, score: number): QuizAttemptDetail {
  return {
    attemptId,
    quizId: QUIZ,
    contentVersion: VERSION,
    score,
    totalScore: 20,
    passingScore: 12,
    passed: score >= 12,
    submittedAt: "2026-12-29T10:00:00Z",
    questions: [
      { questionId: "q1", kind: "SINGLE_CHOICE", points: 10, earned: score, selected: ["a"], correct: ["a"], explanation: "解析" },
    ],
  };
}

function summary(attemptId: string, score: number): QuizAttemptSummary {
  const { attemptId: id, quizId, contentVersion, totalScore, passed, submittedAt } = detail(attemptId, score);
  return { attemptId: id, quizId, contentVersion, score, totalScore, passed, submittedAt };
}

function configure(overrides: Partial<QuizDeps>) {
  const deps: QuizDeps = {
    getQuiz: vi.fn(async () => view()),
    getQuizHistory: vi.fn(async () => []),
    submitQuiz: vi.fn(async () => detail("attempt-1", 20)),
    getQuizResult: vi.fn(async () => null),
    saveQuizDraft: vi.fn(async () => undefined),
    newAttemptId: vi.fn(() => "client-1"),
    ...overrides,
  };
  useQuizStore.getState().configure(deps);
  return deps;
}

describe("quizStore", () => {
  beforeEach(() => {
    useQuizStore.getState().reset();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("提交成功进入结果态并把成绩插到历史最前（QUIZ-007）", async () => {
    const deps = configure({});
    await useQuizStore.getState().load(CTX, QUIZ);
    useQuizStore.getState().setAnswers(CTX, QUIZ, { q1: ["a"] });
    const result = await useQuizStore.getState().submit(CTX, QUIZ);

    expect(result?.attemptId).toBe("attempt-1");
    const entry = useQuizStore.getState().quizzes[QUIZ];
    expect(entry?.phase).toBe("result");
    expect(entry?.resultStatus).toBe("ready");
    expect(entry?.submitting).toBe(false);
    expect(entry?.history.map((item) => item.attemptId)).toEqual(["attempt-1"]);
    expect(deps.submitQuiz).toHaveBeenCalledWith(CTX, QUIZ, "client-1", { q1: ["a"] });
  });

  it("QUIZ_ATTEMPT_CONFLICT：保留作答、暴露错误码，下一次提交换新的幂等键（QUIZ-009）", async () => {
    const deps = configure({
      submitQuiz: vi
        .fn()
        .mockRejectedValueOnce({ code: "QUIZ_ATTEMPT_CONFLICT", message: "冲突", retryable: false })
        .mockResolvedValueOnce(detail("attempt-2", 10)),
      newAttemptId: vi.fn().mockReturnValueOnce("client-1").mockReturnValueOnce("client-2"),
    });
    await useQuizStore.getState().load(CTX, QUIZ);
    useQuizStore.getState().setAnswers(CTX, QUIZ, { q2: ["a", "b"] });

    expect(await useQuizStore.getState().submit(CTX, QUIZ)).toBeNull();
    const entry = useQuizStore.getState().quizzes[QUIZ];
    expect(entry?.phase).toBe("answering");
    expect(entry?.answers).toEqual({ q2: ["a", "b"] });
    expect(entry?.submitError?.code).toBe("QUIZ_ATTEMPT_CONFLICT");
    expect(entry?.submitting).toBe(false);

    expect(await useQuizStore.getState().submit(CTX, QUIZ)).not.toBeNull();
    expect(vi.mocked(deps.submitQuiz).mock.calls.map((call) => call[2])).toEqual(["client-1", "client-2"]);
  });

  it("存储类失败重试复用同一个 clientAttemptId（QUIZ-009）", async () => {
    const deps = configure({
      submitQuiz: vi
        .fn()
        .mockRejectedValueOnce({ code: "QUIZ_STORAGE_FAILED", message: "数据库忙", retryable: true })
        .mockResolvedValueOnce(detail("attempt-1", 20)),
      newAttemptId: vi.fn(() => "client-1"),
    });
    await useQuizStore.getState().load(CTX, QUIZ);
    useQuizStore.getState().setAnswers(CTX, QUIZ, { q1: ["b"] });

    expect(await useQuizStore.getState().submit(CTX, QUIZ)).toBeNull();
    expect(useQuizStore.getState().quizzes[QUIZ]?.submitError?.code).toBe("QUIZ_STORAGE_FAILED");
    expect(await useQuizStore.getState().submit(CTX, QUIZ)).not.toBeNull();
    expect(vi.mocked(deps.submitQuiz).mock.calls.map((call) => call[2])).toEqual(["client-1", "client-1"]);
  });

  it("改答案后旧幂等键作废", async () => {
    const deps = configure({
      submitQuiz: vi.fn().mockRejectedValueOnce({ code: "QUIZ_STORAGE_FAILED", message: "x", retryable: true }),
      newAttemptId: vi.fn().mockReturnValueOnce("client-1").mockReturnValueOnce("client-2"),
    });
    await useQuizStore.getState().load(CTX, QUIZ);
    useQuizStore.getState().setAnswers(CTX, QUIZ, { q1: ["a"] });
    await useQuizStore.getState().submit(CTX, QUIZ);
    useQuizStore.getState().setAnswers(CTX, QUIZ, { q1: ["b"] });
    await useQuizStore.getState().submit(CTX, QUIZ);
    expect(vi.mocked(deps.submitQuiz).mock.calls.map((call) => call[2])).toEqual(["client-1", "client-2"]);
  });

  it("SESSION_EXPIRED 触发集中处理，其它错误不触发", async () => {
    const expired = vi.fn();
    const off = onSessionExpired(expired);
    try {
      configure({
        submitQuiz: vi
          .fn()
          .mockRejectedValueOnce({ code: "SESSION_EXPIRED", message: "会话失效", retryable: false })
          .mockRejectedValueOnce({ code: "QUIZ_CONTENT_INVALID", message: "答案无效", retryable: false }),
      });
      await useQuizStore.getState().load(CTX, QUIZ);
      useQuizStore.getState().setAnswers(CTX, QUIZ, { q1: ["a"] });
      await useQuizStore.getState().submit(CTX, QUIZ);
      expect(expired).toHaveBeenCalledTimes(1);
      await useQuizStore.getState().submit(CTX, QUIZ);
      expect(expired).toHaveBeenCalledTimes(1);
      expect(useQuizStore.getState().quizzes[QUIZ]?.submitError?.code).toBe("QUIZ_CONTENT_INVALID");
    } finally {
      off();
    }
  });

  it("首次载入用草稿初始化作答；改动去抖写草稿，与已写内容相同不写（QUIZ-011）", async () => {
    vi.useFakeTimers();
    const deps = configure({
      getQuiz: vi.fn(async () => view({ answers: { q1: ["b"], q2: ["a", "c"] }, contentVersion: VERSION })),
    });
    await useQuizStore.getState().load(CTX, QUIZ);
    expect(useQuizStore.getState().quizzes[QUIZ]?.answers).toEqual({ q1: ["b"], q2: ["a", "c"] });

    // 刷新不覆盖本地作答
    await useQuizStore.getState().load(CTX, QUIZ);
    expect(useQuizStore.getState().quizzes[QUIZ]?.answers).toEqual({ q1: ["b"], q2: ["a", "c"] });
    expect(deps.saveQuizDraft).not.toHaveBeenCalled();

    const q2 = QUESTIONS[1]!;
    const changed = toggleOption(useQuizStore.getState().quizzes[QUIZ]!.answers, q2, "b");
    useQuizStore.getState().setAnswers(CTX, QUIZ, changed);
    expect(useQuizStore.getState().quizzes[QUIZ]?.draftSaving).toBe(false);
    await vi.advanceTimersByTimeAsync(AUTOSAVE_DELAY_MS);
    expect(deps.saveQuizDraft).toHaveBeenCalledTimes(1);
    expect(vi.mocked(deps.saveQuizDraft).mock.calls[0]).toEqual([CTX, QUIZ, { q1: ["b"], q2: ["a", "c", "b"] }]);

    // 与最近一次已写内容相同（哪怕换了对象）：不写
    useQuizStore.getState().setAnswers(CTX, QUIZ, { ...changed });
    await vi.advanceTimersByTimeAsync(AUTOSAVE_DELAY_MS);
    expect(deps.saveQuizDraft).toHaveBeenCalledTimes(1);

    // 改回最初的草稿内容：相对「最近已写」仍是变化，要写
    useQuizStore.getState().setAnswers(CTX, QUIZ, toggleOption(changed, q2, "b"));
    await vi.advanceTimersByTimeAsync(AUTOSAVE_DELAY_MS);
    expect(deps.saveQuizDraft).toHaveBeenCalledTimes(2);
    expect(vi.mocked(deps.saveQuizDraft).mock.calls[1]).toEqual([CTX, QUIZ, { q1: ["b"], q2: ["a", "c"] }]);
  });

  it("草稿写失败只记错误，不影响作答；flushDraft 返回 false（QUIZ-011）", async () => {
    configure({ saveQuizDraft: vi.fn(async () => {
      throw { code: "QUIZ_STORAGE_FAILED", message: "数据库忙", retryable: true };
    }) });
    await useQuizStore.getState().load(CTX, QUIZ);
    useQuizStore.getState().setAnswers(CTX, QUIZ, { q1: ["a"] });
    expect(await useQuizStore.getState().flushDraft(CTX, QUIZ)).toBe(false);
    const entry = useQuizStore.getState().quizzes[QUIZ];
    expect(entry?.draftError?.code).toBe("QUIZ_STORAGE_FAILED");
    expect(entry?.answers).toEqual({ q1: ["a"] });
    expect(entry?.draftSaving).toBe(false);
  });

  it("题面尚未就绪时的 flush 不写：空作答不能覆盖已存草稿（QUIZ-011）", async () => {
    const deps = configure({ getQuiz: vi.fn(async () => view({ answers: { q1: ["b"] }, contentVersion: VERSION })) });
    // load 已发出但题面未返回时卸载（StrictMode 重挂、快速离开页面）会触发 flushDraft。
    const pending = useQuizStore.getState().load(CTX, QUIZ);
    expect(await useQuizStore.getState().flushDraft(CTX, QUIZ)).toBe(true);
    expect(deps.saveQuizDraft).not.toHaveBeenCalled();
    await pending;
    expect(useQuizStore.getState().quizzes[QUIZ]?.answers).toEqual({ q1: ["b"] });
  });

  it("历史项可点入结果态；再测一次回到作答并清空作答（QUIZ-008）", async () => {
    const older = summary("attempt-old", 10);
    configure({
      getQuizHistory: vi.fn(async () => [older]),
      getQuizResult: vi.fn(async (_ctx: UserContext, attemptId: string) =>
        attemptId === "attempt-old" ? detail("attempt-old", 10) : null,
      ),
    });
    await useQuizStore.getState().load(CTX, QUIZ);
    expect(useQuizStore.getState().quizzes[QUIZ]?.history).toEqual([older]);

    useQuizStore.getState().setAnswers(CTX, QUIZ, { q1: ["a"] });
    expect(await useQuizStore.getState().openResult(CTX, QUIZ, "attempt-old")).toBe(true);
    const entry = useQuizStore.getState().quizzes[QUIZ];
    expect(entry?.phase).toBe("result");
    expect(entry?.result?.attemptId).toBe("attempt-old");
    // 点入结果态后，作答态的改动被忽略
    useQuizStore.getState().setAnswers(CTX, QUIZ, { q1: ["b"] });
    expect(useQuizStore.getState().quizzes[QUIZ]?.answers).toEqual({ q1: ["a"] });

    useQuizStore.getState().retake(QUIZ);
    const retaken = useQuizStore.getState().quizzes[QUIZ];
    expect(retaken?.phase).toBe("answering");
    expect(retaken?.answers).toEqual({});
    expect(retaken?.result).toBeNull();

    expect(await useQuizStore.getState().openResult(CTX, QUIZ, "missing")).toBe(false);
    expect(useQuizStore.getState().quizzes[QUIZ]?.resultError?.code).toBe("CONTENT_NOT_FOUND");
  });

  it("载入失败分别记录：题面失败 → failed；历史失败不影响题面就绪", async () => {
    configure({
      getQuiz: vi.fn(async () => view()).mockRejectedValueOnce({ code: "CONTENT_NOT_FOUND", message: "测验不存在", retryable: false }),
      getQuizHistory: vi.fn(async () => []).mockRejectedValueOnce({ code: "INTERNAL_ERROR", message: "x", retryable: true }),
    });
    await useQuizStore.getState().load(CTX, QUIZ);
    let entry = useQuizStore.getState().quizzes[QUIZ];
    expect(entry?.status).toBe("failed");
    expect(entry?.error?.code).toBe("CONTENT_NOT_FOUND");
    expect(entry?.historyStatus).toBe("failed");

    configure({
      getQuiz: vi.fn(async () => view()),
      getQuizHistory: vi.fn(async () => []).mockRejectedValueOnce({ code: "INTERNAL_ERROR", message: "x", retryable: true }),
    });
    await useQuizStore.getState().load(CTX, QUIZ);
    entry = useQuizStore.getState().quizzes[QUIZ];
    expect(entry?.status).toBe("ready");
    expect(entry?.view?.quizId).toBe(QUIZ);
    expect(entry?.historyStatus).toBe("failed");
    expect(entry?.history).toEqual([]);
  });
});
