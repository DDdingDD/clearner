import { describe, expect, it } from "vitest";

import {
  ANCHOR_SLACK_PX,
  READ_DWELL_MS,
  currentAnchor,
  initialReadingState,
  reachedEnd,
  shouldMarkRead,
  tick,
} from "./readingProgress";

const SECOND = 1000;

describe("阅读停留计时（LRN-010 a）", () => {
  it("只在可见时累计；不可见期间只刷新 lastTickMs", () => {
    let state = initialReadingState();
    state = tick(state, 0, true);
    expect(state.dwellMs).toBe(0);
    state = tick(state, 10 * SECOND, true);
    expect(state.dwellMs).toBe(10 * SECOND);
    // 切走 40 s：不累计，但计时起点挪到现在。
    state = tick(state, 50 * SECOND, false);
    expect(state.dwellMs).toBe(10 * SECOND);
    expect(state.lastTickMs).toBe(50 * SECOND);
    state = tick(state, 60 * SECOND, true);
    expect(state.dwellMs).toBe(20 * SECOND);
  });

  it("到底 ∧ 累计 ≥ 30 s 才算已读；29 999 不算、30 000 算；未到底不算", () => {
    const justBelow = tick({ ...initialReadingState(), reachedEnd: true }, 0, true);
    expect(shouldMarkRead({ ...justBelow, dwellMs: READ_DWELL_MS - 1 })).toBe(false);
    expect(shouldMarkRead({ ...justBelow, dwellMs: READ_DWELL_MS })).toBe(true);
    expect(shouldMarkRead({ ...justBelow, dwellMs: READ_DWELL_MS * 10, reachedEnd: false })).toBe(false);
  });

  it("到底判定留 2 px 容差", () => {
    expect(reachedEnd(0, 500, 2000)).toBe(false);
    expect(reachedEnd(1500, 500, 2000)).toBe(true);
    expect(reachedEnd(1498, 500, 2000)).toBe(true);
    expect(reachedEnd(1497, 500, 2000)).toBe(false);
  });
});

describe("当前锚点（LRN-011）", () => {
  const headings = [
    { anchor: "start", top: 100 },
    { anchor: "include", top: 400 },
    { anchor: "main", top: 900 },
  ];

  it("页首落在第一个标题；视口顶部之下最近的标题是当前位置；全部滚过则停在最后一个", () => {
    expect(currentAnchor(headings, 0)).toBe("start");
    expect(currentAnchor(headings, 300)).toBe("start");
    expect(currentAnchor(headings, 400 + ANCHOR_SLACK_PX)).toBe("include");
    expect(currentAnchor(headings, 5000)).toBe("main");
    expect(currentAnchor([], 0)).toBeNull();
  });

  it("标题刚到视口顶部附近（提前量内）就算进入该节", () => {
    expect(currentAnchor(headings, 400 + ANCHOR_SLACK_PX - 1)).toBe("include");
    expect(currentAnchor(headings, 400 - ANCHOR_SLACK_PX - 1)).toBe("start");
  });
});
