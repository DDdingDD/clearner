/**
 * 订阅后端事件的小钩子：handler 始终取最新闭包；处理 `listen` 异步返回与卸载的竞态
 * （StrictMode 下会挂载→卸载→挂载）。
 */

import { useEffect, useRef } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";

export function useTauriEvent<T>(
  subscribe: (handler: (payload: T) => void) => Promise<UnlistenFn>,
  handler: (payload: T) => void,
): void {
  const handlerRef = useRef(handler);
  useEffect(() => {
    handlerRef.current = handler;
  }, [handler]);

  useEffect(() => {
    let disposed = false;
    let unlisten: UnlistenFn | null = null;
    void subscribe((payload) => handlerRef.current(payload)).then((stop) => {
      if (disposed) {
        stop();
      } else {
        unlisten = stop;
      }
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [subscribe]);
}
