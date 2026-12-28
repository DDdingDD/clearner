/**
 * 后端事件订阅（架构 §8.4、§9.2）。事件名与 `apps/desktop/src-tauri/src/events.rs` 一致。
 */

import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { CloseRequestedPayload, JudgeEvent, ToolchainStatus } from "./types";

export const JUDGE_EVENT = "judge-event" as const;
export const CLOSE_REQUESTED = "close-requested" as const;
export const TOOLCHAIN_STATUS = "toolchain-status" as const;

export type Handler<T> = (payload: T) => void;

export interface EventListeners {
  onJudgeEvent(handler: Handler<JudgeEvent>): Promise<UnlistenFn>;
  onCloseRequested(handler: Handler<CloseRequestedPayload>): Promise<UnlistenFn>;
  onToolchainStatus(handler: Handler<ToolchainStatus>): Promise<UnlistenFn>;
}

export function createEventListeners(): EventListeners {
  return {
    onJudgeEvent: (handler) => listen<JudgeEvent>(JUDGE_EVENT, (event) => handler(event.payload)),
    onCloseRequested: (handler) =>
      listen<CloseRequestedPayload>(CLOSE_REQUESTED, (event) => handler(event.payload)),
    onToolchainStatus: (handler) =>
      listen<ToolchainStatus>(TOOLCHAIN_STATUS, (event) => handler(event.payload)),
  };
}

export const eventListeners: EventListeners = createEventListeners();
