/**
 * 教程阅读页（LRN-002/004/007/010/011；架构 §9.1、§13.3）。
 *
 * - 工具栏：返回学习路径、标题、已读徽标 `[data-read]`、「标记为已读」`button.mark-read`（LRN-010 b）；
 * - 目录 `nav.toc`：按钮 + `scrollIntoView`（hash 路由下不能用 `<a href="#id">`），当前节 `aria-current`；
 * - 正文 `.tutorial-body` 自身滚动，`useReadingProgress` 据此判定已读（到底 ∧ 停留 ≥ 30 s）与阅读位置；
 * - 标题 `id` 由 `remarkExplicitAnchors` 从 `{#anchor-id}` 生成；正文下方列出本小单元练习（LRN-007 入口）。
 */

import { useEffect, useMemo, useRef } from "react";
import ReactMarkdown from "react-markdown";
import { Link, useParams } from "react-router";
import remarkGfm from "remark-gfm";

import { MarkdownLink } from "../components/markdown/MarkdownLink";
import { ProblemLink } from "../components/problem/ProblemLink";
import type { UserContext } from "../gateways/types";
import { ROUTES } from "../lib/routes";
import remarkExplicitAnchors from "../lib/remarkExplicitAnchors";
import { useReadingProgress } from "../lib/useReadingProgress";
import { useBootStore } from "../stores/bootStore";
import { useTutorialStore } from "../stores/tutorialStore";

export function TutorialPage() {
  const { tutorialId = "" } = useParams<"tutorialId">();
  const context = useBootStore((state) => state.context);
  const userContext = useMemo<UserContext | null>(
    () => (context?.user ? { userId: context.user.userId, sessionId: context.sessionId } : null),
    [context],
  );
  const entry = useTutorialStore((state) => state.tutorials[tutorialId]);
  const load = useTutorialStore((state) => state.load);

  useEffect(() => {
    if (userContext) {
      void load(userContext, tutorialId);
    }
  }, [userContext, tutorialId, load]);

  const bodyRef = useRef<HTMLDivElement>(null);
  const progress = useReadingProgress(bodyRef, tutorialId);

  const detail = entry?.detail ?? null;
  const status = entry?.status ?? "idle";
  const error = entry?.error ?? null;
  const saveError = entry?.saveError ?? null;

  const jumpTo = (anchor: string) => {
    bodyRef.current?.querySelector<HTMLElement>(`[id="${anchor}"]`)?.scrollIntoView({ block: "start" });
  };

  return (
    <main className="tutorial-page" data-route="tutorial" data-tutorial-id={tutorialId}>
      <div className="tutorial-toolbar">
        <Link to={ROUTES.home} className="link">← 学习路径</Link>
        <h1 className="tutorial-title">{detail?.title ?? "教程"}</h1>
        {detail ? (
          <span className="muted">约 {detail.readingMinutes} 分钟 · 内容版本 {detail.contentVersion}</span>
        ) : null}
        <span className="spacer" />
        <span className={`tag${progress.read ? " tag-ok" : ""}`} data-read={progress.read ? "true" : "false"}>
          {progress.read ? "已读" : "未读"}
        </span>
        <button
          type="button"
          className="mark-read"
          onClick={() => void progress.markRead()}
          disabled={!detail || progress.read || entry?.saving === true}
        >
          标记为已读
        </button>
      </div>

      {status === "failed" ? (
        <div className="error" role="alert">
          教程载入失败：{error?.message}
          {error?.code === "CONTENT_NOT_FOUND" ? (
            <>
              {" "}
              <Link to={ROUTES.home} className="link">返回学习路径</Link>
            </>
          ) : (
            <>
              {" "}
              <button
                type="button"
                className="link"
                onClick={() => {
                  if (userContext) {
                    void load(userContext, tutorialId);
                  }
                }}
              >
                重试
              </button>
            </>
          )}
        </div>
      ) : null}
      {saveError ? <div className="error" role="alert">阅读进度保存失败：{saveError.message}</div> : null}
      {status === "loading" && !detail ? <div className="muted list-status">正在载入教程…</div> : null}

      {detail ? (
        <>
          <div className="tutorial-grid">
            <nav className="toc" aria-label="目录">
              {detail.headings.map((heading) => {
                const active = heading.anchor === progress.activeAnchor;
                return (
                  <button
                    type="button"
                    key={heading.anchor}
                    data-anchor={heading.anchor}
                    className={`toc-entry toc-level-${heading.level}${active ? " active" : ""}`}
                    {...(active ? { "aria-current": "location" } : {})}
                    onClick={() => jumpTo(heading.anchor)}
                  >
                    {heading.text}
                  </button>
                );
              })}
            </nav>
            <article className="panel markdown tutorial-body" ref={bodyRef} aria-label="教程正文">
              <ReactMarkdown remarkPlugins={[remarkExplicitAnchors, remarkGfm]} components={{ a: MarkdownLink }}>
                {detail.markdown}
              </ReactMarkdown>
            </article>
          </div>

          <section className="panel tutorial-problems" aria-label="本节练习">
            <h2>本节练习</h2>
            {detail.problems.length === 0 ? (
              <p className="muted">本节没有练习。</p>
            ) : (
              <ul className="problem-items">
                {detail.problems.map((problem) => (
                  <li key={problem.problemId} className="problem-item">
                    <ProblemLink problem={problem} />
                  </li>
                ))}
              </ul>
            )}
          </section>
        </>
      ) : null}
    </main>
  );
}
