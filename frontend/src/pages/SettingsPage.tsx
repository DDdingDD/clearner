/**
 * 设置页（EDT-003、INS-003、INS-006、DAT-003/004；架构 §9.1、§11.4）：可写项只有编辑器字号；
 * 其余是只读信息与三个区块。
 *
 * - 字号在失焦 / 回车 / 步进时写（`settingsStore.setFontSize`：夹到 12–28、乐观更新、失败回滚）；
 *   输入过程中不写，避免把「想输 25 时的中间值 2」当成字号存起来；
 * - 与编辑器 `Ctrl+=` / `Ctrl+-` 共用同一 store，编辑器里改了这里同步显示；
 * - 工具链（INS-003）：展示 `bootStore.toolchain`（启动 (a) 级 / (b) 级校验的结果，进度经
 *   `toolchain-status` 事件到达），可手动重新校验；损坏时列出失败明细与修复指引；
 * - 第三方许可（INS-006）：点按钮才拉取；四组结构化清单（工具链 / Rust / npm / WebView2 固定版运行时，
 *   后端编译期内嵌自 `packaging/third-party-notices.json`）每组先列前 50 条、可展开；每条可按需
 *   「查看全文」（阶段 2(b) / TBD-23：`get_license_text` 读编译期内嵌的 `license-texts.json`，首次点击才解析），
 *   没有收录全文的包说明原因而不报错；内置编译器的许可汇总（licenses.txt）未随构建提供时同样说明而不报错；
 * - 清空学习进度（DAT-003/004）：双重确认后 `clear_progress`，成功即回到学习路径页（上下文整体替换）。
 */

import { App as AntdApp, InputNumber } from "antd";
import { useEffect, useMemo, useState } from "react";
import { useNavigate } from "react-router";

import { gateways, toIpcError, type IpcError } from "../gateways";
import type {
  LicenseText,
  NoticeEntry,
  NoticeGroup,
  ThirdPartyNotices,
  ToolchainIntegrityDetail,
  ToolchainState,
  UserContext,
} from "../gateways/types";
import { formatBytes, formatDateTime } from "../lib/format";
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

const NOTICE_GROUP_ORDER: NoticeGroup[] = ["toolchain", "rust", "npm", "webview2"];

const NOTICE_GROUP_LABEL: Record<NoticeGroup, string> = {
  toolchain: "内置编译器工具链（MSYS2 ucrt64）",
  rust: "Rust 依赖（crates.io）",
  npm: "npm 依赖",
  webview2: "Microsoft Edge WebView2 固定版运行时",
};

/** 每组先只列前 N 条（真实清单 npm 组 400+ 条），其余折叠到「显示全部」。 */
const NOTICE_COLLAPSED_COUNT = 50;

/** 一条许可全文的加载状态：首次展开才请求，之后只切换开合、不重复请求。 */
type LicenseTextState =
  | { status: "idle" }
  | { status: "loading" }
  | { status: "ready"; text: LicenseText }
  | { status: "missing" }
  | { status: "failed"; error: IpcError };

/**
 * 每条许可后的「查看全文」：按需 `get_license_text`（INS-006）。后端对没有收录全文的包返回 null →
 * 「未收录」说明；状态只在组件内，不建 store（与其它只读区块一致）。
 * 冒烟 / E2E 用 `data-license-state`（closed | loading | ready | missing | failed）等待。
 */
function NoticeTextToggle({ group, entry }: { group: NoticeGroup; entry: NoticeEntry }) {
  const [open, setOpen] = useState(false);
  const [state, setState] = useState<LicenseTextState>({ status: "idle" });

  const toggle = () => {
    if (open) {
      setOpen(false);
      return;
    }
    setOpen(true);
    if (state.status !== "idle") return;
    setState({ status: "loading" });
    void (async () => {
      try {
        const text = await gateways.progress.getLicenseText(group, entry.name, entry.version);
        setState(text === null ? { status: "missing" } : { status: "ready", text });
      } catch (caught) {
        setState({ status: "failed", error: toIpcError(caught) });
      }
    })();
  };

  const shownState: LicenseTextState["status"] | "closed" = open
    ? state.status === "idle"
      ? "loading"
      : state.status
    : "closed";

  return (
    <>
      {" "}
      <button
        type="button"
        className="notice-text-toggle"
        data-license-text={entry.name}
        data-license-group={group}
        data-license-state={shownState}
        aria-expanded={open}
        onClick={toggle}
      >
        {open ? "收起全文" : "查看全文"}
      </button>
      {open && state.status === "ready" ? (
        <pre className="license-text" data-license-text-body data-text-id={state.text.textId} data-file-name={state.text.fileName}>
          {state.text.text}
        </pre>
      ) : null}
      {open && state.status === "missing" ? (
        <p className="muted license-text-missing" data-license-text-missing>
          未收录全文：该包的发行文件里没有许可文本（或不是 UTF-8），许可证以上方的 SPDX 表达式 / 包页为准。
        </p>
      ) : null}
      {open && state.status === "failed" ? (
        <p className="error" role="alert">许可全文读取失败：{state.error.message}</p>
      ) : null}
    </>
  );
}

/** 一组结构化清单：`data-notice-count` 是整组条数（含折叠的），冒烟 / E2E 据此核对四组计数。 */
function NoticeGroupList({ group, entries }: { group: NoticeGroup; entries: NoticeEntry[] }) {
  const [expanded, setExpanded] = useState(false);
  const visible = expanded ? entries : entries.slice(0, NOTICE_COLLAPSED_COUNT);
  const hiddenCount = entries.length - visible.length;

  return (
    <section className="notice-group" data-notices-group={group} data-notice-count={entries.length}>
      <h3>{NOTICE_GROUP_LABEL[group]}<span className="muted">（{entries.length} 项）</span></h3>
      {entries.length === 0 ? <p className="muted">无记录。</p> : (
        <ul className="notice-list">
          {visible.map((entry) => (
            <li key={`${entry.name}@${entry.version}`} data-notice-name={entry.name}>
              <span className="notice-name">{entry.name}</span>{" "}
              <span className="notice-version">{entry.version}</span>{" — "}
              {entry.license !== null ? (
                <span className="notice-license">{entry.license}</span>
              ) : (
                <span className="notice-license notice-license-unknown">许可证未知</span>
              )}
              {entry.source !== null ? <span className="notice-source"> · {entry.source}</span> : null}
              <NoticeTextToggle group={group} entry={entry} />
            </li>
          ))}
        </ul>
      )}
      {hiddenCount > 0 ? (
        <button type="button" className="notice-expand" data-notices-expand={group} onClick={() => setExpanded(true)}>
          显示全部（还有 {hiddenCount} 项）
        </button>
      ) : null}
    </section>
  );
}

function ThirdPartyNoticesSection() {
  const [state, setState] = useState<NoticesState>({ status: "idle" });
  const notices = state.status === "ready" ? state.notices : null;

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
        Clearner 使用的全部第三方组件：内置编译器工具链、Rust 依赖、npm 依赖与 WebView2 固定版运行时的包级清单
        （名称 / 版本 / 许可证 / 来源页），每条可查看许可全文；另有内置编译器的许可汇总（licenses.txt）。
      </p>
      <div className="settings-row">
        <button type="button" data-notices-load disabled={state.status === "loading"} onClick={() => void load()}>
          {state.status === "loading" ? "正在读取…" : "查看许可"}
        </button>
      </div>
      {notices !== null ? (
        <>
          {notices.available && notices.text !== null ? (
            <pre className="notices" data-notices-text>{notices.text}</pre>
          ) : (
            <p className="muted" data-notices-unavailable role="status">
              内置编译器的许可全文未随本次构建提供（工具链缺失或文件不存在）；下方包级清单不受影响。
            </p>
          )}
          <div className="notice-groups">
            {NOTICE_GROUP_ORDER.map((group) => (
              <NoticeGroupList key={group} group={group} entries={notices[group]} />
            ))}
          </div>
        </>
      ) : null}
      {state.status === "failed" ? <div className="error" role="alert">许可清单读取失败：{state.error.message}</div> : null}
    </section>
  );
}

const TOOLCHAIN_STATE_LABEL: Record<ToolchainState, string> = {
  checking: "正在校验",
  ready: "已就绪",
  missing: "缺失",
  corrupt: "损坏",
};

const INTEGRITY_STAGE_TEXT: Record<ToolchainIntegrityDetail["stage"], string> = {
  manifest: "完整性清单 files.json 缺失或无法解析。",
  "manifest-changed": "清单与上次校验通过时不一致：工具链在校验后被替换或改动。",
  "key-files": "关键文件（bin/ 下与 cc1*）缺失或大小不符：",
  full: "全量 SHA-256 校验不通过，以下文件与清单不一致：",
  internal: "校验过程发生内部错误。",
};

/** 修复指引按状态区分；损坏只禁用判题，不影响阅读 / 编辑 / 测验（INS-003）。 */
const REPAIR_TEXT: Record<"missing" | "corrupt", string> = {
  missing: "内置编译器目录不存在。请重新安装 Clearner，安装包会释放完整的内置工具链。",
  corrupt: "内置编译器文件与清单不一致，运行 / 提交已禁用，阅读 / 编辑 / 测验不受影响。请重新安装 Clearner 恢复工具链，再点「重新校验完整性」。",
};

/** TBD-12（D33 方案 A）：完整性校验通过不代表 MSYS2 能处理当前 ANSI 代码页之外的路径，故常驻说明。 */
const ANSI_PATH_TEXT =
  "路径限制（TBD-12）：如果 Windows 用户名、安装目录或数据目录含当前系统 ANSI 代码页无法表示的字符（例如英文系统区域设置下的中文或 emoji 用户名），内置 GCC 会在编译时报 TOOLCHAIN_UNAVAILABLE。请改用纯 ASCII 用户名和安装路径，或把「系统区域设置」改为中文（简体，中国）；中文 Windows 默认配置不受影响。";

/** 明细最多展示的条数：后端已把每类截到 50 条，这里再截一次避免长列表撑爆设置页。 */
const INTEGRITY_LIST_LIMIT = 20;

interface IntegrityItem {
  path: string;
  reason: string;
}

/** 把四类失败明细合并成「路径 + 原因」，顺序与后端 `detail` 字段顺序一致。 */
function integrityItems(detail: ToolchainIntegrityDetail): IntegrityItem[] {
  return [
    ...detail.missing.map((path) => ({ path, reason: "缺失" })),
    ...detail.unreadable.map((path) => ({ path, reason: "无法读取" })),
    ...detail.sizeMismatch.map((item) => ({
      path: item.path,
      reason: `大小不符（期望 ${formatBytes(item.expectedBytes)}，实际 ${formatBytes(item.actualBytes)}）`,
    })),
    ...detail.hashMismatch.map((path) => ({ path, reason: "哈希不匹配" })),
  ];
}

function ToolchainSection() {
  const toolchain = useBootStore((state) => state.toolchain);
  const verifyToolchain = useBootStore((state) => state.verifyToolchain);
  const [verifying, setVerifying] = useState(false);
  const [error, setError] = useState<IpcError | null>(null);

  const runVerify = async () => {
    setVerifying(true);
    setError(null);
    try {
      await verifyToolchain();
    } catch (caught) {
      setError(toIpcError(caught));
    } finally {
      setVerifying(false);
    }
  };

  // 本地 `verifying` 覆盖点击到首个进度事件之间的空档；之后由事件推进的 `checking` 状态接管。
  const busy = verifying || toolchain.state === "checking";
  const items = toolchain.detail ? integrityItems(toolchain.detail) : [];
  const shown = items.slice(0, INTEGRITY_LIST_LIMIT);

  return (
    <section
      className="panel settings-section"
      data-settings-section="toolchain"
      data-toolchain-state={toolchain.state}
      aria-label="编译器工具链"
    >
      <h2>编译器工具链</h2>
      <dl className="settings-info">
        <dt>状态</dt>
        <dd>
          <span className={`toolchain toolchain-${toolchain.state}`}>{TOOLCHAIN_STATE_LABEL[toolchain.state]}</span>
          <span className="muted"> {toolchain.summary}</span>
        </dd>
        {toolchain.dir ? (
          <>
            <dt>目录</dt>
            <dd>{toolchain.dir}</dd>
          </>
        ) : null}
      </dl>
      {toolchain.state === "checking" && toolchain.progress ? (
        <div className="settings-row" data-toolchain-progress data-done={toolchain.progress.done} data-total={toolchain.progress.total}>
          <progress value={toolchain.progress.done} max={toolchain.progress.total} aria-label="完整性校验进度" />
          <span className="muted" role="status">
            正在校验 {toolchain.progress.done} / {toolchain.progress.total} 个文件…
          </span>
        </div>
      ) : null}
      {toolchain.verified ? (
        <p className="muted" data-toolchain-verified data-verified-at={toolchain.verified.verifiedAt} data-file-count={toolchain.verified.fileCount}>
          上次校验通过：{formatDateTime(toolchain.verified.verifiedAt)} · {toolchain.verified.fileCount} 个文件 ·{" "}
          {formatBytes(toolchain.verified.totalBytes)}
        </p>
      ) : null}
      <div className="settings-row">
        <button type="button" data-toolchain-verify disabled={busy} onClick={() => void runVerify()}>
          {verifying ? "正在校验…" : "重新校验完整性"}
        </button>
        <span className="muted">全量校验需数秒到十几秒；校验期间运行 / 提交暂不可用，阅读 / 编辑不受影响。</span>
      </div>
      {error ? <div className="error" role="alert">校验失败：{error.message}</div> : null}
      {toolchain.detail ? (
        <>
          <p className="error-text">{INTEGRITY_STAGE_TEXT[toolchain.detail.stage]}</p>
          {shown.length > 0 ? (
            <ul className="integrity-list" data-toolchain-detail>
              {shown.map((item, index) => (
                <li key={`${index}:${item.path}`} data-integrity-path={item.path}>
                  <code>{item.path}</code>
                  <span className="muted"> {item.reason}</span>
                </li>
              ))}
            </ul>
          ) : null}
          {items.length > shown.length ? (
            <p className="muted">
              仅列出前 {shown.length} 项，共 {items.length} 项{toolchain.detail.truncated ? "（后端明细已截断到前 50 条）" : ""}。
            </p>
          ) : null}
        </>
      ) : null}
      {toolchain.state === "missing" || toolchain.state === "corrupt" ? (
        <p data-toolchain-repair>{REPAIR_TEXT[toolchain.state]}</p>
      ) : null}
      <p className="muted" data-toolchain-path-limit>{ANSI_PATH_TEXT}</p>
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

      <ToolchainSection />

      <ThirdPartyNoticesSection />

      <section className="panel settings-section" data-settings-section="about" aria-label="关于">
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
