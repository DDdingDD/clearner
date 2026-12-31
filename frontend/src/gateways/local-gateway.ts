/**
 * 本地网关（架构 §7.4）：方法名对齐接口定义，实现只做 IPC 参数拼装。
 * `judgeGateway.run` 与 `submit` 都落到 `start_judge`，仅 `mode` 不同（JDG-014）。
 * 命令参数保持平铺：一个顶层键对应一个 Rust 命令参数（§8.3）。
 */

import { invoke, type Invoke } from "./ipc";
import type {
  BootContext,
  CancelOutcome,
  CodeRow,
  CodeSnapshot,
  CurrentJudge,
  JudgeMode,
  JudgeResult,
  LearningPath,
  LicenseText,
  NoticeGroup,
  ProblemDetail,
  ProblemFilter,
  ProblemListItem,
  QuizAttemptDetail,
  QuizAttemptSummary,
  QuizAnswers,
  QuizView,
  ResetCodeResult,
  SaveCodeRequest,
  SettingsPatch,
  Solution,
  StartJudgeRequest,
  StartJudgeResult,
  StartupMetrics,
  ThirdPartyNotices,
  ToolchainStatus,
  TutorialDetail,
  TutorialProgressResult,
  TutorialProgressUpdate,
  UserContext,
  UserSettings,
  UserSummary,
} from "./types";

export interface BootGateway {
  context(): Promise<BootContext>;
  reportStartup(metrics: StartupMetrics): Promise<void>;
  /** 手动触发工具链 (b) 级完整性校验（INS-003）：进度经 `toolchain-status` 事件到达，这里返回最终状态。 */
  verifyToolchain(): Promise<ToolchainStatus>;
}

export interface UserGateway {
  create(displayName: string): Promise<UserSummary>;
  /** 已有档案（USR-005 的切换菜单）。 */
  list(userContext: UserContext): Promise<UserSummary[]>;
  /**
   * 切换当前用户（USR-005）：成功返回带新 `sessionId` 的完整 `BootContext`；
   * 判题进行中 → `USER_SWITCH_BLOCKED`，当前上下文照常可用。
   */
  switch(userContext: UserContext, userId: string): Promise<BootContext>;
  /**
   * 重命名档案（USR-006）：`userId` 与数据归属不变，会话不轮换。
   * 名称非法（去空白后为空或 > 32 字符）→ `INTERNAL_ERROR{reason: invalid-display-name}`。
   */
  rename(userContext: UserContext, userId: string, displayName: string): Promise<UserSummary>;
  /**
   * 删除档案（USR-006）：调用方负责双重确认。只能删非当前档案且至少保留一个，
   * 否则 `USER_DELETE_BLOCKED{reason: current-user | last-profile}`；判题进行中 → `USER_SWITCH_BLOCKED`。
   * 成功返回剩余档案；当前用户与 `sessionId` 不变。
   */
  delete(userContext: UserContext, userId: string): Promise<UserSummary[]>;
}

/** 测验（QUIZ-001～011）：提交与草稿都是写路径，后端在协调区内串行。 */
export interface QuizGateway {
  getQuiz(userContext: UserContext, quizId: string): Promise<QuizView>;
  /** `clientAttemptId` 是一次提交动作的幂等键（QUIZ-009）：重试复用，换答案则换新 id。 */
  submitQuiz(
    userContext: UserContext,
    quizId: string,
    clientAttemptId: string,
    answers: QuizAnswers,
  ): Promise<QuizAttemptDetail>;
  getQuizHistory(userContext: UserContext, quizId: string): Promise<QuizAttemptSummary[]>;
  /** `null` 表示成绩不存在或不属于当前用户。 */
  getQuizResult(userContext: UserContext, attemptId: string): Promise<QuizAttemptDetail | null>;
  saveQuizDraft(userContext: UserContext, quizId: string, answers: QuizAnswers): Promise<void>;
}

export interface ProblemGateway {
  list(userContext: UserContext, filter?: ProblemFilter): Promise<ProblemListItem[]>;
  get(userContext: UserContext, problemId: string): Promise<ProblemDetail>;
  /** 参考解答（RST-008）：调用方负责二次确认；后端不改完成状态。 */
  solution(userContext: UserContext, problemId: string): Promise<Solution>;
}

/** 学习路径（架构 §7.4）：整棵树与推荐项都由后端派生，前端只展示。 */
export interface LearningGateway {
  getLearningPath(userContext: UserContext): Promise<LearningPath>;
}

export interface TutorialGateway {
  getTutorial(userContext: UserContext, tutorialId: string): Promise<TutorialDetail>;
  /** 阅读进度（LRN-011）：后端只升不降已读状态，`anchorId: null` 不动位置。 */
  saveReadingPosition(
    userContext: UserContext,
    tutorialId: string,
    update: TutorialProgressUpdate,
  ): Promise<TutorialProgressResult>;
}

export interface ProgressGateway {
  getSettings(userContext: UserContext): Promise<UserSettings>;
  updateSettings(userContext: UserContext, patch: SettingsPatch): Promise<UserSettings>;
  /** 清空当前用户的学习进度（DAT-003/004）：调用方负责双重确认；返回带新 `sessionId` 的 `BootContext`。 */
  clearLearningProgress(userContext: UserContext): Promise<BootContext>;
  /** 第三方许可（INS-006）：与用户无关；不可用时 `available = false`，不是错误。 */
  getThirdPartyNotices(): Promise<ThirdPartyNotices>;
  /**
   * 按需取一条许可全文（INS-006，阶段 2(b)）：组名 / 包名 / 版本平铺传给后端；
   * 没有收录全文、组名不认识都返回 `null`（页面显示「未收录」），永不报错。
   */
  getLicenseText(group: NoticeGroup, name: string, version: string): Promise<LicenseText | null>;
}

export interface CodeGateway {
  load(userContext: UserContext, problemId: string): Promise<CodeSnapshot>;
  save(userContext: UserContext, request: SaveCodeRequest): Promise<CodeRow>;
  /** 回到模板（SAV-005）：`generation` 为 If-Match 语义。 */
  reset(userContext: UserContext, problemId: string, generation: number): Promise<ResetCodeResult>;
}

export interface JudgeGateway {
  start(
    userContext: UserContext,
    mode: JudgeMode,
    request: Omit<StartJudgeRequest, "mode">,
  ): Promise<StartJudgeResult>;
  cancel(userContext: UserContext, taskId: string): Promise<CancelOutcome>;
  current(userContext: UserContext): Promise<CurrentJudge>;
  /** `null` 表示任务不存在或不属于当前用户（JDG-011）。 */
  result(userContext: UserContext, taskId: string): Promise<JudgeResult | null>;
}

export interface CloseGateway {
  confirm(attemptId: string): Promise<void>;
  cancel(attemptId: string, reason: string): Promise<void>;
}

export interface Gateways {
  boot: BootGateway;
  user: UserGateway;
  problem: ProblemGateway;
  learning: LearningGateway;
  tutorial: TutorialGateway;
  progress: ProgressGateway;
  code: CodeGateway;
  judge: JudgeGateway;
  quiz: QuizGateway;
  close: CloseGateway;
}

/** 用给定的 `invoke` 组装全部网关；默认走 Tauri IPC，测试注入假实现。 */
export function createGateways(call: Invoke = invoke): Gateways {
  return {
    boot: {
      context: () => call<BootContext>("get_boot_context"),
      reportStartup: (metrics) => call<void>("report_startup", { metrics }),
      verifyToolchain: () => call<ToolchainStatus>("verify_toolchain"),
    },
    user: {
      create: (displayName) => call<UserSummary>("create_user", { displayName }),
      list: (userContext) => call<UserSummary[]>("list_users", { userContext }),
      switch: (userContext, userId) => call<BootContext>("switch_user", { userContext, userId }),
      rename: (userContext, userId, displayName) =>
        call<UserSummary>("rename_user", { userContext, userId, displayName }),
      delete: (userContext, userId) => call<UserSummary[]>("delete_user", { userContext, userId }),
    },
    problem: {
      list: (userContext, filter = {}) =>
        call<ProblemListItem[]>("list_problems", {
          userContext,
          unitId: filter.unitId ?? null,
          lessonId: filter.lessonId ?? null,
          problemType: filter.problemType ?? null,
          difficulty: filter.difficulty ?? null,
          status: filter.status ?? null,
        }),
      get: (userContext, problemId) =>
        call<ProblemDetail>("get_problem", { userContext, problemId }),
      solution: (userContext, problemId) =>
        call<Solution>("get_solution", { userContext, problemId }),
    },
    learning: {
      getLearningPath: (userContext) => call<LearningPath>("get_learning_path", { userContext }),
    },
    tutorial: {
      getTutorial: (userContext, tutorialId) =>
        call<TutorialDetail>("get_tutorial", { userContext, tutorialId }),
      saveReadingPosition: (userContext, tutorialId, update) =>
        call<TutorialProgressResult>("update_tutorial_progress", {
          userContext,
          tutorialId,
          readState: update.readState,
          anchorId: update.anchorId,
        }),
    },
    progress: {
      getSettings: (userContext) => call<UserSettings>("get_settings", { userContext }),
      // 省略的键发 null：后端 `Option<u32>` 把 null 当「不改」。
      updateSettings: (userContext, patch) =>
        call<UserSettings>("set_settings", { userContext, fontSize: patch.fontSize ?? null }),
      clearLearningProgress: (userContext) => call<BootContext>("clear_progress", { userContext }),
      getThirdPartyNotices: () => call<ThirdPartyNotices>("get_third_party_notices"),
      // 命令参数平铺：一个顶层键对应一个命令参数（架构 §8.1）。
      getLicenseText: (group, name, version) =>
        call<LicenseText | null>("get_license_text", { group, name, version }),
    },
    code: {
      load: (userContext, problemId) =>
        call<CodeSnapshot>("load_code", { userContext, problemId }),
      save: (userContext, request) =>
        call<CodeRow>("save_code", {
          userContext,
          problemId: request.problemId,
          source: request.source,
          generation: request.generation,
          revision: request.revision,
        }),
      reset: (userContext, problemId, generation) =>
        call<ResetCodeResult>("reset_code", { userContext, problemId, generation }),
    },
    judge: {
      start: (userContext, mode, request) =>
        call<StartJudgeResult>("start_judge", {
          userContext,
          problemId: request.problemId,
          mode,
          source: request.source,
          generation: request.generation,
          revision: request.revision,
        }),
      cancel: (userContext, taskId) =>
        call<CancelOutcome>("cancel_judge", { userContext, taskId }),
      current: (userContext) => call<CurrentJudge>("get_current_judge", { userContext }),
      result: (userContext, taskId) =>
        call<JudgeResult | null>("get_judge_result", { userContext, taskId }),
    },
    quiz: {
      getQuiz: (userContext, quizId) => call<QuizView>("get_quiz", { userContext, quizId }),
      submitQuiz: (userContext, quizId, clientAttemptId, answers) =>
        call<QuizAttemptDetail>("submit_quiz", { userContext, quizId, clientAttemptId, answers }),
      getQuizHistory: (userContext, quizId) =>
        call<QuizAttemptSummary[]>("get_quiz_history", { userContext, quizId }),
      getQuizResult: (userContext, attemptId) =>
        call<QuizAttemptDetail | null>("get_quiz_result", { userContext, attemptId }),
      saveQuizDraft: (userContext, quizId, answers) =>
        call<void>("save_quiz_draft", { userContext, quizId, answers }),
    },
    close: {
      confirm: (attemptId) => call<void>("confirm_close", { attemptId }),
      cancel: (attemptId, reason) => call<void>("cancel_close", { attemptId, reason }),
    },
  };
}
