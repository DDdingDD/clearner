import { beforeEach, describe, expect, it, vi } from "vitest";

import type { ProblemDetail, ProblemFilter, ProblemListItem, UserContext } from "../gateways/types";
import { groupProblems } from "../lib/problemGroups";
import { useProblemStore } from "./problemStore";

const CTX: UserContext = { userId: "u1", sessionId: "s1" };

function item(problemId: string, lessonId: string | null, completed = false): ProblemListItem {
  return {
    problemId,
    title: `题 ${problemId}`,
    unitId: "intro-c",
    lessonId,
    problemType: lessonId ? "LESSON" : "UNIT_COMPREHENSIVE",
    difficulty: "INTRO",
    completed,
    contentUpdated: false,
    contentVersion: "2026.12",
  };
}

const DETAIL: ProblemDetail = {
  problemId: "sum-two-numbers",
  title: "两数之和",
  unitId: "intro-c",
  lessonId: "input-arithmetic",
  problemType: "LESSON",
  difficulty: "INTRO",
  statement: "## 题目描述\n\n读入两个整数。",
  template: "/* TODO */\n",
  hints: ["提示一", "提示二", "提示三"],
  publicCases: [{ number: 1, input: "1 2\n", expectedStdout: "3\n" }],
  caseTimeoutMs: 2000,
  memoryLimitMiB: 256,
  contentVersion: "2026.12",
  completed: false,
  contentUpdated: false,
  lastTaskId: null,
};

describe("problemStore", () => {
  beforeEach(() => {
    useProblemStore.getState().reset();
  });

  it("筛选组合原样透传给 list_problems，前端不做二次筛选（PRB-002）", async () => {
    const list = vi.fn(async (_ctx: UserContext, _filter: ProblemFilter) => [item("a", "l1"), item("b", null)]);
    useProblemStore.getState().configure({ list, get: vi.fn(), solution: vi.fn(), reset: vi.fn() });
    useProblemStore.getState().setFilter({ problemType: "LESSON", status: "NOT_COMPLETED" });
    await useProblemStore.getState().load(CTX);
    const filter: ProblemFilter | undefined = list.mock.calls[0]?.[1];
    expect(filter).toEqual({ problemType: "LESSON", status: "NOT_COMPLETED" });
    expect(useProblemStore.getState().items.map((i) => i.problemId)).toEqual(["a", "b"]);
    expect(useProblemStore.getState().listStatus).toBe("ready");
  });

  it("列表失败记为 failed 并保留 IpcError", async () => {
    useProblemStore.getState().configure({
      list: vi.fn(async () => {
        throw { code: "CONTENT_NOT_FOUND", message: "unitId 不存在", retryable: false };
      }),
      get: vi.fn(),
      solution: vi.fn(),
      reset: vi.fn(),
    });
    await useProblemStore.getState().load(CTX);
    expect(useProblemStore.getState().listStatus).toBe("failed");
    expect(useProblemStore.getState().listError?.code).toBe("CONTENT_NOT_FOUND");
  });

  it("提示逐级展开：一次一条、到顶后不再增加、切换题目后归零（PRB-005）", async () => {
    useProblemStore.getState().configure({
      list: vi.fn(),
      get: vi.fn(async () => DETAIL),
      solution: vi.fn(),
      reset: vi.fn(),
    });
    await useProblemStore.getState().loadDetail(CTX, "sum-two-numbers");
    const store = useProblemStore.getState();
    store.revealHint();
    expect(useProblemStore.getState().revealedHints).toBe(1);
    store.revealHint();
    store.revealHint();
    store.revealHint();
    expect(useProblemStore.getState().revealedHints).toBe(3);
    useProblemStore.getState().clearDetail();
    expect(useProblemStore.getState().revealedHints).toBe(0);
  });

  it("参考解答必须先 request 再 confirm：未经确认不调用网关（RST-008）", async () => {
    const solution = vi.fn(async () => ({
      problemId: "sum-two-numbers",
      solution: "int main(void) { return 0; }",
      explanation: "思路",
      contentVersion: "2026.12",
    }));
    useProblemStore.getState().configure({ list: vi.fn(), get: vi.fn(async () => DETAIL), solution, reset: vi.fn() });
    await useProblemStore.getState().loadDetail(CTX, "sum-two-numbers");

    // 直接 confirm：没有经过 request，网关不得被调用。
    expect(await useProblemStore.getState().confirmSolution(CTX)).toBeNull();
    expect(solution).not.toHaveBeenCalled();

    useProblemStore.getState().requestSolution();
    expect(useProblemStore.getState().solutionStatus).toBe("confirming");
    expect(solution).not.toHaveBeenCalled();

    const result = await useProblemStore.getState().confirmSolution(CTX);
    expect(solution).toHaveBeenCalledTimes(1);
    expect(result?.problemId).toBe("sum-two-numbers");
    expect(useProblemStore.getState().solutionStatus).toBe("ready");

    // 已经展示过，再次 confirm（无 request）不会再请求。
    expect(await useProblemStore.getState().confirmSolution(CTX)).toBeNull();
    expect(solution).toHaveBeenCalledTimes(1);
  });

  it("取消查看解答回到 idle，不请求", async () => {
    const solution = vi.fn();
    useProblemStore.getState().configure({ list: vi.fn(), get: vi.fn(async () => DETAIL), solution, reset: vi.fn() });
    await useProblemStore.getState().loadDetail(CTX, "sum-two-numbers");
    useProblemStore.getState().requestSolution();
    useProblemStore.getState().cancelSolution();
    expect(await useProblemStore.getState().confirmSolution(CTX)).toBeNull();
    expect(solution).not.toHaveBeenCalled();
  });

  it("重置同样需要确认；失败记为 failed 并保留错误（SAV-005）", async () => {
    const reset = vi.fn(async () => {
      throw { code: "STALE_GENERATION", message: "别处已更新", retryable: false };
    });
    useProblemStore.getState().configure({ list: vi.fn(), get: vi.fn(), solution: vi.fn(), reset });
    expect(await useProblemStore.getState().confirmReset(CTX, "sum-two-numbers", 1)).toBeNull();
    expect(reset).not.toHaveBeenCalled();

    useProblemStore.getState().requestReset();
    expect(await useProblemStore.getState().confirmReset(CTX, "sum-two-numbers", 1)).toBeNull();
    expect(reset).toHaveBeenCalledTimes(1);
    expect(useProblemStore.getState().resetStatus).toBe("failed");
    expect(useProblemStore.getState().resetError?.code).toBe("STALE_GENERATION");
  });

  it("快速切换题目时只采纳最后一次题面请求", async () => {
    const gate = new Map<string, (detail: ProblemDetail) => void>();
    useProblemStore.getState().configure({
      list: vi.fn(),
      get: vi.fn((_ctx: UserContext, problemId: string) => new Promise<ProblemDetail>((resolve) => gate.set(problemId, resolve))),
      solution: vi.fn(),
      reset: vi.fn(),
    });
    const first = useProblemStore.getState().loadDetail(CTX, "hello-again");
    const second = useProblemStore.getState().loadDetail(CTX, "sum-two-numbers");
    gate.get("sum-two-numbers")?.(DETAIL);
    await second;
    gate.get("hello-again")?.({ ...DETAIL, problemId: "hello-again" });
    await first;
    expect(useProblemStore.getState().detail?.problemId).toBe("sum-two-numbers");
  });
});

describe("groupProblems", () => {
  it("连续相同的 (unitId, lessonId) 归为一组并保持后端顺序", () => {
    const groups = groupProblems([
      item("hello-again", "variables-output"),
      item("sum-two-numbers", "input-arithmetic"),
      item("pass-or-fail", "branching"),
      item("arithmetic-expression", null, true),
      item("bmi-report", null),
    ]);
    expect(groups.map((group) => group.label)).toEqual([
      "大单元 intro-c · 小单元 variables-output",
      "大单元 intro-c · 小单元 input-arithmetic",
      "大单元 intro-c · 小单元 branching",
      "大单元 intro-c · 综合练习",
    ]);
    expect(groups[3]?.items.map((i) => i.problemId)).toEqual(["arithmetic-expression", "bmi-report"]);
  });
});
