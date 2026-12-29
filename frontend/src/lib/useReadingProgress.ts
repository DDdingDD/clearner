/**
 * 阅读进度 hook（LRN-010/011；架构 §9.1）：判定逻辑都在 `readingProgress.ts`，
 * 这里只把滚动容器、计时器与 store 接起来，页面保持「只做展示与编排」。
 *
 * - 滚动（rAF 节流）更新当前锚点与「已到底」；
 * - 1 s tick + `visibilitychange` 驱动停留计时，满足「到底 ∧ 停留 ≥ 30 s」即自动标记已读（LRN-010 a）；
 * - 阅读位置只在「有变化」时写：unmount 与关闭握手（`saveStore` 刷盘钩子）各一次，无周期写；
 *   写失败不阻止导航；
 * - 恢复位置：正文就绪后 `scrollIntoView`；随后量到的锚点等于已写值，不会触发写。
 */

import { useCallback, useEffect, useRef, useState, type RefObject } from "react";

import { currentUserContext } from "../stores/bootStore";
import { useSaveStore } from "../stores/saveStore";
import { useTutorialStore } from "../stores/tutorialStore";
import {
  currentAnchor,
  initialReadingState,
  reachedEnd,
  shouldMarkRead,
  tick,
  type HeadingPosition,
} from "./readingProgress";

const TICK_MS = 1000;

/** 正文里带 id 的标题及其相对滚动容器内容原点的纵坐标（文档顺序）。 */
function headingPositions(container: HTMLElement): HeadingPosition[] {
  const base = container.getBoundingClientRect().top;
  return Array.from(
    container.querySelectorAll<HTMLElement>("h1[id],h2[id],h3[id],h4[id],h5[id],h6[id]"),
  ).map((heading) => ({
    anchor: heading.id,
    top: heading.getBoundingClientRect().top - base + container.scrollTop,
  }));
}

export interface ReadingProgress {
  /** 「标记为已读」（LRN-010 b）；已读时不再发请求。 */
  markRead(): void;
  /** 目录高亮用的当前锚点；正文未就绪时为 null。 */
  activeAnchor: string | null;
  read: boolean;
}

export function useReadingProgress(
  scrollParentRef: RefObject<HTMLElement | null>,
  tutorialId: string,
): ReadingProgress {
  const entry = useTutorialStore((state) => state.tutorials[tutorialId]);
  const status = entry?.status ?? "idle";
  const read = entry?.read ?? false;
  const [activeAnchor, setActiveAnchor] = useState<string | null>(null);

  const readingRef = useRef(initialReadingState());
  const pendingAnchorRef = useRef<string | null>(null);
  const frameRef = useRef<number | null>(null);
  const measureRef = useRef<(() => void) | null>(null);
  const mountedForRef = useRef<string | null>(null);
  const restoredForRef = useRef<string | null>(null);

  const markRead = useCallback(async (): Promise<boolean> => {
    const ctx = currentUserContext();
    if (!ctx) {
      return false;
    }
    return useTutorialStore.getState().markRead(ctx, tutorialId);
  }, [tutorialId]);

  // 滚动：rAF 节流，记录当前锚点（待写）与是否到底。
  // 正文只在教程就绪后才渲染，所以要跟着 `status` 重挂监听（首次渲染时容器还不存在）。
  useEffect(() => {
    const container = scrollParentRef.current;
    if (!container) {
      return;
    }
    const view = container.ownerDocument.defaultView;
    const measure = () => {
      frameRef.current = null;
      const anchor = currentAnchor(headingPositions(container), container.scrollTop);
      if (anchor !== null) {
        setActiveAnchor(anchor);
        pendingAnchorRef.current = anchor;
      }
      readingRef.current = {
        ...readingRef.current,
        reachedEnd: reachedEnd(container.scrollTop, container.clientHeight, container.scrollHeight),
      };
    };
    measureRef.current = measure;
    const schedule = () => {
      if (frameRef.current === null) {
        frameRef.current = view?.requestAnimationFrame(measure) ?? null;
      }
    };
    container.addEventListener("scroll", schedule, { passive: true });
    return () => {
      container.removeEventListener("scroll", schedule);
      if (frameRef.current !== null) {
        view?.cancelAnimationFrame(frameRef.current);
      }
      frameRef.current = null;
      measureRef.current = null;
    };
  }, [scrollParentRef, status]);

  // 计时：1 s tick + visibilitychange；满足已读判定即写（store 对已读去重，不会反复请求）。
  useEffect(() => {
    const doc = scrollParentRef.current?.ownerDocument ?? document;
    const view = doc.defaultView;
    const onTick = () => {
      readingRef.current = tick(
        readingRef.current,
        view?.performance.now() ?? Date.now(),
        doc.visibilityState === "visible",
      );
      if (shouldMarkRead(readingRef.current)) {
        void markRead();
      }
    };
    const timer = view?.setInterval(onTick, TICK_MS);
    doc.addEventListener("visibilitychange", onTick);
    return () => {
      if (timer !== undefined) {
        view?.clearInterval(timer);
      }
      doc.removeEventListener("visibilitychange", onTick);
    };
  }, [markRead]);

  // 正文就绪：恢复上次阅读位置，再量一次（锚点等于已写值，不触发写）。
  useEffect(() => {
    const container = scrollParentRef.current;
    if (!container || status !== "ready" || restoredForRef.current === tutorialId) {
      return;
    }
    restoredForRef.current = tutorialId;
    const anchor = useTutorialStore.getState().tutorials[tutorialId]?.detail?.lastAnchor;
    if (anchor !== null && anchor !== undefined) {
      container.querySelector<HTMLElement>(`[id="${anchor}"]`)?.scrollIntoView();
    }
    measureRef.current?.();
  }, [scrollParentRef, status, tutorialId]);

  // 阅读位置写回：换教程时清零；卸载与关闭握手各 flush 一次。
  useEffect(() => {
    if (mountedForRef.current !== tutorialId) {
      mountedForRef.current = tutorialId;
      restoredForRef.current = null;
      readingRef.current = initialReadingState();
      pendingAnchorRef.current = null;
      setActiveAnchor(null);
    }
    const flush = async (): Promise<void> => {
      const anchor = pendingAnchorRef.current;
      pendingAnchorRef.current = null;
      if (anchor === null) {
        return;
      }
      const ctx = currentUserContext();
      if (!ctx) {
        return;
      }
      const written = await useTutorialStore.getState().savePosition(ctx, tutorialId, anchor);
      // 真失败（关闸、库错）时保留待写位置，让关闭握手的 flush 再试；「与已写值相同」不算失败。
      if (!written && useTutorialStore.getState().tutorials[tutorialId]?.saveError) {
        pendingAnchorRef.current = anchor;
      }
    };
    const unregister = useSaveStore.getState().registerFlushHook(flush);
    return () => {
      unregister();
      void flush();
    };
  }, [tutorialId]);

  return { markRead: () => void markRead(), activeAnchor, read };
}
