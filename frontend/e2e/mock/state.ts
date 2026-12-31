/**
 * MockGateway 的内存状态（架构 §18.1）：模拟 Rust 侧「落库」与「会话内」两类数据。
 *
 * - 落库部分（用户、代码、进度、成绩、摘要、草稿、设置）序列化到 sessionStorage：刷新页面仍在，
 *   每个 Playwright 测试用自己的浏览器上下文，天然隔离；
 * - 会话内部分（最近报告、运行中的任务、命令日志、判题事件）刷新即丢——`page.reload()`
 *   就等价于真实应用的重启（JDG-011 的历史摘要由此而来）。
 */

import type { BootContext, CaseResult, JudgeMode, JudgeReport, OperationErrorCode, OperationError, QuizAnswers, QuizQuestionOutcome, SubmissionSummary, TaskPhase, ToolchainStatus, UserContext } from "../../src/gateways/types";
import { APP_VERSION, CONTENT_VERSION } from "./content";

/** sessionStorage 键：`reset()` 清掉它。 */
export const STORAGE_KEY = "clearner-e2e-mock-state";

/**
 * 场景开关（`window.__clearnerMock.scenario(name)`）：
 * - `judge-active`：判题事件停在第一个用例之后，任务永不结束（切换 / 清空 / 删除被阻止，可取消）；
 * - `switch-blocked`：`switch_user` / `delete_user` 一律 `USER_SWITCH_BLOCKED`（模拟前端禁用按钮之前就已进入协调区的竞争）；
 * - `quiz-conflict`：`submit_quiz` 一律 `QUIZ_ATTEMPT_CONFLICT`；
 * - `quiz-storage-fail`：`submit_quiz` / `save_quiz_draft` 一律 `QUIZ_STORAGE_FAILED`；
 * - `notices-unavailable`：许可全文 `available = false` / `text = null`（四组结构化清单照常返回）；
 * - `toolchain-corrupt`：工具链立即进入 `corrupt` 并发一次 `toolchain-status` 事件（等价于启动期 (b) 级校验
 *   刚判损坏）；此场景下 `verify_toolchain` 仍以损坏收场，切回 `default` 相当于用户已重装修复。
 */
export type MockScenario = "default" | "judge-active" | "switch-blocked" | "quiz-conflict" | "quiz-storage-fail" | "notices-unavailable" | "toolchain-corrupt";

export interface MockUser {
  userId: string;
  displayName: string;
}

export interface MockCodeRow {
  source: string;
  generation: number;
  revision: number;
  updatedAt: string;
}

/** `problem_progress` 行：完成事实只由 SUBMIT + AC 写入（JDG-009）。 */
export interface MockProgress {
  completedContentVersion: string | null;
  lastTaskId: string | null;
}

export interface MockTutorialProgress {
  read: boolean;
  lastAnchor: string | null;
}

export interface MockDraft {
  answers: QuizAnswers;
  contentVersion: string;
}

/** `quiz_attempts` 行：`outcomes` 相当于 `result_json`。 */
export interface MockAttempt {
  attemptId: string;
  userId: string;
  clientAttemptId: string;
  quizId: string;
  contentVersion: string;
  answers: QuizAnswers;
  score: number;
  totalScore: number;
  passingScore: number;
  passed: boolean;
  submittedAt: string;
  outcomes: QuizQuestionOutcome[];
}

export interface MockUserState {
  user: MockUser;
  /** problemId → 代码行；没有行的题用模板 + (generation 1, revision 1)。 */
  code: Record<string, MockCodeRow>;
  progress: Record<string, MockProgress>;
  tutorials: Record<string, MockTutorialProgress>;
  drafts: Record<string, MockDraft>;
  fontSize: number;
}

export interface MockSummaryRow {
  userId: string;
  summary: SubmissionSummary;
}

/** 落库部分（可 JSON 序列化）。 */
export interface MockPersisted {
  users: MockUserState[];
  currentUserId: string | null;
  sessionId: string;
  attempts: MockAttempt[];
  /** taskId → 摘要（`submission_summaries`）。 */
  summaries: Record<string, MockSummaryRow>;
  counter: number;
}

export interface MockCall {
  cmd: string;
  args: Record<string, unknown> | undefined;
}

/** 运行中的判题任务（会话内）：事件脚本按它推进，取消时用已完成的用例收尾。 */
export interface ActiveTask {
  taskId: string;
  problemId: string;
  mode: JudgeMode;
  userId: string;
  startedAt: string;
  phase: TaskPhase;
  sequence: number;
  caseResults: CaseResult[];
}

export interface MockState extends MockPersisted {
  // ---- 会话内（不持久化）----
  /** taskId → 完整报告；重启即丢，只剩 summaries。 */
  sessionReports: Record<string, JudgeReport>;
  /** 本会话最近一次结束的任务。 */
  sessionLastTaskId: string | null;
  activeTask: ActiveTask | null;
  /** 关闭握手记录。 */
  closes: Array<{ attemptId: string; outcome: "confirmed" | "cancelled"; reason?: string }>;
  /** 工具链状态（进程内，架构 §11.4）：启动默认就绪，`toolchain-corrupt` 场景 / `verify_toolchain` 改写它。 */
  toolchain: ToolchainStatus;
  /** 本会话 `verify_toolchain` 发出的进度事件的 `done` 序列，供断言进度随事件推进。 */
  toolchainProgress: number[];
  scenario: MockScenario;
  calls: MockCall[];
  judgeEvents: Array<{ taskId: string; sequence: number; type: string }>;
}

const TOOLCHAIN_DIR = "C:\\mock\\.toolchain\\ucrt64";

/** 启动即命中校验缓存的样子：`verified` 带上次通过记录。 */
export const TOOLCHAIN_READY: ToolchainStatus = {
  state: "ready",
  summary: "GCC 工具链就绪（MockGateway）",
  dir: TOOLCHAIN_DIR,
  progress: null,
  verified: {
    fingerprint: "0".repeat(64),
    lockSha256: "a".repeat(64),
    appVersion: APP_VERSION,
    verifiedAt: "2026-12-30T00:00:00.000Z",
    fileCount: 1910,
    totalBytes: 171_073_536,
  },
  detail: null,
};

/** (b) 级校验失败的样子：四类明细各至少一条（架构 §11.4）。 */
export const TOOLCHAIN_CORRUPT: ToolchainStatus = {
  state: "corrupt",
  summary: "GCC 工具链完整性校验未通过",
  dir: TOOLCHAIN_DIR,
  progress: null,
  verified: null,
  detail: {
    stage: "full",
    reason: null,
    missing: ["bin/cc1.exe"],
    unreadable: ["lib/libmingwex.a"],
    sizeMismatch: [{ path: "bin/gcc.exe", expectedBytes: 2_689_024, actualBytes: 2_689_020 }],
    hashMismatch: ["bin/as.exe", "lib/libc.a"],
    truncated: false,
  },
};

/** 校验进行中的样子（`progress` 由 `verify_toolchain` 逐步推进）。 */
export function toolchainChecking(done: number, total: number): ToolchainStatus {
  return { state: "checking", summary: "正在校验工具链完整性…", dir: TOOLCHAIN_DIR, progress: { done, total }, verified: null, detail: null };
}

export function createMockState(): MockState {
  const state: MockState = {
    users: [],
    currentUserId: null,
    sessionId: "session-1",
    attempts: [],
    summaries: {},
    counter: 1,
    sessionReports: {},
    sessionLastTaskId: null,
    activeTask: null,
    closes: [],
    toolchain: TOOLCHAIN_READY,
    toolchainProgress: [],
    scenario: "default",
    calls: [],
    judgeEvents: [],
  };
  try {
    const raw = sessionStorage.getItem(STORAGE_KEY);
    if (raw) {
      Object.assign(state, JSON.parse(raw) as Partial<MockPersisted>);
    }
  } catch {
    // 存储不可用或损坏：从空状态开始（测试会在别处失败）。
  }
  return state;
}

export function persist(state: MockState): void {
  const { users, currentUserId, sessionId, attempts, summaries, counter } = state;
  try {
    sessionStorage.setItem(STORAGE_KEY, JSON.stringify({ users, currentUserId, sessionId, attempts, summaries, counter }));
  } catch {
    // 写不进存储不影响当前页面内的行为。
  }
}

export function resetState(state: MockState): void {
  try {
    sessionStorage.removeItem(STORAGE_KEY);
  } catch {
    // 忽略。
  }
  Object.assign(state, createMockState(), { scenario: "default" });
  state.calls.length = 0;
  state.judgeEvents.length = 0;
}

export function nextId(state: MockState, prefix: string): string {
  return `${prefix}-${state.counter++}`;
}

export function now(): string {
  return new Date().toISOString();
}

/** 以 `OperationError` 形状抛出：`toIpcError` 会原样包装成 `IpcError`。 */
export function fail(code: OperationErrorCode, message: string, retryable = false, detail?: unknown): never {
  const error: OperationError = { code, message, retryable, ...(detail === undefined ? {} : { detail }) };
  throw error;
}

export function currentUser(state: MockState): MockUserState | undefined {
  return state.users.find((entry) => entry.user.userId === state.currentUserId);
}

/**
 * 与 `UserService::check_session` 同义：`sessionId` 必须是当前的，`userId` 必须是真实档案
 * （**不要求**是当前用户——`create_user` 已把新档案设为当前用户后，还要用旧上下文 `switch_user`）；
 * 返回的是上下文里指明的那位用户，数据读写都以它为准。两种失效都归 `SESSION_EXPIRED`。
 */
export function checkSession(state: MockState, ctx: UserContext | undefined): MockUserState {
  const user = ctx ? state.users.find((entry) => entry.user.userId === ctx.userId) : undefined;
  if (ctx && !user) {
    return fail("SESSION_EXPIRED", "会话已失效，请重新打开应用", false, { reason: "user-not-found" });
  }
  if (!ctx || !user || ctx.sessionId !== state.sessionId) {
    return fail("SESSION_EXPIRED", "会话已失效，请重新打开应用", false);
  }
  return user;
}

export function bootContext(state: MockState): BootContext {
  const user = currentUser(state);
  return {
    sessionId: state.sessionId,
    user: user?.user ?? null,
    needsProfile: user === undefined,
    dataDir: "C:\\mock\\data",
    appVersion: APP_VERSION,
    contentVersion: CONTENT_VERSION,
    toolchain: state.toolchain,
    lastShutdownClean: true,
    startupWarnings: [],
  };
}

export function codePathOf(user: MockUserState, problemId: string): string {
  return `C:\\mock\\data\\users\\${user.user.userId}\\code\\${problemId}\\main.c`;
}
