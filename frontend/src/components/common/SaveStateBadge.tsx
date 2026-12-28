/** 保存状态徽标（SAV-002、SAV-003）；`needsReload` 时提供重新加载入口。 */

import type { IpcError } from "../../gateways/ipc";
import type { SaveState } from "../../stores/saveStore";

const LABELS: Record<SaveState, string> = {
  idle: "",
  saving: "保存中…",
  saved: "已保存",
  failed: "保存失败",
  needsReload: "内容已在别处更新",
};

interface SaveStateBadgeProps {
  state: SaveState;
  error: IpcError | null;
  onReload: () => void;
}

export function SaveStateBadge({ state, error, onReload }: SaveStateBadgeProps) {
  if (state === "idle") {
    return null;
  }
  return (
    <span className={`save-state save-state-${state}`} role="status">
      {LABELS[state]}
      {error && state === "failed" ? `：${error.message}` : ""}
      {error && state === "failed" && error.retryable ? "（继续编辑会重试）" : ""}
      {state === "needsReload" ? (
        <>
          {"，"}
          <button type="button" className="link" onClick={onReload}>
            重新加载
          </button>
        </>
      ) : null}
    </span>
  );
}
