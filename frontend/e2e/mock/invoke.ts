/**
 * MockGateway 的命令层（架构 §18.1）：与 `apps/desktop/src-tauri/src/commands.rs` 同名、同参数的
 * 32 个命令，在浏览器里用内存状态模拟 Rust 侧行为——会话校验、If-Match 版本、协调区互斥
 * （判题进行中拒绝切换 / 清空 / 删除）、提交幂等、草稿消费、关闭握手记录、档案重命名 / 删除的三条规则、
 * 工具链四态下启动判题的拒绝与手动校验的进度事件。
 *
 * 复用真实的 `createGateways(call)`：前端拼装 IPC 参数的代码在 E2E 里跑的也是真货；
 * 这里只按命令名分发。错误一律以 `OperationError` 形状抛出，由 `toIpcError` 包装。
 */

import type { JudgeReport, JudgeMode, LearningPath, QuizAnswers, QuizQuestionOutcome, RecommendedItem, TutorialProgressUpdate, UserContext } from "../../src/gateways/types";
import { toIpcError, type Invoke } from "../../src/gateways/ipc";
import type { EventBus } from "./bus";
import { CONTENT_VERSION, NOTICES_ENTRIES, NOTICES_TEXT, PROBLEMS, QUIZZES, TUTORIALS, UNITS, findProblem, findQuiz, findTutorial, licenseTextFor, quizTotalScore, type MockProblem, type MockQuiz } from "./content";
import { beginJudge, cancelJudge } from "./judge";
import { AnswerInvalid, canonicalAnswers, score } from "./scoring";
import { TOOLCHAIN_CORRUPT, TOOLCHAIN_READY, type MockState, type MockUserState, bootContext, checkSession, codePathOf, fail, nextId, now, persist, toolchainChecking } from "./state";

type Args = Record<string, unknown>;
type Handler = (state: MockState, bus: EventBus, args: Args) => unknown | Promise<unknown>;

/** 与 `application::DISPLAY_NAME_MAX_CHARS` 一致。 */
const DISPLAY_NAME_MAX_CHARS = 32;
/** 与 `application::settings` 的字号范围一致。 */
const FONT_MIN = 12;
const FONT_MAX = 28;

// ------------------------------------------------------------------ 小工具

function codeRow(user: MockUserState, problemId: string) {
  const entry = user?.code[problemId];
  const updatedAt = entry?.updatedAt ?? "2026-01-01T00:00:00.000Z";
  return {
    problemId,
    generation: entry?.generation ?? 1,
    revision: entry?.revision ?? 1,
    codePath: codePathOf(user!, problemId),
    contentVersion: CONTENT_VERSION,
    updatedAt,
  };
}

function listItem(state: MockState, userId: string, problem: MockProblem) {
  const user = state.users.find((entry) => entry.user.userId === userId);
  const progress = user?.progress[problem.problemId];
  const completed = progress?.completedContentVersion != null;
  return {
    problemId: problem.problemId,
    title: problem.title,
    unitId: problem.unitId,
    lessonId: problem.lessonId,
    problemType: problem.problemType,
    difficulty: problem.difficulty,
    completed,
    contentUpdated: completed && progress?.completedContentVersion !== CONTENT_VERSION,
    contentVersion: CONTENT_VERSION,
  };
}

type LessonStatus = "NOT_STARTED" | "IN_PROGRESS" | "COMPLETED";

function lessonStatus(state: MockState, userId: string, tutorialId: string, problemIds: string[]): LessonStatus {
  const user = state.users.find((entry) => entry.user.userId === userId);
  const read = user?.tutorials[tutorialId]?.read ?? false;
  const done = problemIds.filter((problemId) => user?.progress[problemId]?.completedContentVersion != null).length;
  if (read && done === problemIds.length) {
    return "COMPLETED";
  }
  return read || done > 0 ? "IN_PROGRESS" : "NOT_STARTED";
}

/** 与 `learning::derive_learning_path` 同构（LRN-012～014），完成状态永远是派生值。 */
function learningPath(state: MockState, userId: string): LearningPath {
  const attempts = state.attempts.filter((attempt) => attempt.userId === userId);
  const units = UNITS.map((unit) => {
    const lessons = unit.lessons.map((lesson) => {
      const tutorial = userTutorial(state, userId, lesson.tutorialId);
      return {
        lessonId: lesson.lessonId,
        title: lesson.title,
        status: lessonStatus(state, userId, lesson.tutorialId, lesson.problemIds),
        tutorial: {
          tutorialId: lesson.tutorialId,
          title: TUTORIALS.find((entry) => entry.tutorialId === lesson.tutorialId)?.title ?? lesson.tutorialId,
          readingMinutes: TUTORIALS.find((entry) => entry.tutorialId === lesson.tutorialId)?.readingMinutes ?? 5,
          read: tutorial?.read ?? false,
          lastAnchor: tutorial?.lastAnchor ?? null,
        },
        problems: lesson.problemIds.map((problemId) => listItem(state, userId, PROBLEMS.find((p) => p.problemId === problemId)!)),
      };
    });
    const comprehensiveProblems = unit.comprehensiveProblemIds.map((problemId) => listItem(state, userId, PROBLEMS.find((p) => p.problemId === problemId)!));
    const quizAttempts = attempts.filter((attempt) => attempt.quizId === unit.quizId);
    const quiz = QUIZZES.find((entry) => entry.quizId === unit.quizId)!;
    const passed = quizAttempts.some((attempt) => attempt.passed);
    const bestCurrent = quizAttempts.filter((attempt) => attempt.contentVersion === CONTENT_VERSION).reduce((best, attempt) => Math.max(best, attempt.score), -1);
    const allLessonsDone = lessons.every((lesson) => lesson.status === "COMPLETED");
    const comprehensiveDone = comprehensiveProblems.every((item) => item.completed);
    const unitStatus: LessonStatus =
      allLessonsDone && comprehensiveProblems.length > 0 && comprehensiveDone && passed
        ? "COMPLETED"
        : lessons.some((lesson) => lesson.status !== "NOT_STARTED") || comprehensiveProblems.some((item) => item.completed) || quizAttempts.length > 0
          ? "IN_PROGRESS"
          : "NOT_STARTED";
    return {
      unitId: unit.unitId,
      title: unit.title,
      summary: unit.summary,
      status: unitStatus,
      lessons,
      comprehensiveProblems,
      quiz: {
        quizId: quiz.quizId,
        title: quiz.title,
        status: passed ? ("PASSED" as const) : ("NOT_PASSED" as const),
        lastScore: quizAttempts.at(-1)?.score ?? null,
        bestScore: bestCurrent < 0 ? null : bestCurrent,
        totalScore: quizTotalScore(quiz),
        passingScore: quiz.passingScore,
      },
    };
  });
  // 推荐按单元推进（LRN-014）：第一个未完成的大单元内，小单元 → 综合练习 → 测验。
  let recommendedItem: RecommendedItem | null = null;
  for (const unit of units) {
    if (unit.status === "COMPLETED") {
      continue;
    }
    const lesson = unit.lessons.find((entry) => entry.status !== "COMPLETED");
    if (lesson) {
      recommendedItem = { type: "LESSON", lessonId: lesson.lessonId };
      break;
    }
    const comprehensive = unit.comprehensiveProblems.find((entry) => !entry.completed);
    if (comprehensive) {
      recommendedItem = { type: "COMPREHENSIVE_PROBLEM", problemId: comprehensive.problemId };
      break;
    }
    if (unit.quiz.status !== "PASSED") {
      recommendedItem = { type: "QUIZ", quizId: unit.quiz.quizId };
      break;
    }
    break;
  }
  const allCompleted = units.every((unit) => unit.status === "COMPLETED");
  return { units, recommendedItem: allCompleted ? null : recommendedItem, allCompleted };
}

function userTutorial(state: MockState, userId: string, tutorialId: string) {
  return state.users.find((entry) => entry.user.userId === userId)?.tutorials[tutorialId];
}

function attemptDetail(attempt: MockState["attempts"][number]) {
  return {
    attemptId: attempt.attemptId,
    quizId: attempt.quizId,
    contentVersion: attempt.contentVersion,
    score: attempt.score,
    totalScore: attempt.totalScore,
    passingScore: attempt.passingScore,
    passed: attempt.passed,
    submittedAt: attempt.submittedAt,
    questions: attempt.outcomes,
  };
}

function answerInvalid(error: unknown): never {
  if (error instanceof AnswerInvalid) {
    return fail("QUIZ_CONTENT_INVALID", `作答与当前题目不一致（${error.field}）`, false, { stage: "answers", field: error.field, reason: error.reason });
  }
  throw error;
}

/** 作答引用校验（提交与草稿共用）：未知题 / 未知选项 / 重复 / 单选多选 → QUIZ_CONTENT_INVALID，不写任何记录。 */
function validateAnswers(quiz: MockQuiz, answers: QuizAnswers): void {
  try {
    score(quiz, answers);
  } catch (error) {
    answerInvalid(error);
  }
}

/** 与 `JudgeManager::ensure_toolchain_ready` 同形的四态分支：只有 `ready` 能启动判题（严格模式，架构 §11.4）。 */
function ensureToolchainReady(state: MockState): void {
  const { state: status, detail } = state.toolchain;
  if (status === "ready") {
    return;
  }
  if (status === "corrupt") {
    return fail("TOOLCHAIN_INTEGRITY_FAILED", "GCC 工具链完整性校验未通过", false, detail);
  }
  return fail("TOOLCHAIN_UNAVAILABLE", status === "checking" ? "正在校验工具链完整性" : "未找到编译器", false, {
    state: status === "checking" ? "verifying" : "missing",
  });
}

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

// ------------------------------------------------------------------ 命令

const handlers: Record<string, Handler> = {
  get_boot_context: (state) => bootContext(state),

  report_startup: () => null,

  create_user: (state, _bus, args) => {
    const displayName = String(args["displayName"] ?? "").trim();
    if (!displayName || [...displayName].length > DISPLAY_NAME_MAX_CHARS) {
      return fail("INTERNAL_ERROR", "显示名不能为空且不超过 32 个字符", false, { reason: "invalid-display-name" });
    }
    const user = {
      user: { userId: nextId(state, "user"), displayName },
      code: {},
      progress: {},
      tutorials: {},
      drafts: {},
      fontSize: 16,
    };
    state.users.push(user);
    // 与真实 create_user 一致：设为当前用户但不轮换会话（切换 / 清空才轮换）。
    state.currentUserId = user.user.userId;
    persist(state);
    return user.user;
  },

  list_users: (state, _bus, args) => {
    checkSession(state, args["userContext"] as UserContext);
    return state.users.map((entry) => entry.user);
  },

  switch_user: (state, _bus, args) => {
    checkSession(state, args["userContext"] as UserContext);
    // 协调区：判题进行中拒绝（USER_SWITCH_BLOCKED），当前上下文照常可用，不写任何数据。
    if (state.activeTask || state.scenario === "switch-blocked") {
      return fail("USER_SWITCH_BLOCKED", "有判题任务正在进行，取消后再切换用户", false);
    }
    const userId = String(args["userId"] ?? "");
    const target = state.users.find((entry) => entry.user.userId === userId);
    if (!target) {
      return fail("CONTENT_NOT_FOUND", "用户不存在", false, { field: "userId" });
    }
    state.currentUserId = target.user.userId;
    state.sessionId = nextId(state, "session");
    persist(state);
    return bootContext(state);
  },

  rename_user: (state, _bus, args) => {
    checkSession(state, args["userContext"] as UserContext);
    const displayName = String(args["displayName"] ?? "").trim();
    if (!displayName || [...displayName].length > DISPLAY_NAME_MAX_CHARS) {
      return fail("INTERNAL_ERROR", "显示名不能为空且不超过 32 个字符", false, { reason: "invalid-display-name", maxChars: DISPLAY_NAME_MAX_CHARS });
    }
    const userId = String(args["userId"] ?? "");
    const target = state.users.find((entry) => entry.user.userId === userId);
    if (!target) {
      return fail("CONTENT_NOT_FOUND", "用户不存在", false, { field: "userId" });
    }
    // 不轮换会话、不改 userId。
    target.user.displayName = displayName;
    persist(state);
    return target.user;
  },

  delete_user: (state, _bus, args) => {
    const actor = checkSession(state, args["userContext"] as UserContext);
    // 与 account::delete_user 同序：判题 → 当前 → 最后一个 → 存在性。
    if (state.activeTask || state.scenario === "switch-blocked") {
      return fail("USER_SWITCH_BLOCKED", "有判题任务正在进行，取消后再删除档案", false, { reason: "judge-active" });
    }
    const userId = String(args["userId"] ?? "");
    if (userId === actor.user.userId) {
      return fail("USER_DELETE_BLOCKED", "不能删除当前用户", false, { reason: "current-user" });
    }
    if (state.users.length <= 1) {
      return fail("USER_DELETE_BLOCKED", "至少保留一个档案", false, { reason: "last-profile" });
    }
    if (!state.users.some((entry) => entry.user.userId === userId)) {
      return fail("CONTENT_NOT_FOUND", "用户不存在", false, { field: "userId" });
    }
    // 物理删除：档案行、代码 / 进度 / 教程 / 草稿 / 设置随用户行一起消失，成绩与摘要级联删除。
    state.users = state.users.filter((entry) => entry.user.userId !== userId);
    state.attempts = state.attempts.filter((attempt) => attempt.userId !== userId);
    for (const [taskId, row] of Object.entries(state.summaries)) {
      if (row.userId === userId) {
        delete state.summaries[taskId];
      }
    }
    for (const [taskId, report] of Object.entries(state.sessionReports)) {
      if (report.userId === userId) {
        delete state.sessionReports[taskId];
      }
    }
    if (state.sessionLastTaskId !== null && state.sessionReports[state.sessionLastTaskId] === undefined) {
      state.sessionLastTaskId = null;
    }
    persist(state);
    return state.users.map((entry) => entry.user);
  },

  clear_progress: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    if (state.activeTask) {
      return fail("USER_SWITCH_BLOCKED", "有判题任务正在进行，取消后再清空进度", false);
    }
    // DAT-003：不删 problem_progress 行——推进 generation / revision、清完成标记；代码文件与设置保留。
    for (const row of Object.values(user.code)) {
      row.generation += 1;
      row.revision += 1;
    }
    for (const row of Object.values(user.progress)) {
      row.completedContentVersion = null;
      row.lastTaskId = null;
    }
    user.tutorials = {};
    user.drafts = {};
    const userId = user.user.userId;
    state.attempts = state.attempts.filter((attempt) => attempt.userId !== userId);
    for (const [taskId, row] of Object.entries(state.summaries)) {
      if (row.userId === userId) {
        delete state.summaries[taskId];
      }
    }
    for (const [taskId, report] of Object.entries(state.sessionReports)) {
      if (report.userId === userId) {
        delete state.sessionReports[taskId];
      }
    }
    if (state.sessionLastTaskId !== null && state.sessionReports[state.sessionLastTaskId] === undefined) {
      state.sessionLastTaskId = null;
    }
    state.sessionId = nextId(state, "session");
    persist(state);
    return bootContext(state);
  },

  list_problems: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    const { unitId, lessonId, problemType, difficulty, status } = args as { unitId: string | null; lessonId: string | null; problemType: string | null; difficulty: string | null; status: string | null };
    return PROBLEMS.filter(
      (problem) =>
        (!unitId || problem.unitId === unitId) &&
        (!lessonId || problem.lessonId === lessonId) &&
        (!problemType || problem.problemType === problemType) &&
        (!difficulty || problem.difficulty === difficulty),
    )
      .map((problem) => listItem(state, user.user.userId, problem))
      .filter((item) => !status || (status === "COMPLETED") === item.completed);
  },

  get_problem: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    const problem = findProblem(String(args["problemId"] ?? ""));
    if (!problem) {
      return fail("CONTENT_NOT_FOUND", "题目不存在", false, { field: "problemId" });
    }
    const progress = user.progress[problem.problemId];
    return {
      problemId: problem.problemId,
      title: problem.title,
      unitId: problem.unitId,
      lessonId: problem.lessonId,
      problemType: problem.problemType,
      difficulty: problem.difficulty,
      statement: problem.statement,
      template: problem.template,
      hints: problem.hints,
      publicCases: problem.cases
        .filter((entry) => entry.isPublic)
        .map((entry, index) => ({ number: index + 1, input: entry.input, expectedStdout: entry.expected })),
      caseTimeoutMs: 2000,
      memoryLimitMiB: 256,
      contentVersion: CONTENT_VERSION,
      completed: progress?.completedContentVersion != null,
      contentUpdated: false,
      lastTaskId: progress?.lastTaskId ?? null,
    };
  },

  get_solution: (state, _bus, args) => {
    checkSession(state, args["userContext"] as UserContext);
    const problem = findProblem(String(args["problemId"] ?? ""));
    if (!problem) {
      return fail("CONTENT_NOT_FOUND", "题目不存在", false, { field: "problemId" });
    }
    return { problemId: problem.problemId, solution: problem.solution, explanation: problem.explanation, contentVersion: CONTENT_VERSION };
  },

  get_learning_path: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    return learningPath(state, user.user.userId);
  },

  get_tutorial: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    const tutorial = findTutorial(String(args["tutorialId"] ?? ""));
    if (!tutorial) {
      return fail("CONTENT_NOT_FOUND", "教程不存在", false, { field: "tutorialId" });
    }
    const progress = user.tutorials[tutorial.tutorialId];
    const lesson = UNITS.find((unit) => unit.unitId === tutorial.unitId)?.lessons.find((entry) => entry.lessonId === tutorial.lessonId);
    return {
      tutorialId: tutorial.tutorialId,
      lessonId: tutorial.lessonId,
      unitId: tutorial.unitId,
      title: tutorial.title,
      readingMinutes: tutorial.readingMinutes,
      markdown: tutorial.markdown,
      headings: tutorial.headings,
      read: progress?.read ?? false,
      lastAnchor: progress?.lastAnchor ?? null,
      problems: (lesson?.problemIds ?? []).map((problemId) => listItem(state, user.user.userId, PROBLEMS.find((p) => p.problemId === problemId)!)),
      contentVersion: CONTENT_VERSION,
    };
  },

  update_tutorial_progress: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    const { tutorialId, readState, anchorId } = args as unknown as { tutorialId: string } & TutorialProgressUpdate;
    const tutorial = findTutorial(tutorialId);
    if (!tutorial) {
      return fail("CONTENT_NOT_FOUND", "教程不存在", false, { field: "tutorialId" });
    }
    if (anchorId !== null && !tutorial.headings.some((heading) => heading.anchor === anchorId)) {
      return fail("CONTENT_CORRUPT", "阅读位置指向不存在的标题", false, { reason: "unknown-anchor", tutorialId, anchorId });
    }
    const previous = user.tutorials[tutorialId] ?? { read: false, lastAnchor: null };
    // 已读只升不降；anchorId 为 null 不动位置。
    const next = { read: previous.read || readState, lastAnchor: anchorId ?? previous.lastAnchor };
    user.tutorials[tutorialId] = next;
    persist(state);
    return { tutorialId, read: next.read, lastAnchor: next.lastAnchor };
  },

  get_settings: (state, _bus, args) => ({ fontSize: checkSession(state, args["userContext"] as UserContext).fontSize }),

  set_settings: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    const fontSize = args["fontSize"];
    if (fontSize !== null) {
      const size = Number(fontSize);
      if (!Number.isInteger(size) || size < FONT_MIN || size > FONT_MAX) {
        return fail("INTERNAL_ERROR", "字号超出允许范围", false, { reason: "invalid-font-size" });
      }
      user.fontSize = size;
      persist(state);
    }
    return { fontSize: user.fontSize };
  },

  load_code: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    const problemId = String(args["problemId"] ?? "");
    const problem = findProblem(problemId);
    if (!problem) {
      return fail("CONTENT_NOT_FOUND", "题目不存在", false, { field: "problemId" });
    }
    const entry = user.code[problemId];
    return { problemId, source: entry?.source ?? problem.template, generation: entry?.generation ?? 1, revision: entry?.revision ?? 1 };
  },

  save_code: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    const problem = findProblem(String(args["problemId"] ?? ""));
    if (!problem) {
      return fail("CONTENT_NOT_FOUND", "题目不存在", false, { field: "problemId" });
    }
    const { generation, revision } = args as { generation: number; revision: number };
    const current = codeRow(user, problem.problemId);
    if (generation !== current.generation) {
      return fail("STALE_GENERATION", "代码已被重置，请重新载入", false, { expected: current.generation, actual: generation });
    }
    if (revision !== current.revision) {
      return fail("STALE_REVISION", "代码已在别处修改，请重新载入", false, { expected: current.revision, actual: revision });
    }
    user.code[problem.problemId] = { source: String(args["source"] ?? ""), generation, revision: revision + 1, updatedAt: now() };
    persist(state);
    return codeRow(user, problem.problemId);
  },

  reset_code: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    const problem = findProblem(String(args["problemId"] ?? ""));
    if (!problem) {
      return fail("CONTENT_NOT_FOUND", "题目不存在", false, { field: "problemId" });
    }
    const generation = Number(args["generation"]);
    const current = codeRow(user, problem.problemId);
    if (generation !== current.generation) {
      return fail("STALE_GENERATION", "代码已被重置，请重新载入", false, { expected: current.generation, actual: generation });
    }
    // generation 守卫：成功后 generation + 1、revision 回到 1、文件 = 模板，完成状态不动（SAV-005）。
    user.code[problem.problemId] = { source: problem.template, generation: generation + 1, revision: 1, updatedAt: now() };
    persist(state);
    return { row: codeRow(user, problem.problemId), template: problem.template };
  },

  start_judge: (state, bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    const problem = findProblem(String(args["problemId"] ?? ""));
    if (!problem) {
      return fail("CONTENT_NOT_FOUND", "题目不存在", false, { field: "problemId" });
    }
    // 与 JudgeManager::start 同序：题目存在性 → 工具链四态 → 单任务临界区。
    ensureToolchainReady(state);
    if (state.activeTask) {
      return fail("TASK_IN_PROGRESS", "已有判题任务正在进行", false);
    }
    const { generation, revision } = args as { generation: number; revision: number };
    const current = codeRow(user, problem.problemId);
    if (generation !== current.generation) {
      return fail("STALE_GENERATION", "代码已被重置，请重新载入", false, { expected: current.generation, actual: generation });
    }
    if (revision !== current.revision) {
      return fail("STALE_REVISION", "代码已在别处修改，请重新载入", false, { expected: current.revision, actual: revision });
    }
    const source = String(args["source"] ?? "");
    const mode = args["mode"] as JudgeMode;
    // 判题前用请求字节保存并推进 revision（ADR-017）。
    user.code[problem.problemId] = { source, generation, revision: revision + 1, updatedAt: now() };
    const taskId = beginJudge(
      state,
      bus,
      { taskId: nextId(state, "task"), problemId: problem.problemId, mode, userId: user.user.userId, startedAt: now(), phase: "compiling" },
      problem,
      source,
    );
    persist(state);
    return { taskId, mode, code: codeRow(user, problem.problemId) };
  },

  cancel_judge: (state, bus, args) => {
    checkSession(state, args["userContext"] as UserContext);
    return cancelJudge(state, bus, String(args["taskId"] ?? ""));
  },

  get_current_judge: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    const task = state.activeTask;
    const lastReport = state.sessionLastTaskId ? state.sessionReports[state.sessionLastTaskId] : null;
    return {
      task: task && task.userId === user.user.userId
        ? { taskId: task.taskId, problemId: task.problemId, mode: task.mode, startedAt: task.startedAt, phase: task.phase }
        : null,
      lastReport: lastReport && lastReport.userId === user.user.userId ? lastReport : null,
    };
  },

  get_judge_result: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    const taskId = String(args["taskId"] ?? "");
    const row = state.summaries[taskId];
    const report: JudgeReport | null = state.sessionReports[taskId] ?? null;
    if (!row && !report) {
      return null;
    }
    const problemId = row?.summary.problemId ?? report?.problemId ?? "";
    return {
      taskId,
      problemId,
      report,
      summary: row && row.userId === user.user.userId ? row.summary : null,
    };
  },

  get_quiz: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    const quiz = findQuiz(String(args["quizId"] ?? ""));
    if (!quiz) {
      return fail("CONTENT_NOT_FOUND", "测验不存在", false, { field: "quizId" });
    }
    const draft = user.drafts[quiz.quizId];
    return {
      quizId: quiz.quizId,
      unitId: quiz.unitId,
      title: quiz.title,
      instructions: quiz.instructions,
      contentVersion: CONTENT_VERSION,
      totalScore: quizTotalScore(quiz),
      passingScore: quiz.passingScore,
      // QUIZ-003：题面 DTO 不带 correct / explanation。
      questions: quiz.questions.map((question) => ({
        questionId: question.questionId,
        kind: question.kind,
        text: question.text,
        options: question.options,
        points: question.points,
      })),
      // 草稿只在内容版本一致时回传（QUIZ-011）。
      draft: draft && draft.contentVersion === CONTENT_VERSION ? draft : null,
    };
  },

  submit_quiz: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    const quizId = String(args["quizId"] ?? "");
    const quiz = findQuiz(quizId);
    if (!quiz) {
      return fail("CONTENT_NOT_FOUND", "测验不存在", false, { field: "quizId" });
    }
    const clientAttemptId = String(args["clientAttemptId"] ?? "");
    if (!clientAttemptId || clientAttemptId.length > 64) {
      return fail("INTERNAL_ERROR", "clientAttemptId 非法", false, { reason: "invalid-client-attempt-id" });
    }
    const answers = (args["answers"] ?? {}) as QuizAnswers;
    validateAnswers(quiz, answers);
    if (state.scenario === "quiz-storage-fail") {
      return fail("QUIZ_STORAGE_FAILED", "数据库忙，请稍后重试", true);
    }
    if (state.scenario === "quiz-conflict") {
      return fail("QUIZ_ATTEMPT_CONFLICT", "这次提交与已记录的成绩不一致", false);
    }
    // 幂等（QUIZ-009）：同 (user, clientAttemptId) 已存在——摘要相同原样返回，否则冲突。
    const digest = canonicalAnswers(answers);
    const existing = state.attempts.find((attempt) => attempt.userId === user.user.userId && attempt.clientAttemptId === clientAttemptId);
    if (existing) {
      if (existing.quizId === quizId && canonicalAnswers(existing.answers) === digest) {
        return attemptDetail(existing);
      }
      return fail("QUIZ_ATTEMPT_CONFLICT", "这次提交与已记录的成绩不一致", false);
    }
    const result = score(quiz, answers);
    const outcomes: QuizQuestionOutcome[] = result.outcomes;
    const attempt = {
      attemptId: nextId(state, "attempt"),
      userId: user.user.userId,
      clientAttemptId,
      quizId,
      contentVersion: CONTENT_VERSION,
      answers: JSON.parse(JSON.stringify(answers)) as QuizAnswers,
      score: result.score,
      totalScore: result.totalScore,
      passingScore: result.passingScore,
      passed: result.passed,
      submittedAt: now(),
      outcomes,
    };
    // 插入成绩与删除草稿在同一事务（提交消费草稿）。
    state.attempts.push(attempt);
    delete user.drafts[quizId];
    persist(state);
    return attemptDetail(attempt);
  },

  get_quiz_history: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    const quizId = String(args["quizId"] ?? "");
    // 全部版本、最新在前（QUIZ-008）。
    return state.attempts
      .filter((attempt) => attempt.userId === user.user.userId && attempt.quizId === quizId)
      .map((attempt) => ({
        attemptId: attempt.attemptId,
        quizId: attempt.quizId,
        contentVersion: attempt.contentVersion,
        score: attempt.score,
        totalScore: attempt.totalScore,
        passed: attempt.passed,
        submittedAt: attempt.submittedAt,
      }))
      .reverse();
  },

  get_quiz_result: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    const attempt = state.attempts.find((entry) => entry.attemptId === String(args["attemptId"] ?? ""));
    // 不存在或非本人 → null，不借用错误码。
    return attempt && attempt.userId === user.user.userId ? attemptDetail(attempt) : null;
  },

  save_quiz_draft: (state, _bus, args) => {
    const user = checkSession(state, args["userContext"] as UserContext);
    const quizId = String(args["quizId"] ?? "");
    const quiz = findQuiz(quizId);
    if (!quiz) {
      return fail("CONTENT_NOT_FOUND", "测验不存在", false, { field: "quizId" });
    }
    const answers = (args["answers"] ?? {}) as QuizAnswers;
    validateAnswers(quiz, answers);
    if (state.scenario === "quiz-storage-fail") {
      return fail("QUIZ_STORAGE_FAILED", "数据库忙，请稍后重试", true);
    }
    user.drafts[quizId] = { answers: JSON.parse(JSON.stringify(answers)) as QuizAnswers, contentVersion: CONTENT_VERSION };
    persist(state);
    return null;
  },

  // 与 application::notices 同形：四组结构化清单编译期内嵌，与 licenses.txt 全文是否可用无关；
  // `notices-unavailable` 只让 `available = false` / `text = null`。
  get_third_party_notices: (state) => ({
    available: state.scenario !== "notices-unavailable",
    text: state.scenario === "notices-unavailable" ? null : NOTICES_TEXT,
    appVersion: "0.1.0",
    contentVersion: CONTENT_VERSION,
    toolchain: NOTICES_ENTRIES.toolchain,
    rust: NOTICES_ENTRIES.rust,
    npm: NOTICES_ENTRIES.npm,
    webview2: NOTICES_ENTRIES.webview2,
  }),

  // 与 commands::get_license_text 同形（阶段 2b）：平铺参数，没收录 / 组名不认识 → null，永不抛错。
  get_license_text: (_state, _bus, args) =>
    licenseTextFor(String(args["group"]), String(args["name"]), String(args["version"])),

  // 与 boot::verify_toolchain 同形：先发 Checking + 进度事件（间隔足够让页面渲染出进度条），
  // 最终状态以返回值为准；`toolchain-corrupt` 场景下仍以损坏收场（重装前再校验也不会通过）。
  verify_toolchain: async (state, bus) => {
    const total = 12;
    state.toolchainProgress = [];
    state.toolchain = toolchainChecking(0, total);
    for (const done of [0, 6, total]) {
      bus.emit("toolchain-status", toolchainChecking(done, total));
      state.toolchainProgress.push(done);
      await sleep(done === total ? 0 : 1000);
    }
    state.toolchain = state.scenario === "toolchain-corrupt" ? TOOLCHAIN_CORRUPT : TOOLCHAIN_READY;
    return state.toolchain;
  },

  confirm_close: (state, _bus, args) => {
    state.closes.push({ attemptId: String(args["attemptId"] ?? ""), outcome: "confirmed" });
    return null;
  },

  cancel_close: (state, _bus, args) => {
    state.closes.push({ attemptId: String(args["attemptId"] ?? ""), outcome: "cancelled", reason: String(args["reason"] ?? "") });
    return null;
  },
};

/**
 * 与真实 `invoke` 同形：原始 `OperationError` 在这里包成 `IpcError`，`detail` 原样保留。
 * 每次调用都记进 `state.calls`，供用例断言前端实际发出的命令与平铺参数。
 */
export function createMockInvoke(state: MockState, bus: EventBus): Invoke {
  return async <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => {
    state.calls.push({ cmd, args });
    if (state.calls.length > 500) {
      state.calls.splice(0, state.calls.length - 500);
    }
    const handler = handlers[cmd];
    if (!handler) {
      return fail("INTERNAL_ERROR", `MockGateway 未实现命令 ${cmd}`, false, { reason: "unknown-command" });
    }
    try {
      return (await handler(state, bus, args ?? {})) as T;
    } catch (raw) {
      throw toIpcError(raw);
    }
  };
}
