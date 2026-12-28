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
  ProblemDetail,
  ProblemFilter,
  ProblemListItem,
  ResetCodeResult,
  SaveCodeRequest,
  Solution,
  StartJudgeRequest,
  StartJudgeResult,
  StartupMetrics,
  UserContext,
  UserSummary,
} from "./types";

export interface BootGateway {
  context(): Promise<BootContext>;
  reportStartup(metrics: StartupMetrics): Promise<void>;
}

export interface UserGateway {
  create(displayName: string): Promise<UserSummary>;
}

export interface ProblemGateway {
  list(userContext: UserContext, filter?: ProblemFilter): Promise<ProblemListItem[]>;
  get(userContext: UserContext, problemId: string): Promise<ProblemDetail>;
  /** 参考解答（RST-008）：调用方负责二次确认；后端不改完成状态。 */
  solution(userContext: UserContext, problemId: string): Promise<Solution>;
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
  code: CodeGateway;
  judge: JudgeGateway;
  close: CloseGateway;
}

/** 用给定的 `invoke` 组装全部网关；默认走 Tauri IPC，测试注入假实现。 */
export function createGateways(call: Invoke = invoke): Gateways {
  return {
    boot: {
      context: () => call<BootContext>("get_boot_context"),
      reportStartup: (metrics) => call<void>("report_startup", { metrics }),
    },
    user: {
      create: (displayName) => call<UserSummary>("create_user", { displayName }),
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
    close: {
      confirm: (attemptId) => call<void>("confirm_close", { attemptId }),
      cancel: (attemptId, reason) => call<void>("cancel_close", { attemptId, reason }),
    },
  };
}
