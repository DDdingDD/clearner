/**
 * 本地网关（架构 §7.4）：方法名对齐接口定义，实现只做 IPC 参数拼装。
 * `judgeGateway.run` 与 `submit` 都落到 `start_judge`，仅 `mode` 不同（JDG-014）。
 */

import { invoke, type Invoke } from "./ipc";
import type {
  BootContext,
  CancelOutcome,
  CodeRow,
  CodeSnapshot,
  CurrentJudge,
  JudgeMode,
  SaveCodeRequest,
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

export interface CodeGateway {
  load(userContext: UserContext, problemId: string): Promise<CodeSnapshot>;
  save(userContext: UserContext, request: SaveCodeRequest): Promise<CodeRow>;
}

export interface JudgeGateway {
  start(
    userContext: UserContext,
    mode: JudgeMode,
    request: Omit<StartJudgeRequest, "mode">,
  ): Promise<StartJudgeResult>;
  cancel(userContext: UserContext, taskId: string): Promise<CancelOutcome>;
  current(userContext: UserContext): Promise<CurrentJudge>;
}

export interface CloseGateway {
  confirm(attemptId: string): Promise<void>;
  cancel(attemptId: string, reason: string): Promise<void>;
}

export interface Gateways {
  boot: BootGateway;
  user: UserGateway;
  code: CodeGateway;
  judge: JudgeGateway;
  close: CloseGateway;
}

/** 用给定的 `invoke` 组装全部网关；默认走 Tauri IPC，测试注入假实现。 */
export function createGateways(call: Invoke = invoke): Gateways {
  const start = (
    userContext: UserContext,
    mode: JudgeMode,
    request: Omit<StartJudgeRequest, "mode">,
  ) =>
    call<StartJudgeResult>("start_judge", {
      userContext,
      problemId: request.problemId,
      mode,
      source: request.source,
      generation: request.generation,
      revision: request.revision,
    });

  return {
    boot: {
      context: () => call<BootContext>("get_boot_context"),
      reportStartup: (metrics) => call<void>("report_startup", { metrics }),
    },
    user: {
      create: (displayName) => call<UserSummary>("create_user", { displayName }),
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
    },
    judge: {
      start,
      cancel: (userContext, taskId) =>
        call<CancelOutcome>("cancel_judge", { userContext, taskId }),
      current: (userContext) => call<CurrentJudge>("get_current_judge", { userContext }),
    },
    close: {
      confirm: (attemptId) => call<void>("confirm_close", { attemptId }),
      cancel: (attemptId, reason) => call<void>("cancel_close", { attemptId, reason }),
    },
  };
}

export const gateways: Gateways = createGateways();
