/**
 * IPC 单点封装（架构 §8.5）：Rust 侧 `Err(OperationError)` 在这里还原成 `IpcError`，
 * 前端各处只按 `code` 分支；`message` 只用于展示，不参与判断。
 */

import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import type { OperationError, OperationErrorCode } from "./types";

export class IpcError extends Error {
  readonly code: OperationErrorCode;
  readonly retryable: boolean;
  readonly detail: unknown;

  constructor(error: OperationError) {
    super(error.message);
    this.name = "IpcError";
    this.code = error.code;
    this.retryable = error.retryable;
    this.detail = error.detail;
  }
}

export type Invoke = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;

export function isOperationError(value: unknown): value is OperationError {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate["code"] === "string" &&
    typeof candidate["message"] === "string" &&
    typeof candidate["retryable"] === "boolean"
  );
}

/** 非预期载荷（如参数反序列化失败）一律按 `INTERNAL_ERROR` 处理，保留原文供诊断。 */
export function toIpcError(raw: unknown): IpcError {
  if (raw instanceof IpcError) {
    return raw;
  }
  if (isOperationError(raw)) {
    return new IpcError(raw);
  }
  return new IpcError({
    code: "INTERNAL_ERROR",
    message: typeof raw === "string" ? raw : JSON.stringify(raw) ?? String(raw),
    retryable: true,
    detail: { raw },
  });
}

export const invoke: Invoke = async <T>(cmd: string, args?: Record<string, unknown>) => {
  try {
    return await tauriInvoke<T>(cmd, args);
  } catch (raw) {
    throw toIpcError(raw);
  }
};
