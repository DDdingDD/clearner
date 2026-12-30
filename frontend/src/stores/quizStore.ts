/**
 * 测验状态（QUIZ-001～011；架构 §9.1、§9.3）：按 quizId 存放，互不影响。
 *
 * - `load` 并行读 `get_quiz`（题面 + 草稿）与 `get_quiz_history`；首次就绪时用草稿初始化作答；
 * - 作答改动去抖 800 ms 写草稿（QUIZ-011，与自动保存同参数）；提交在同一事务消费草稿，
 *   所以提交前取消待写的草稿、成功后视作「已写」；
 * - 一次提交动作一个 `clientAttemptId`（QUIZ-009 前端一半）：换答案或被后端拒绝即换新 id，
 *   存储 / 传输类失败重试复用，后端据此幂等返回同一份结果；
 * - `phase`：answering ↔ result。结果态来自提交返回或从历史点入（`get_quiz_result`）。
 */

import { create } from "zustand";

import { toIpcError, type IpcError } from "../gateways/ipc";
import type {
  QuizAttemptDetail,
  QuizAttemptSummary,
  QuizAnswers,
  QuizView,
  UserContext,
} from "../gateways/types";
import { AUTOSAVE_DELAY_MS, type TimerHandle } from "../lib/autosave";
import { sanitizeAnswers } from "../lib/quiz-view";
import { notifySessionExpired } from "../lib/session";
import type { LoadStatus } from "./problemStore";

export interface QuizDeps {
  getQuiz(userContext: UserContext, quizId: string): Promise<QuizView>;
  getQuizHistory(userContext: UserContext, quizId: string): Promise<QuizAttemptSummary[]>;
  submitQuiz(
    userContext: UserContext,
    quizId: string,
    clientAttemptId: string,
    answers: QuizAnswers,
  ): Promise<QuizAttemptDetail>;
  getQuizResult(userContext: UserContext, attemptId: string): Promise<QuizAttemptDetail | null>;
  saveQuizDraft(userContext: UserContext, quizId: string, answers: QuizAnswers): Promise<void>;
  /** 幂等键生成器；默认 `crypto.randomUUID()`，测试注入固定值。 */
  newAttemptId?(): string;
}

export type QuizPhase = "answering" | "result";

export interface QuizEntry {
  status: LoadStatus;
  view: QuizView | null;
  error: IpcError | null;
  history: QuizAttemptSummary[];
  historyStatus: LoadStatus;
  phase: QuizPhase;
  /** 本地作答（含恢复的草稿）；每次改动替换对象。 */
  answers: QuizAnswers;
  submitting: boolean;
  submitError: IpcError | null;
  result: QuizAttemptDetail | null;
  resultStatus: LoadStatus;
  resultError: IpcError | null;
  draftSaving: boolean;
  draftError: IpcError | null;
}

interface QuizStoreState {
  deps: QuizDeps;
  /** quizId → 条目；变更时替换对象以触发订阅。 */
  quizzes: Record<string, QuizEntry>;
  configure(deps: QuizDeps): void;
  load(userContext: UserContext, quizId: string): Promise<void>;
  /** 作答改动：替换答案并安排去抖草稿写；结果态或提交中忽略。 */
  setAnswers(userContext: UserContext, quizId: string, answers: QuizAnswers): void;
  /** 立即写待写草稿；没有待写内容视为成功。 */
  flushDraft(userContext: UserContext, quizId: string): Promise<boolean>;
  /** 提交当前作答；成功进入结果态并把成绩插到历史最前。 */
  submit(userContext: UserContext, quizId: string): Promise<QuizAttemptDetail | null>;
  /** 从历史点入某次成绩（QUIZ-008）。 */
  openResult(userContext: UserContext, quizId: string, attemptId: string): Promise<boolean>;
  /** 「再测一次」：回到作答态并清空作答（草稿已在提交时消费）。 */
  retake(quizId: string): void;
  /** 回到初始状态（切换用户 / 测试）。 */
  reset(): void;
}

function unconfigured(): never {
  throw new Error("quizStore 未配置网关");
}

const IDLE_ENTRY: QuizEntry = {
  status: "idle",
  view: null,
  error: null,
  history: [],
  historyStatus: "idle",
  phase: "answering",
  answers: {},
  submitting: false,
  submitError: null,
  result: null,
  resultStatus: "idle",
  resultError: null,
  draftSaving: false,
  draftError: null,
};

/** 与题号 / 选项顺序无关的作答指纹：题目 id 排序、每题选项排序。 */
export function canonicalAnswers(answers: QuizAnswers): string {
  return JSON.stringify(
    Object.entries(answers)
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
      .map(([questionId, selection]) => [questionId, [...selection].sort()]),
  );
}

function summaryOf(detail: QuizAttemptDetail): QuizAttemptSummary {
  return {
    attemptId: detail.attemptId,
    quizId: detail.quizId,
    contentVersion: detail.contentVersion,
    score: detail.score,
    totalScore: detail.totalScore,
    passed: detail.passed,
    submittedAt: detail.submittedAt,
  };
}

/** 失败后仍复用同一幂等键的错误：请求可能已落库（超时 / 存储错误），重试必须拿到同一份结果。 */
const REUSE_ATTEMPT_ID_CODES = new Set(["QUIZ_STORAGE_FAILED", "INTERNAL_ERROR"]);

function entryOf(state: QuizStoreState, quizId: string): QuizEntry {
  return state.quizzes[quizId] ?? IDLE_ENTRY;
}

export const useQuizStore = create<QuizStoreState>()((set, get) => {
  const loadSeqs = new Map<string, number>();
  const resultSeqs = new Map<string, number>();
  const draftTimers = new Map<string, TimerHandle>();
  /** 最近一次已落库（或由草稿恢复）的作答指纹：与之相同就不写。 */
  const writtenDrafts = new Map<string, string>();
  /** 每个测验「当前提交动作」的幂等键。 */
  const attemptIds = new Map<string, string>();

  const patchEntry = (quizId: string, patch: Partial<QuizEntry>) =>
    set((state) => ({
      quizzes: { ...state.quizzes, [quizId]: { ...entryOf(state, quizId), ...patch } },
    }));

  const clearDraftTimer = (quizId: string) => {
    const timer = draftTimers.get(quizId);
    if (timer !== undefined) {
      clearTimeout(timer);
      draftTimers.delete(quizId);
    }
  };

  const writeDraft = async (userContext: UserContext, quizId: string): Promise<boolean> => {
    const entry = get().quizzes[quizId];
    if (!entry || entry.phase !== "answering") {
      return false;
    }
    // 题面未就绪时本地作答还不是用户的真实状态（已存草稿可能尚未恢复），不能拿空作答覆盖它；
    // 此刻没有待写内容，按「无需写」成功返回。
    if (entry.view === null) {
      return true;
    }
    const { answers } = entry;
    const digest = canonicalAnswers(answers);
    if (digest === writtenDrafts.get(quizId)) {
      return true;
    }
    patchEntry(quizId, { draftSaving: true, draftError: null });
    try {
      await get().deps.saveQuizDraft(userContext, quizId, answers);
      writtenDrafts.set(quizId, digest);
      patchEntry(quizId, { draftSaving: false });
      return true;
    } catch (error) {
      notifySessionExpired(error);
      patchEntry(quizId, { draftSaving: false, draftError: toIpcError(error) });
      return false;
    }
  };

  const scheduleDraft = (userContext: UserContext, quizId: string) => {
    clearDraftTimer(quizId);
    const entry = get().quizzes[quizId];
    if (!entry || canonicalAnswers(entry.answers) === writtenDrafts.get(quizId)) {
      return;
    }
    const timer = setTimeout(() => {
      draftTimers.delete(quizId);
      void writeDraft(userContext, quizId);
    }, AUTOSAVE_DELAY_MS);
    draftTimers.set(quizId, timer);
  };

  return {
    deps: {
      getQuiz: async () => unconfigured(),
      getQuizHistory: async () => unconfigured(),
      submitQuiz: async () => unconfigured(),
      getQuizResult: async () => unconfigured(),
      saveQuizDraft: async () => unconfigured(),
    },
    quizzes: {},

    configure: (deps) => set({ deps }),

    load: async (userContext, quizId) => {
      const seq = (loadSeqs.get(quizId) ?? 0) + 1;
      loadSeqs.set(quizId, seq);
      patchEntry(quizId, { status: "loading", error: null, historyStatus: "loading" });
      const results = await Promise.allSettled([
        get().deps.getQuiz(userContext, quizId),
        get().deps.getQuizHistory(userContext, quizId),
      ]);
      if (loadSeqs.get(quizId) !== seq) {
        return;
      }
      const history = results[1];
      const historyPatch: Partial<QuizEntry> =
        history.status === "fulfilled"
          ? { history: history.value, historyStatus: "ready" }
          : { historyStatus: "failed" };
      if (history.status === "rejected") {
        notifySessionExpired(history.reason);
      }
      const quiz = results[0];
      if (quiz.status === "rejected") {
        notifySessionExpired(quiz.reason);
        patchEntry(quizId, { status: "failed", error: toIpcError(quiz.reason), ...historyPatch });
        return;
      }
      const view = quiz.value;
      // 只有首次拿到题面才用草稿初始化作答；刷新（提交后回路径页再进来）不覆盖本地作答。
      const existing = entryOf(get(), quizId);
      const firstLoad = existing.view === null;
      const answers = firstLoad ? sanitizeAnswers(view.draft?.answers ?? {}, view.questions) : existing.answers;
      if (firstLoad) {
        writtenDrafts.set(quizId, canonicalAnswers(answers));
      }
      patchEntry(quizId, { view, status: "ready", error: null, answers, ...historyPatch });
    },

    setAnswers: (userContext, quizId, answers) => {
      const entry = get().quizzes[quizId];
      if (!entry || entry.phase !== "answering" || entry.submitting) {
        return;
      }
      // 改了答案就是新的一次提交动作：旧的幂等键作废。
      attemptIds.delete(quizId);
      patchEntry(quizId, { answers, draftError: null });
      scheduleDraft(userContext, quizId);
    },

    flushDraft: async (userContext, quizId) => {
      clearDraftTimer(quizId);
      return writeDraft(userContext, quizId);
    },

    submit: async (userContext, quizId) => {
      const entry = get().quizzes[quizId];
      if (!entry?.view || entry.phase !== "answering" || entry.submitting) {
        return null;
      }
      // 提交在同一事务里消费草稿：待写的草稿不再单独发。
      clearDraftTimer(quizId);
      const deps = get().deps;
      const clientAttemptId = attemptIds.get(quizId) ?? (deps.newAttemptId ?? (() => crypto.randomUUID()))();
      attemptIds.set(quizId, clientAttemptId);
      patchEntry(quizId, { submitting: true, submitError: null });
      try {
        const result = await deps.submitQuiz(userContext, quizId, clientAttemptId, entry.answers);
        attemptIds.delete(quizId);
        writtenDrafts.set(quizId, canonicalAnswers(entry.answers));
        set((state) => {
          const current = entryOf(state, quizId);
          return {
            quizzes: {
              ...state.quizzes,
              [quizId]: {
                ...current,
                phase: "result",
                submitting: false,
                result,
                resultStatus: "ready",
                resultError: null,
                history: [summaryOf(result), ...current.history.filter((item) => item.attemptId !== result.attemptId)],
              },
            },
          };
        });
        return result;
      } catch (error) {
        const ipcError = toIpcError(error);
        if (!REUSE_ATTEMPT_ID_CODES.has(ipcError.code)) {
          attemptIds.delete(quizId);
        }
        notifySessionExpired(error);
        patchEntry(quizId, { submitting: false, submitError: ipcError });
        return null;
      }
    },

    openResult: async (userContext, quizId, attemptId) => {
      if (!get().quizzes[quizId]) {
        return false;
      }
      if (entryOf(get(), quizId).result?.attemptId === attemptId) {
        patchEntry(quizId, { phase: "result", resultStatus: "ready" });
        return true;
      }
      const seq = (resultSeqs.get(quizId) ?? 0) + 1;
      resultSeqs.set(quizId, seq);
      patchEntry(quizId, { phase: "result", resultStatus: "loading", result: null, resultError: null });
      try {
        const result = await get().deps.getQuizResult(userContext, attemptId);
        if (resultSeqs.get(quizId) !== seq) {
          return false;
        }
        if (result === null) {
          patchEntry(quizId, {
            resultStatus: "failed",
            resultError: toIpcError({ code: "CONTENT_NOT_FOUND", message: "成绩不存在或不属于当前用户", retryable: false }),
          });
          return false;
        }
        patchEntry(quizId, { result, resultStatus: "ready" });
        return true;
      } catch (error) {
        if (resultSeqs.get(quizId) !== seq) {
          return false;
        }
        notifySessionExpired(error);
        patchEntry(quizId, { resultStatus: "failed", resultError: toIpcError(error) });
        return false;
      }
    },

    retake: (quizId) => {
      clearDraftTimer(quizId);
      attemptIds.delete(quizId);
      writtenDrafts.set(quizId, canonicalAnswers({}));
      patchEntry(quizId, {
        phase: "answering",
        answers: {},
        result: null,
        resultStatus: "idle",
        resultError: null,
        submitError: null,
        draftError: null,
      });
    },

    reset: () => {
      for (const quizId of draftTimers.keys()) {
        clearDraftTimer(quizId);
      }
      loadSeqs.clear();
      resultSeqs.clear();
      writtenDrafts.clear();
      attemptIds.clear();
      set({ quizzes: {} });
    },
  };
});
