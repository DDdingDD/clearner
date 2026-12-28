/**
 * 后端事件订阅（架构 §8.4、§9.2）。事件名与 `apps/desktop/src-tauri/src/events.rs` 一致。
 * 装配点在 `gateways/index.ts`；这里的 `createEventListeners(listen)` 供测试注入。
 */

import { listen as tauriListen, type EventCallback, type UnlistenFn } from "@tauri-apps/api/event";
import type { CloseRequestedPayload, JudgeEvent, ToolchainStatus } from "./types";

export const JUDGE_EVENT = "judge-event" as const;
export const CLOSE_REQUESTED = "close-requested" as const;
export const TOOLCHAIN_STATUS = "toolchain-status" as const;

export type Handler<T> = (payload: T) => void;

/** 与 `@tauri-apps/api/event` 的 `listen` 同形，便于注入假实现。 */
export type Listen = <T>(name: string, handler: EventCallback<T>) => Promise<UnlistenFn>;

export interface EventListeners {
  onJudgeEvent(handler: Handler<JudgeEvent>): Promise<UnlistenFn>;
  onCloseRequested(handler: Handler<CloseRequestedPayload>): Promise<UnlistenFn>;
  onToolchainStatus(handler: Handler<ToolchainStatus>): Promise<UnlistenFn>;
}

export function createEventListeners(listen: Listen = tauriListen): EventListeners {
  return {
    onJudgeEvent: (handler) => listen<JudgeEvent>(JUDGE_EVENT, (event) => handler(event.payload)),
    onCloseRequested: (handler) =>
      listen<CloseRequestedPayload>(CLOSE_REQUESTED, (event) => handler(event.payload)),
    onToolchainStatus: (handler) =>
      listen<ToolchainStatus>(TOOLCHAIN_STATUS, (event) => handler(event.payload)),
  };
}
