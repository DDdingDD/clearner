/**
 * 会话失效（`SESSION_EXPIRED`）的集中处理（架构 §7.3、§9.3）。
 *
 * 切换用户 / 清空进度会让当前 `sessionId` 失效；仍在途的旧请求回来时错误码就是 `SESSION_EXPIRED`。
 * store 不各自决定怎么恢复，只在这里登记一次；`Root` 订阅后重新拉取 boot context，
 * 页面随 `sessionId` 变化重载。用简单的订阅器而不是直接 import store，避免 store ↔ bootStore 循环依赖。
 */

import { isOperationError } from "../gateways/ipc";

const handlers = new Set<() => void>();

export function isSessionExpired(error: unknown): boolean {
  return isOperationError(error) && error.code === "SESSION_EXPIRED";
}

export function onSessionExpired(handler: () => void): () => void {
  handlers.add(handler);
  return () => {
    handlers.delete(handler);
  };
}

/** 若 `error` 是 `SESSION_EXPIRED`：通知订阅者并返回 true；其它错误不动、返回 false。 */
export function notifySessionExpired(error: unknown): boolean {
  if (!isSessionExpired(error)) {
    return false;
  }
  for (const handler of handlers) {
    handler();
  }
  return true;
}
