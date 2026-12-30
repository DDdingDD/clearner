/**
 * 设置页（EDT-003、INS-006、DAT-003/004；架构 §9.1）：可写项只有编辑器字号；其余是只读信息与两个 1c 区块。
 *
 * - 字号在失焦 / 回车 / 步进时写（`settingsStore.setFontSize`：夹到 12–28、乐观更新、失败回滚）；
 *   输入过程中不写，避免把「想输 25 时的中间值 2」当成字号存起来；
 * - 与编辑器 `Ctrl+=` / `Ctrl+-` 共用同一 store，编辑器里改了这里同步显示；
 * - 第三方许可（INS-006）：点按钮才拉取内置工具链的许可清单；未随构建提供时说明而不报错；
 *   Rust / npm 依赖的完整清单随安装包提供（阶段 2）；
 * - 清空学习进度（DAT-003/004）：双重确认后 `clear_progress`，成功即回到学习路径页（上下文整体替换）。
 */

import { App as AntdApp, InputNumber } from "antd";
import { useEffect, useMemo, useState } from "react";
import { useNavigate } from "react-router";

import { gateways, toIpcError, type IpcError } from "../gateways";
import type { ThirdPartyNotices, UserContext } from "../gateways/types";
import { ROUTES } from "../lib/routes";
import { notifySessionExpired } from "../lib/session";
import { useBootStore } from "../stores/bootStore";
import { useSaveStore } from "../stores/saveStore";
import { FONT_MAX, FONT_MIN, useSettingsStore } from "../stores/settingsStore";

type NoticesState =
  | { status: "idle" }
  | { status: "loading" }
  | { status: "ready"; notices: ThirdPartyNotices }
  | { status: "failed"; error: IpcError };

function ThirdPartyNoticesSection() {
  const [state, setState] = useState<NoticesState>({ status: "idle" });

  const load = async () => {
    setState({ status: "loading" });
    try {
      setState({ status: "ready", notices: await gateways.progress.getThirdPartyNotices() });
    } catch (caught) {
      setState({ status: "failed", error: toIpcError(caught) });
    }
  };

  return (
    <section className="panel settings-section" data-settings-section="notices" aria-label="第三方许可">
      <h2>第三方许可</h2>
      <p className="muted">
        内置编译器（MinGW-w64 UCRT 工具链）各组件的许可证与源码获取方式。Rust / npm 依赖的完整清单随安装包提供。
      </p>
      <div className="settings-row">
        <button type="button" data-notices-load disabled={state.status === "loading"} onClick={() => void load()}>
          {state.status === "loading" ? "正在读取…" : "查看许可"}
        </button>
      </div>
      {state.status === "ready" ? (
        state.notices.available && state.notices.text !== null ? (
          <pre className="notices" data-notices-text>{state.notices.text}</pre>
        ) : (
          <p className="muted" data-notices-unavailable role="status">
            许可清单未随本次构建提供（工具链缺失或文件不存在）。
          </p>
        )
      ) : null}
      {state.status === "failed" ? <div className="error" role="alert">许可清单读取失败：{state.error.message}</div> : null}
    </section>
  );
}

function ClearProgressSection({ displayName }: { displayName: string }) {
  const navigate = useNavigate();
  const { modal } = AntdApp.useApp();
  const [clearing, setClearing] = useState(false);

  const start = () => {
    modal.confirm({
      title: "清空学习进度？",
      className: "confirm-clear-step-1",
      content: (
        <>
          将删除 <strong>{displayName}</strong> 的练习完成状态、提交记录、测验成绩与草稿、教程阅读进度。
          代码文件与字号设置保留。此操作不可撤销。
        </>
      ),
      okText: "继续",
      cancelText: "取消",
      onOk: () => confirmFinal(),
    });
  };

  const confirmFinal = () => {
    modal.confirm({
      title: "再次确认：清空全部学习进度",
      className: "confirm-clear-step-2",
      content: <>学习路径会回到全部未完成，测验成绩历史清空。确定要清空 <strong>{displayName}</strong> 的进度吗？</>,
      okText: "确认清空",
      okButtonProps: { danger: true },
      cancelText: "取消",
      onOk: async () => {
        setClearing(true);
        try {
          // 先按当前会话刷盘（去抖中的代码修改要留在保留的代码文件里；阅读位置 / 草稿随事务清空），失败则不清空。
          await useSaveStore.getState().flushAll();
          await useBootStore.getState().clearProgress();
          navigate(ROUTES.home);
        } catch (caught) {
          notifySessionExpired(caught);
          const error = toIpcError(caught);
          modal.error({
            title: "清空失败",
            content: error.code === "USER_SWITCH_BLOCKED" ? "有判题任务正在进行，取消后再清空。" : error.message,
          });
        } finally {
          setClearing(false);
        }
      },
    });
  };

  return (
    <section className="panel settings-section" data-settings-section="clear" aria-label="清空学习进度">
      <h2>清空学习进度</h2>
      <p>
        当前用户：<span data-clear-user>{displayName}</span>
      </p>
      <p className="muted">
        清空：练习完成状态、提交记录、测验成绩与草稿、教程阅读进度。保留：代码文件、字号设置、档案本身。
      </p>
      <div className="settings-row">
        <button type="button" className="danger" data-clear-start disabled={clearing} onClick={start}>
          {clearing ? "正在清空…" : "清空学习进度…"}
        </button>
      </div>
    </section>
  );
}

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

      {context?.user ? <ClearProgressSection key={context.user.userId} displayName={context.user.displayName} /> : null}

      <ThirdPartyNoticesSection />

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
