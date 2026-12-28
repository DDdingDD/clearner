/** 根组件：boot → 建档页 / 工作区（架构 §9.1、§11.4）。 */

import { useEffect } from "react";

import { eventListeners } from "./gateways/events";
import type { IpcError } from "./gateways/ipc";
import { markStartup } from "./lib/marks";
import { useTauriEvent } from "./lib/useTauriEvent";
import { CreateProfilePage } from "./pages/CreateProfilePage";
import { WorkspacePage } from "./pages/WorkspacePage";
import { useBootStore } from "./stores/bootStore";

export default function App() {
  const status = useBootStore((state) => state.status);
  const error = useBootStore((state) => state.error);
  const needsProfile = useBootStore((state) => state.context?.needsProfile ?? true);

  useEffect(() => {
    void useBootStore.getState().load().then(() => markStartup("boot-context"));
  }, []);

  useTauriEvent(eventListeners.onToolchainStatus, (toolchain) =>
    useBootStore.getState().setToolchain(toolchain),
  );

  if (status === "booting") {
    return <main className="boot">正在启动…</main>;
  }
  if (status === "failed") {
    return <BootError error={error} />;
  }
  return needsProfile ? <CreateProfilePage /> : <WorkspacePage />;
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
