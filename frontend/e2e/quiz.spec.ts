/**
 * 测验闭环（QUIZ-001～011；架构 §9.3）：提交前页面没有答案；草稿跨刷新恢复；提交 → 结果 / 解析 / 历史；
 * 再测一次；从历史打开旧成绩；冲突与存储失败的提示与恢复；后端契约（题面 DTO、幂等、非法作答、会话失效）。
 */

import { expect, test } from "@playwright/test";

import {
  PATH,
  QUIZ,
  answer,
  bootstrap,
  checkedOptions,
  commandLog,
  contextOf,
  goHome,
  invokeCode,
  openQuiz,
  quizPage,
  restart,
  scenario,
  userState,
} from "./helpers";

test.beforeEach(async ({ page }) => {
  await bootstrap(page, "测验用户");
});

test("提交前页面没有答案与解析、提交按钮禁用、无历史（QUIZ-003）", async ({ page }) => {
  await openQuiz(page);
  const root = quizPage(page);
  await expect(root).toHaveAttribute("data-quiz-state", "answering");
  await expect(root.locator("fieldset[data-question-id]")).toHaveCount(3);
  await expect(root.locator("[data-correct]")).toHaveCount(0);
  await expect(root.locator(".outcome-explanation")).toHaveCount(0);
  await expect(root.locator("button[data-quiz-submit]")).toBeDisabled();
  await expect(root).toHaveAttribute("data-quiz-history-count", "0");
  // 解析原文（只在提交后出现）在页面任何地方都找不到。
  await expect(page.getByText("都是普通函数名")).toHaveCount(0);
  // 题面 DTO 不带 correct / explanation。
  const ctx = (await contextOf(page))!;
  const view = await page.evaluate(
    async (args) => JSON.stringify(await window.__clearnerMock.invoke("get_quiz", args)),
    { userContext: ctx, quizId: QUIZ },
  );
  expect(view).not.toMatch(/"correct"|"explanation"/);
});

test("作答写入草稿，刷新后恢复（QUIZ-011）", async ({ page }) => {
  await openQuiz(page);
  await answer(page, QUIZ, "q1", "A");
  await answer(page, QUIZ, "q2", "A", "C");
  await expect
    .poll(async () => (await userState(page))?.drafts[QUIZ]?.answers ?? null)
    .toEqual({ q1: ["A"], q2: ["A", "C"] });
  await restart(page, "quiz");
  await expect(quizPage(page)).toHaveAttribute("data-quiz-state", "answering");
  await expect.poll(() => checkedOptions(page, QUIZ, "q1")).toEqual(["A"]);
  await expect.poll(() => checkedOptions(page, QUIZ, "q2")).toEqual(["A", "C"]);
  await expect.poll(() => checkedOptions(page, QUIZ, "q3")).toEqual([]);
});

test("全选正确项提交：满分通过、逐题解析、历史 1 条、草稿被消费；再测一次清空作答（QUIZ-004/006/008）", async ({ page }) => {
  await openQuiz(page);
  const root = quizPage(page);
  await answer(page, QUIZ, "q1", "A");
  await answer(page, QUIZ, "q2", "A", "C");
  await answer(page, QUIZ, "q3", "T");
  await expect(root.locator("[data-answered-count]")).toHaveAttribute("data-answered-count", "3");
  await expect(root.locator("button[data-quiz-submit]")).toBeEnabled();
  await root.locator("button[data-quiz-submit]").click();
  await expect(root).toHaveAttribute("data-quiz-state", "result");
  await expect(root).toHaveAttribute("data-quiz-passed", "true");
  await expect(root).toHaveAttribute("data-quiz-score", "100");
  await expect(root).toHaveAttribute("data-quiz-total", "100");
  await expect(root.locator("[data-correct='true']")).toHaveCount(3);
  await expect(root.locator("[data-correct='false']")).toHaveCount(0);
  await expect(root.locator(".outcome-explanation")).toHaveCount(3);
  await expect(root).toHaveAttribute("data-quiz-history-count", "1");
  expect((await userState(page))?.drafts[QUIZ]).toBeUndefined();
  // 网关发的命令名与参数形状（平铺）走的是真实 local-gateway。
  const submitCalls = await page.evaluate(
    () =>
      window.__clearnerMock.state.calls
        .filter((call) => call.cmd === "submit_quiz")
        .map((call) => ({ quizId: call.args?.["quizId"], hasAnswers: typeof call.args?.["answers"] === "object", hasClientAttemptId: typeof call.args?.["clientAttemptId"] === "string" })),
  );
  expect(submitCalls).toEqual([{ quizId: QUIZ, hasAnswers: true, hasClientAttemptId: true }]);
  await root.locator("button[data-quiz-retake]").click();
  await expect(root).toHaveAttribute("data-quiz-state", "answering");
  await expect(root.locator("input:checked")).toHaveCount(0);
  await expect(root).toHaveAttribute("data-quiz-history-count", "1");
});

test("答错不通过且无部分分；从历史打开旧成绩（QUIZ-005/008）", async ({ page }) => {
  await openQuiz(page);
  const root = quizPage(page);
  await answer(page, QUIZ, "q1", "A");
  await answer(page, QUIZ, "q2", "A", "C");
  await answer(page, QUIZ, "q3", "T");
  await root.locator("button[data-quiz-submit]").click();
  await expect(root).toHaveAttribute("data-quiz-passed", "true");
  const firstAttemptId = await root.locator("li[data-attempt-id]").first().getAttribute("data-attempt-id");
  expect(firstAttemptId).toBeTruthy();
  await root.locator("button[data-quiz-retake]").click();
  // 多选少选一个即 0 分（QUIZ-004）：q2 只选 A；q1、q3 不答。
  await answer(page, QUIZ, "q2", "A");
  await root.locator("button[data-quiz-submit]").click();
  await expect(root).toHaveAttribute("data-quiz-state", "result");
  await expect(root).toHaveAttribute("data-quiz-passed", "false");
  await expect(root).toHaveAttribute("data-quiz-score", "0");
  await expect(root.locator("[data-correct='false']")).toHaveCount(3);
  await expect(root).toHaveAttribute("data-quiz-history-count", "2");
  await root.locator(`li[data-attempt-id="${firstAttemptId}"] button`).click();
  await expect(root).toHaveAttribute("data-quiz-passed", "true");
  await expect(root).toHaveAttribute("data-quiz-score", "100");
  await expect(root.locator(`li[data-attempt-id="${firstAttemptId}"]`)).toHaveAttribute("data-attempt-current", "true");
});

test("提交冲突与存储失败：错误码可见、作答保留，恢复后可重新提交（QUIZ-009/010）", async ({ page }) => {
  await openQuiz(page);
  const root = quizPage(page);
  await answer(page, QUIZ, "q1", "A");
  await scenario(page, "quiz-conflict");
  await root.locator("button[data-quiz-submit]").click();
  await expect(root.locator("[data-quiz-submit-error]")).toHaveAttribute("data-quiz-submit-error", "QUIZ_ATTEMPT_CONFLICT");
  await expect(root).toHaveAttribute("data-quiz-state", "answering");
  await expect(root.locator("button[data-quiz-submit]")).toBeEnabled();
  await scenario(page, "quiz-storage-fail");
  await root.locator("button[data-quiz-submit]").click();
  await expect(root.locator("[data-quiz-submit-error]")).toHaveAttribute("data-quiz-submit-error", "QUIZ_STORAGE_FAILED");
  await expect(root).toHaveAttribute("data-quiz-state", "answering");
  await expect.poll(() => checkedOptions(page, QUIZ, "q1")).toEqual(["A"]);
  await scenario(page, "default");
  await root.locator("button[data-quiz-submit]").click();
  await expect(root).toHaveAttribute("data-quiz-state", "result");
  await expect(root).toHaveAttribute("data-quiz-passed", "false");
  await expect(root).toHaveAttribute("data-quiz-score", "40");
  await expect(root.locator("[data-quiz-submit-error]")).toHaveCount(0);
});

test("后端契约：同一 clientAttemptId 幂等、改答案冲突、非法作答不建记录、旧会话被拒（QUIZ-009/010）", async ({ page }) => {
  const ctx = (await contextOf(page))!;
  const base = { userContext: ctx, quizId: QUIZ, clientAttemptId: "e2e-attempt-1" };
  const submit = (args: Record<string, unknown>) =>
    page.evaluate(async (value) => {
      try {
        return { code: null, value: await window.__clearnerMock.invoke<{ attemptId: string; score: number }>("submit_quiz", value) };
      } catch (caught) {
        return { code: (caught as { code?: string }).code ?? String(caught), value: null };
      }
    }, args);
  const first = await submit({ ...base, answers: { q1: ["A"], q2: ["A", "C"], q3: ["T"] } });
  expect(first.code).toBeNull();
  expect(first.value?.score).toBe(100);
  const again = await submit({ ...base, answers: { q3: ["T"], q1: ["A"], q2: ["C", "A"] } });
  expect(again.value?.attemptId).toBe(first.value?.attemptId);
  expect((await submit({ ...base, answers: { q1: ["B"] } })).code).toBe("QUIZ_ATTEMPT_CONFLICT");
  expect((await submit({ ...base, clientAttemptId: "e2e-attempt-2", answers: { q1: ["Z"] } })).code).toBe("QUIZ_CONTENT_INVALID");
  expect((await submit({ ...base, clientAttemptId: "x".repeat(65), answers: {} })).code).toBe("INTERNAL_ERROR");
  expect(await page.evaluate(() => window.__clearnerMock.state.attempts.length)).toBe(1);
  expect(await invokeCode(page, "save_quiz_draft", { userContext: { ...ctx, sessionId: "stale" }, quizId: QUIZ, answers: { q1: ["A"] } })).toBe(
    "SESSION_EXPIRED",
  );
  // 非法作答与冲突都没有触发草稿写入之外的命令。
  const commands = await commandLog(page);
  expect(commands.filter((cmd) => cmd === "submit_quiz")).toHaveLength(5);
});

test("通过后学习路径的测验节点为已通过并带最近 / 最好分数（LRN-013）", async ({ page }) => {
  await expect(page.locator(`${PATH} [data-quiz-id="${QUIZ}"]`)).toHaveAttribute("data-quiz-status", "NOT_PASSED");
  await openQuiz(page);
  await answer(page, QUIZ, "q1", "A");
  await answer(page, QUIZ, "q2", "A", "C");
  await answer(page, QUIZ, "q3", "T");
  await quizPage(page).locator("button[data-quiz-submit]").click();
  await expect(quizPage(page)).toHaveAttribute("data-quiz-passed", "true");
  await goHome(page);
  const node = page.locator(`${PATH} [data-quiz-id="${QUIZ}"]`);
  await expect(node).toHaveAttribute("data-quiz-status", "PASSED");
  await expect(node).toContainText("最近 100");
  await expect(node).toContainText("最好 100");
});
