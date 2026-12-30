/**
 * 工作区（架构 §7.3、§8.2、§9.2）：题面 + 提示 | 编辑器 | 结果。
 * 题目来自路由参数；自动保存、判题（运行/提交/取消）在这里接线，状态分别在 boot/save/judge/problem store。
 *
 * - 进入：`load_code` 与 `get_problem` 并行；离开前 `flush(problemId)`，失败则阻止跳转（§7.3 第 10 条）；
 *   重启后上一任务只剩摘要时经 `lastTaskId → get_judge_result` 恢复到结果面板（JDG-011）；
 * - 参考解答 / 重置都经二次确认（store 只在 `confirming` 状态下才允许调用网关）；
 *   重置后用返回的行重新绑定并重建编辑器（RST-007、SAV-005）；
 * - 字号来自 `settingsStore`（EDT-003）：编辑器 `Ctrl+=` / `Ctrl+-` 经这里回到 store，与设置页同步。
 */

import { App as AntdApp } from "antd";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Link, useBlocker, useParams } from "react-router";

import { SaveStateBadge } from "../components/common/SaveStateBadge";
import { CodeEditor, type CodeEditorHandle } from "../components/editor/CodeEditor";
import { HintsPanel } from "../components/problem/HintsPanel";
import { ProblemPanel } from "../components/problem/ProblemPanel";
import { SolutionModal } from "../components/problem/SolutionModal";
import { ResultPanel } from "../components/result/ResultPanel";
import { gateways, toIpcError, type IpcError } from "../gateways";
import type { CodeSnapshot, JudgeMode, UserContext } from "../gateways/types";
import { ROUTES } from "../lib/routes";
import { AutosaveController } from "../lib/autosave";
import { markStartup } from "../lib/marks";
import { notifySessionExpired } from "../lib/session";
import { useBootStore, currentUserContext } from "../stores/bootStore";
import { useJudgeStore } from "../stores/judgeStore";
import { useProblemStore } from "../stores/problemStore";
import { useSaveStore } from "../stores/saveStore";
import { useSettingsStore } from "../stores/settingsStore";

export function WorkspacePage() {
  const { problemId = "" } = useParams<"problemId">();
  const context = useBootStore((state) => state.context);
  const toolchainState = useBootStore((state) => state.toolchain.state);
  const toolchainSummary = useBootStore((state) => state.toolchain.summary);
  const userContext = useMemo<UserContext | null>(
    () => (context?.user ? { userId: context.user.userId, sessionId: context.sessionId } : null),
    [context],
  );
  const saveSnapshot = useSaveStore((state) => state.snapshots[problemId]);
  const detail = useProblemStore((state) => state.detail);
  const detailStatus = useProblemStore((state) => state.detailStatus);
  const detailError = useProblemStore((state) => state.detailError);
  const solution = useProblemStore((state) => state.solution);
  const judgeProblemId = useJudgeStore((state) => state.problemId);
  const judgePhase = useJudgeStore((state) => state.phase);
  const judgeTaskId = useJudgeStore((state) => state.taskId);
  const judgeRunning = judgeTaskId !== null && judgePhase !== null;
  const fontSize = useSettingsStore((state) => state.fontSize);
  const { modal } = AntdApp.useApp();

  const [snapshot, setSnapshot] = useState<CodeSnapshot | null>(null);
  const [loadError, setLoadError] = useState<IpcError | null>(null);
  const [notice, setNotice] = useState<IpcError | null>(null);
  const [solutionOpen, setSolutionOpen] = useState(false);
  const [reloadToken, setReloadToken] = useState(0);
  const editorRef = useRef<CodeEditorHandle>(null);
  const readyReported = useRef<string | null>(null);

  const autosave = useMemo(
    () => new AutosaveController({ onSave: (source) => useSaveStore.getState().enqueue(problemId, source) }),
    [problemId],
  );
  useEffect(() => () => autosave.dispose(), [autosave]);
  // 关闭握手在 Root 层：通过刷盘钩子把去抖中的文本送进队列。
  useEffect(() => useSaveStore.getState().registerFlushHook(() => autosave.flush()), [autosave]);

  const loadCode = useCallback(async () => {
    if (!userContext) {
      return;
    }
    try {
      const code = await gateways.code.load(userContext, problemId);
      setSnapshot(code);
      setLoadError(null);
      useSaveStore.getState().bind(problemId, userContext, code.generation, code.revision);
      autosave.markSaved(code.source);
    } catch (caught) {
      setSnapshot(null);
      setLoadError(toIpcError(caught));
    }
  }, [userContext, problemId, autosave]);

  useEffect(() => {
    void loadCode();
  }, [loadCode]);

  const { loadDetail, clearDetail, requestSolution, confirmSolution, cancelSolution, requestReset, confirmReset, cancelReset } =
    useProblemStore.getState();
  useEffect(() => {
    if (userContext) {
      void loadDetail(userContext, problemId);
    }
    return () => clearDetail();
  }, [userContext, problemId, loadDetail, clearDetail]);

  const reload = useCallback(() => {
    setReloadToken((token) => token + 1);
    if (userContext) {
      void loadDetail(userContext, problemId);
    }
    void loadCode();
  }, [userContext, problemId, loadCode, loadDetail]);

  // 重启后较早的任务只剩摘要（JDG-011）：题面的 lastTaskId → get_judge_result → restoreSummary；
  // 已有完整报告（本次会话 / get_current_judge 兜底）或任务进行中时不取。
  const lastTaskId = detail?.lastTaskId ?? null;
  const lastReportTaskId = useJudgeStore((state) => state.lastReport?.taskId ?? null);
  const restoredTaskId = useJudgeStore((state) => state.restoredSummary?.taskId ?? null);
  useEffect(() => {
    if (!userContext || !lastTaskId || judgeRunning || lastReportTaskId === lastTaskId || restoredTaskId === lastTaskId) {
      return;
    }
    let cancelled = false;
    gateways.judge
      .result(userContext, lastTaskId)
      .then((result) => {
        if (!cancelled && result && result.report === null) {
          useJudgeStore.getState().restoreSummary(result);
        }
      })
      .catch((caught: unknown) => notifySessionExpired(caught));
    return () => {
      cancelled = true;
    };
  }, [userContext, lastTaskId, lastReportTaskId, restoredTaskId, judgeRunning]);

  // 离开路由前刷盘：失败阻止跳转并保留页面（架构 §7.3 第 10 条）。
  const blocker = useBlocker(({ currentLocation, nextLocation }) => currentLocation.pathname !== nextLocation.pathname);
  useEffect(() => {
    if (blocker.state !== "blocked") {
      return;
    }
    let cancelled = false;
    void (async () => {
      autosave.flush();
      try {
        await useSaveStore.getState().flush(problemId);
        if (!cancelled) {
          blocker.proceed();
        }
      } catch (caught) {
        if (!cancelled) {
          setNotice(toIpcError(caught));
          blocker.reset();
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [blocker, autosave, problemId]);

  const judge = useCallback(
    async (mode: JudgeMode) => {
      const ctx = userContext;
      const editor = editorRef.current;
      if (!ctx || !editor) {
        return;
      }
      setNotice(null);
      autosave.flush();
      try {
        await useSaveStore.getState().flush(problemId);
      } catch (caught) {
        // SAV-004：保存失败不得启动判题。
        setNotice(toIpcError(caught));
        return;
      }
      const saved = useSaveStore.getState().snapshots[problemId];
      const source = editor.getValue();
      const result = await useJudgeStore.getState().start(ctx, mode, {
        problemId,
        source,
        generation: saved?.generation ?? snapshot?.generation ?? 0,
        revision: saved?.revision ?? snapshot?.revision ?? 0,
      });
      if (result) {
        useSaveStore.getState().adopt(problemId, result.code);
        autosave.markSaved(source);
      }
    },
    [userContext, problemId, autosave, snapshot],
  );

  const cancelJudge = useCallback(async () => {
    const ctx = currentUserContext();
    if (ctx) {
      await useJudgeStore.getState().cancel(ctx);
    }
  }, []);

  const jumpTo = useCallback((line: number, column: number) => editorRef.current?.jumpTo(line, column), []);

  // Ctrl+= / Ctrl+-：字号经 settingsStore 乐观更新并持久化（EDT-003），与设置页共用。
  const changeFontSize = useCallback((size: number) => {
    const ctx = currentUserContext();
    if (ctx) {
      void useSettingsStore.getState().setFontSize(ctx, size);
    }
  }, []);

  const handleReady = useCallback(() => {
    if (readyReported.current === problemId) {
      return;
    }
    readyReported.current = problemId;
    markStartup("workspace-ready", problemId);
  }, [problemId]);

  // 参考解答：确认 → get_solution → 展示（RST-008）。
  const showSolution = () => {
    const ctx = currentUserContext();
    if (!ctx) {
      return;
    }
    requestSolution();
    modal.confirm({
      title: "查看参考解答？",
      content: "解答会直接给出完整程序与思路。建议先自己尝试、逐级展开提示，再看解答。",
      okText: "查看解答",
      cancelText: "再想想",
      onOk: async () => {
        const result = await confirmSolution(ctx);
        if (result) {
          setSolutionOpen(true);
        } else {
          modal.error({
            title: "解答载入失败",
            content: useProblemStore.getState().solutionError?.message ?? "未知错误",
          });
        }
      },
      onCancel: () => cancelSolution(),
    });
  };

  // 重置：确认 → reset_code → 用返回的行重新绑定并重建编辑器（SAV-005）。
  const resetCode = () => {
    const ctx = currentUserContext();
    const generation = useSaveStore.getState().snapshots[problemId]?.generation ?? snapshot?.generation;
    if (!ctx || generation === undefined) {
      return;
    }
    requestReset();
    modal.confirm({
      title: "重置为模板？",
      content: "编辑器里的当前代码会被模板覆盖；已经通过的提交记录不受影响。",
      okText: "重置",
      okButtonProps: { danger: true },
      cancelText: "取消",
      onOk: async () => {
        const result = await confirmReset(ctx, problemId, generation);
        if (!result) {
          modal.error({
            title: "重置失败",
            content: useProblemStore.getState().resetError?.message ?? "未知错误",
          });
          return;
        }
        autosave.flush();
        useSaveStore.getState().bind(problemId, ctx, result.row.generation, result.row.revision);
        autosave.markSaved(result.template);
        setSnapshot({
          problemId,
          source: result.template,
          generation: result.row.generation,
          revision: result.row.revision,
        });
        setReloadToken((token) => token + 1);
      },
      onCancel: () => cancelReset(),
    });
  };

  const foreignTask = judgeProblemId !== null && judgeProblemId !== problemId && judgeRunning;

  return (
    <main className="workspace" data-route="workspace" data-problem-id={problemId}>
      <div className="workspace-toolbar">
        <Link to={ROUTES.problems} className="link">← 练习列表</Link>
        {foreignTask ? (
          <span className="notice" role="status">
            另一题（{judgeProblemId}）的判题正在进行
            <button type="button" className="link" onClick={() => void cancelJudge()}>取消它</button>
          </span>
        ) : null}
        <span className="spacer" />
        <SaveStateBadge
          state={saveSnapshot?.state ?? "idle"}
          error={saveSnapshot?.error ?? null}
          onReload={reload}
        />
        <button type="button" onClick={showSolution} disabled={detailStatus !== "ready"}>
          参考解答
        </button>
        <button type="button" onClick={resetCode} disabled={!snapshot}>
          重置为模板
        </button>
      </div>

      {loadError ? (
        <div className="error" role="alert">
          载入失败：{loadError.message}
          {loadError.code === "CONTENT_NOT_FOUND" ? (
            <>
              {" "}
              <Link to={ROUTES.problems} className="link">返回练习列表</Link>
            </>
          ) : (
            <>
              {" "}
              <button type="button" className="link" onClick={reload}>重试</button>
            </>
          )}
        </div>
      ) : null}

      <div className="workspace-grid">
        <div className="left-column">
          {detail ? (
            <ProblemPanel problem={detail} />
          ) : (
            <section className="panel muted">
              {detailStatus === "failed" ? `题面载入失败：${detailError?.message ?? ""}` : "正在载入题目…"}
            </section>
          )}
          <HintsPanel />
        </div>
        <section className="panel editor-panel" aria-label="编辑器">
          {snapshot ? (
            <CodeEditor
              key={`${problemId}:${reloadToken}`}
              ref={editorRef}
              initialSource={snapshot.source}
              fontSize={fontSize}
              onFontSizeChange={changeFontSize}
              onChange={(source, composing) => {
                if (composing !== autosave.isComposing) {
                  if (composing) {
                    autosave.compositionStart();
                  } else {
                    autosave.compositionEnd();
                  }
                }
                autosave.onChange(source);
              }}
              onComposition={(composing) => {
                if (composing) {
                  autosave.compositionStart();
                } else {
                  autosave.compositionEnd();
                }
              }}
              onFlushRequest={() => autosave.flush()}
              onReady={handleReady}
            />
          ) : (
            <div className="muted">正在载入代码…</div>
          )}
        </section>
        <ResultPanel
          problemId={problemId}
          toolchainState={toolchainState}
          toolchainSummary={toolchainSummary}
          onJudge={(mode) => void judge(mode)}
          onCancel={() => void cancelJudge()}
          onJumpTo={jumpTo}
          notice={notice}
        />
      </div>

      <SolutionModal solution={solution} open={solutionOpen} onClose={() => setSolutionOpen(false)} />
    </main>
  );
}
