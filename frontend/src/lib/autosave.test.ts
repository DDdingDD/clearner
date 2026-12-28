import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { AutosaveController, AUTOSAVE_DELAY_MS } from "./autosave";

describe("AutosaveController", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("停手 800 ms 后保存最新文本，且只保存一次", () => {
    const saved: string[] = [];
    const controller = new AutosaveController({ onSave: (source) => saved.push(source) });
    controller.onChange("a");
    vi.advanceTimersByTime(300);
    controller.onChange("ab");
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS - 1);
    expect(saved).toEqual([]);
    vi.advanceTimersByTime(1);
    expect(saved).toEqual(["ab"]);
    expect(controller.pending).toBe(false);
  });

  it("文本与最近一次保存相同时不再触发保存", () => {
    const saved: string[] = [];
    const controller = new AutosaveController({ onSave: (source) => saved.push(source) });
    controller.onChange("x");
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS);
    controller.onChange("x");
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS * 2);
    expect(saved).toEqual(["x"]);
  });

  it("IME 组合态期间不入队，组合结束后重新计时", () => {
    const saved: string[] = [];
    const controller = new AutosaveController({ onSave: (source) => saved.push(source) });
    controller.compositionStart();
    controller.onChange("n");
    controller.onChange("你");
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS * 2);
    expect(saved).toEqual([]);
    expect(controller.isComposing).toBe(true);

    controller.compositionEnd();
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS - 1);
    expect(saved).toEqual([]);
    vi.advanceTimersByTime(1);
    expect(saved).toEqual(["你"]);
  });

  it("组合态开始前已排队的保存在组合态期间不得触发", () => {
    const saved: string[] = [];
    const controller = new AutosaveController({ onSave: (source) => saved.push(source) });
    controller.onChange("a");
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS - 100);
    controller.compositionStart();
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS);
    expect(saved).toEqual([]);
  });

  it("flush 立即保存待保存内容并取消定时器（不重复保存）", () => {
    const saved: string[] = [];
    const controller = new AutosaveController({ onSave: (source) => saved.push(source) });
    controller.onChange("abc");
    controller.flush();
    expect(saved).toEqual(["abc"]);
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS * 2);
    expect(saved).toEqual(["abc"]);
  });

  it("markSaved 后相同文本不触发保存，修改后恢复", () => {
    const saved: string[] = [];
    const controller = new AutosaveController({ onSave: (source) => saved.push(source) });
    controller.markSaved("template");
    controller.onChange("template");
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS);
    expect(saved).toEqual([]);
    controller.onChange("template int main(){}");
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS);
    expect(saved).toEqual(["template int main(){}"]);
  });

  it("支持自定义去抖时长", () => {
    const saved: string[] = [];
    const controller = new AutosaveController({ delayMs: 50, onSave: (source) => saved.push(source) });
    controller.onChange("a");
    vi.advanceTimersByTime(49);
    expect(saved).toEqual([]);
    vi.advanceTimersByTime(1);
    expect(saved).toEqual(["a"]);
  });
});
