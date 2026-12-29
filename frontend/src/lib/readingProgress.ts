/**
 * 阅读进度的纯判定逻辑（SRS LRN-010/011；架构 §9.1 派生表），不碰 DOM 与 store。
 *
 * - 已读 (a)：「正文滚动到底」∧「本次访问累计可见停留 ≥ 30 s」（只按本次访问计，不落列）；
 * - 阅读位置：视口顶部所在的那个标题（最后一个已滚过的标题），页首落在第一个标题；
 * - 不可见（窗口最小化 / 切走）的时间不累计：`tick` 在不可见时只刷新 `lastTickMs`。
 */

export const READ_DWELL_MS = 30_000;

/** 到底判定的像素容差（亚像素布局与缩放下 scrollTop + clientHeight 可能差 1–2 px）。 */
export const END_TOLERANCE_PX = 2;

/** 当前锚点允许的提前量：标题刚到视口顶部附近就算进入该节。 */
export const ANCHOR_SLACK_PX = 8;

export interface ReadingState {
  /** 本次访问累计的可见停留毫秒数。 */
  dwellMs: number;
  reachedEnd: boolean;
  /** 上次 tick 的时刻；null 表示尚未开始计时。 */
  lastTickMs: number | null;
}

export function initialReadingState(): ReadingState {
  return { dwellMs: 0, reachedEnd: false, lastTickMs: null };
}

/** 推进停留计时：只有 `visible` 为 true 时把距上次 tick 的时间累加进去。 */
export function tick(state: ReadingState, nowMs: number, visible: boolean): ReadingState {
  const last = state.lastTickMs ?? nowMs;
  const delta = visible ? Math.max(0, nowMs - last) : 0;
  return { ...state, dwellMs: state.dwellMs + delta, lastTickMs: nowMs };
}

export function shouldMarkRead(state: ReadingState): boolean {
  return state.reachedEnd && state.dwellMs >= READ_DWELL_MS;
}

/** 滚动容器是否已到底。 */
export function reachedEnd(scrollTop: number, clientHeight: number, scrollHeight: number): boolean {
  return scrollTop + clientHeight >= scrollHeight - END_TOLERANCE_PX;
}

export interface HeadingPosition {
  anchor: string;
  /** 相对滚动容器内容原点的纵坐标（按文档顺序递增）。 */
  top: number;
}

/**
 * 视口顶部所在的标题：最后一个 `top` 不超过 `scrollTop`（含提前量）的标题；
 * 一个都没有（页首）时取第一个；没有标题时为 null。
 */
export function currentAnchor(headings: HeadingPosition[], scrollTop: number): string | null {
  const first = headings[0];
  if (!first) {
    return null;
  }
  let current = first.anchor;
  for (const heading of headings) {
    if (heading.top > scrollTop + ANCHOR_SLACK_PX) {
      break;
    }
    current = heading.anchor;
  }
  return current;
}
