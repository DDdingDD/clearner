/**
 * 工作区（架构 §7.3、§8.2、§9.2）：题面 | 编辑器 | 结果。
 * 自动保存、判题（运行/提交/取消）、关闭握手在这里接线；所有状态分别在 boot/save/judge store。
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { SaveStateBadge } from "../components/common/SaveStateBadge";
import { CodeEditor, type CodeEditorHandle } from "../components/editor/CodeEditor";
import { ProblemPanel } from "../components/problem/ProblemPanel";
import { ResultPanel } from "../components/result/ResultPanel";
import { eventListeners } from "../gateways/events";
import { toIpcError, type IpcError } from "../gateways/ipc";
import { gateways } from "../gateways/local-gateway";
import type { CodeSnapshot, JudgeMode, UserContext } from "../gateways/types";
import { AutosaveController } from "../lib/autosave";
import { markStartup } from "../lib/marks";
import { useTauriEvent } from "../lib/useTauriEvent";
import { useBootStore } from "../stores/bootStore";
import { useJudgeStore } from "../stores/judgeStore";
import { useSaveStore } from "../stores/saveStore";

const TOOLCHAIN_LABEL = { checking: "检测编译器…", ready: "编译器就绪", missing: "编译器缺失" } as const;

export function WorkspacePage() {
  const context = useBootStore((state) => state.context);
  const toolchainState = useBootStore((state) => state.toolchain.state);
  const toolchainSummary = useBootStore((state) => state.toolchain.summary);
  const saveSnapshot = useSaveStore((state) => state.snapshots[problemIdOf(context)]);
  const problemId = problemIdOf(context);
  const userContext = useMemo<UserContext | null>(
    () => (context?.user ? { userId: context.user.userId, sessionId: context.sessionId } : null),
    [context],
  );

  const [snapshot, setSnapshot] = useState<CodeSnapshot | null>(null);
  const [loadError, setLoadError] = useState<IpcError | null>(null);
  const [reloadToken, setReloadToken] = useState(0);
  const [notice, setNotice] = useState<IpcError | null>(null);
  const [closing, setClosing] = useState(false);
  const [closeError, setCloseError] = useState<IpcError | null>(null);
  const editorRef = useRef<CodeEditorHandle>(null);
  const readyReported = useRef(false);

  const autosave = useMemo(
    () => new AutosaveController({ onSave: (source) => useSaveStore.getState().enqueue(problemId, source) }),
    [problemId],
  );
  useEffect(() => () => autosave.dispose(), [autosave]);

  const load = useCallback(async () => {
    if (!userContext) {
      return;
    }
    try {
      const loaded = await gateways.code.load(userContext, problemId);
      setSnapshot(loaded);
      setLoadError(null);
      useSaveStore.getState().bind(problemId, userContext, loaded.generation, loaded.revision);
      autosave.markSaved(loaded.source);
    } catch (caught) {
      setLoadError(toIpcError(caught));
    }
  }, [userContext, problemId, autosave]);

  const reload = useCallback(() => {
    setReloadToken((token) => token + 1);
    void load();
  }, [load]);

  useEffect(() => {
    void load();
  }, [load]);

  // 重连兜底：恢复上次报告 / 运行中任务。
  useEffect(() => {
    if (!userContext) {
      return;
    }
    void gateways.judge
      .current(userContext)
      .then((current) => useJudgeStore.getState().restore(current))
      .catch(() => undefined);
  }, [userContext]);

  useTauriEvent(eventListeners.onJudgeEvent, (event) => useJudgeStore.getState().accept(event));

  // 关闭握手（TBD-22）：决定权在 Rust；前端只负责刷保存队列后确认或中止。
  useTauriEvent(eventListeners.onCloseRequested, async (payload) => {
    setCloseError(null);
    setClosing(true);
    autosave.flush();
    try {
      await useSaveStore.getState().flushAll();
    } catch (caught) {
      // 保存失败必须中止关闭，窗口与内容保留（架构 §9.2 第 2 步）。
      const error = toIpcError(caught);
      setCloseError(error);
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

  const cancel = useCallback(async () => {
    if (userContext) {
      await useJudgeStore.getState().cancel(userContext);
    }
  }, [userContext]);

  const jumpTo = useCallback((line: number, column: number) => editorRef.current?.jumpTo(line, column), []);

  const handleReady = useCallback(() => {
    if (readyReported.current) {
      return;
    }
    readyReported.current = true;
    markStartup("workspace-ready", problemId);
  }, [problemId]);

  return (
    <main className="workspace">
      <header className="workspace-header">
        <span className="brand">Clearner</span>
        {context?.user ? <span className="muted display-name">{context.user.displayName}</span> : null}
        <span className="spacer" />
        <span className={`toolchain toolchain-${toolchainState}`} title={toolchainSummary}>
          {TOOLCHAIN_LABEL[toolchainState]}
        </span>
        <SaveStateBadge
          state={saveSnapshot?.state ?? "idle"}
          error={saveSnapshot?.error ?? null}
          onReload={reload}
        />
      </header>

      {context?.lastShutdownClean === false ? (
        <div className="notice" role="status">上次未正常退出；未保存的修改可能已丢失。</div>
      ) : null}
      {loadError ? (
        <div className="error" role="alert">
          代码载入失败：{loadError.message}
          <button type="button" className="link" onClick={reload}>重试</button>
        </div>
      ) : null}
      {closeError ? (
        <div className="error sticky" role="alert">已取消关闭：{closeError.message}</div>
      ) : null}
      {closing ? (
        <div className="overlay" role="status">正在保存并退出…</div>
      ) : null}

      <div className="workspace-grid">
        {snapshot ? <ProblemPanel problem={snapshot.problem} /> : <section className="panel muted">正在载入题目…</section>}
        <section className="panel editor-panel" aria-label="编辑器">
          {snapshot ? (
            <CodeEditor
              key={`${problemId}:${reloadToken}`}
              ref={editorRef}
              initialSource={snapshot.source}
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
          toolchainState={toolchainState}
          toolchainSummary={toolchainSummary}
          onJudge={(mode) => void judge(mode)}
          onCancel={() => void cancel()}
          onJumpTo={jumpTo}
          notice={notice}
        />
      </div>
    </main>
  );
}

function problemIdOf(context: { problemIds: string[] } | null): string {
  return context?.problemIds[0] ?? "hello-sum";
}
