/**
 * 设置页（EDT-003；架构 §9.1）：目前唯一可写项是编辑器字号，其余是只读信息（都来自 `BootContext`）。
 *
 * - 字号在失焦 / 回车 / 步进时写（`settingsStore.setFontSize`：夹到 12–28、乐观更新、失败回滚）；
 *   输入过程中不写，避免把「想输 25 时的中间值 2」当成字号存起来；
 * - 与编辑器 `Ctrl+=` / `Ctrl+-` 共用同一 store，编辑器里改了这里同步显示。
 */

import { InputNumber } from "antd";
import { useEffect, useMemo, useState } from "react";

import type { UserContext } from "../gateways/types";
import { useBootStore } from "../stores/bootStore";
import { FONT_MAX, FONT_MIN, useSettingsStore } from "../stores/settingsStore";

export function SettingsPage() {
  const context = useBootStore((state) => state.context);
  const userContext = useMemo<UserContext | null>(
    () => (context?.user ? { userId: context.user.userId, sessionId: context.sessionId } : null),
    [context],
  );
  const fontSize = useSettingsStore((state) => state.fontSize);
  const error = useSettingsStore((state) => state.error);
  const load = useSettingsStore((state) => state.load);
  const setFontSize = useSettingsStore((state) => state.setFontSize);

  useEffect(() => {
    if (userContext) {
      void load(userContext);
    }
  }, [userContext, load]);

  // 输入框里的草稿：外部（编辑器快捷键、保存结果）改动字号时同步过来。
  const [draft, setDraft] = useState<number | null>(fontSize);
  useEffect(() => {
    setDraft(fontSize);
  }, [fontSize]);

  const commit = (value: number | null) => {
    if (userContext && value !== null) {
      void setFontSize(userContext, value);
    }
  };

  return (
    <main className="settings-page" data-route="settings">
      <header className="list-header">
        <h1>设置</h1>
      </header>

      <section className="panel settings-section" aria-label="编辑器">
        <h2>编辑器</h2>
        <div className="settings-row">
          <label htmlFor="font-size">字号</label>
          <InputNumber
            id="font-size"
            min={FONT_MIN}
            max={FONT_MAX}
            step={1}
            precision={0}
            value={draft}
            {...(error ? { status: "error" as const } : {})}
            onChange={(value) => setDraft(typeof value === "number" ? value : null)}
            onBlur={() => commit(draft)}
            onPressEnter={() => commit(draft)}
            onStep={(value) => commit(typeof value === "number" ? value : null)}
            aria-describedby="font-size-hint"
          />
          <span id="font-size-hint" className="muted">
            {FONT_MIN}–{FONT_MAX} px；编辑器里也可用 Ctrl+= / Ctrl+- 调整。
          </span>
        </div>
        {error ? <div className="error" role="alert">字号保存失败：{error.message}</div> : null}
      </section>

      <section className="panel settings-section" aria-label="关于">
        <h2>关于</h2>
        <dl className="settings-info">
          <dt>当前用户</dt>
          <dd>{context?.user?.displayName ?? ""}</dd>
          <dt>数据目录</dt>
          <dd>{context?.dataDir ?? ""}</dd>
          <dt>内容版本</dt>
          <dd>{context?.contentVersion ?? ""}</dd>
          <dt>应用版本</dt>
          <dd>{context?.appVersion ?? ""}</dd>
        </dl>
      </section>
    </main>
  );
}
