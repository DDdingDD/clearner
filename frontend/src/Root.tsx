/**
 * 根组件（架构 §9.1、§9.2、§11.4）：boot → 建档页（阻塞式必经页，USR-001）/ 路由。
 *
 * 窗口级的事情都挂在这里而不是页面里：判题事件订阅（页面切换不丢事件）、`get_current_judge`
 * 兜底恢复、工具链状态、每用户设置加载、关闭握手（决定权在 Rust，前端只负责刷盘后确认或中止）。
 */

import { useEffect, useMemo, useState } from "react";
import { RouterProvider } from "react-router";

import { eventListeners, gateways, toIpcError, type IpcError } from "./gateways";
import type { UserContext } from "./gateways/types";
import { markStartup } from "./lib/marks";
import { router } from "./lib/router";
import { useTauriEvent } from "./lib/useTauriEvent";
import { ProfilePage } from "./pages/ProfilePage";
import { useBootStore } from "./stores/bootStore";
import { useJudgeStore } from "./stores/judgeStore";
import { useSaveStore } from "./stores/saveStore";
import { useSettingsStore } from "./stores/settingsStore";

export function Root() {
  const status = useBootStore((state) => state.status);
  const error = useBootStore((state) => state.error);
  const context = useBootStore((state) => state.context);
  const needsProfile = useBootStore((state) => state.context?.needsProfile ?? true);
  const userContext = useMemo<UserContext | null>(
    () => (context?.user ? { userId: context.user.userId, sessionId: context.sessionId } : null),
    [context],
  );

  const [closing, setClosing] = useState(false);
  const [closeError, setCloseError] = useState<IpcError | null>(null);

  useEffect(() => {
    void useBootStore.getState().load().then(() => markStartup("boot-context"));
  }, []);

  useTauriEvent(eventListeners.onToolchainStatus, (toolchain) =>
    useBootStore.getState().setToolchain(toolchain),
  );

  useTauriEvent(eventListeners.onJudgeEvent, (event) => useJudgeStore.getState().accept(event));

  // 重连兜底：恢复上次报告 / 运行中任务（随当前用户变化重新拉取）。
  useEffect(() => {
    if (!userContext) {
      return;
    }
    void gateways.judge
      .current(userContext)
      .then((current) => useJudgeStore.getState().restore(current))
      .catch(() => undefined);
  }, [userContext]);

  // 每用户设置（EDT-003）：随当前用户加载，不阻塞首屏；失败由 settingsStore 记录。
  useEffect(() => {
    if (userContext) {
      void useSettingsStore.getState().load(userContext);
    } else {
      useSettingsStore.getState().reset();
    }
  }, [userContext]);

  // 关闭握手（TBD-22）：决定权在 Rust；前端只负责刷保存队列后确认或中止。
  useTauriEvent(eventListeners.onCloseRequested, async (payload) => {
    setCloseError(null);
    setClosing(true);
    try {
      await useSaveStore.getState().flushAll();
    } catch (caught) {
      // 保存失败必须中止关闭，窗口与内容保留（架构 §9.2 第 2 步）。
      setCloseError(toIpcError(caught));
      setClosing(false);
      await gateways.close.cancel(payload.attemptId, "save-failed").catch(() => undefined);
      return;
    }
    try {
      await gateways.close.confirm(payload.attemptId);
    } catch (caught) {
      setCloseError(toIpcError(caught));
      setClosing(false);
    }
  });

  if (status === "booting") {
    return <main className="boot">正在启动…</main>;
  }
  if (status === "failed") {
    return <BootError error={error} />;
  }

  const page = needsProfile ? <ProfilePage /> : <RouterProvider router={router} />;
  return (
    <>
      {page}
      {closeError ? (
        <div className="error sticky global-notice" role="alert">已取消关闭：{closeError.message}</div>
      ) : null}
      {closing ? (
        <div className="overlay" role="status">正在保存并退出…</div>
      ) : null}
    </>
  );
}

function BootError({ error }: { error: IpcError | null }) {
  return (
    <main className="boot-error">
      <h1>无法启动</h1>
      <p role="alert">{error?.message ?? "未知错误"}</p>
      {error ? (
        <p className="muted">
          错误码 {error.code}
          {error.detail ? ` · ${JSON.stringify(error.detail)}` : ""}
        </p>
      ) : null}
    </main>
  );
}
