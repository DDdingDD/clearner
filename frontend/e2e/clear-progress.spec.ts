/**
 * 清空学习进度（DAT-003/004；架构 §12.3 #7）：双重确认，第一次取消不改数据；两次确认后完成状态、
 * 成绩、草稿、阅读进度清空，代码文件与字号保留，会话轮换后旧上下文被拒。
 */

import { expect, test, type Page } from "@playwright/test";

import {
  PATH,
  QUIZ,
  answer,
  bootstrap,
  contextOf,
  goSettings,
  invokeCode,
  judgeButton,
  openProblem,
  openQuiz,
  openTutorial,
  resultStatus,
  userState,
} from "./helpers";

const HELLO = "hello-c";

test.beforeEach(async ({ page }) => {
  await bootstrap(page, "清空用户");
});

/** 提交 hello-c 通过（源码标记让 MockGateway 判 AC），字号改 20，测验留一份草稿。 */
async function makeProgress(page: Page): Promise<void> {
  await openProblem(page, HELLO);
  await page.locator(".cm-content").click();
  await page.keyboard.press("Control+End");
  await page.keyboard.insertText("\n// EXPECT_AC");
  await judgeButton(page, "SUBMIT").click();
  await expect(resultStatus(page)).toHaveClass(/status-ok/);
  await goSettings(page);
  const font = page.locator("#font-size");
  await font.click();
  await page.keyboard.press("Control+a");
  await page.keyboard.type("20");
  await page.keyboard.press("Enter");
  await expect(font).toHaveValue("20");
  await openQuiz(page, QUIZ);
  await answer(page, QUIZ, "q1", "A");
  await expect.poll(async () => (await userState(page))?.drafts[QUIZ] ?? null).not.toBeNull();
}

test("第一次确认选取消：进度、草稿、字号都不变（DAT-004）", async ({ page }) => {
  await makeProgress(page);
  await goSettings(page);
  await expect(page.locator('[data-settings-section="clear"] [data-clear-user]')).toHaveText("清空用户");
  await page.locator('[data-settings-section="clear"] button[data-clear-start]').click();
  await expect(page.locator(".ant-modal.confirm-clear-step-1")).toBeVisible();
  await page.locator(".ant-modal.confirm-clear-step-1 .ant-btn:not(.ant-btn-primary)").click();
  await expect(page.locator(".ant-modal.confirm-clear-step-1")).toHaveCount(0);
  const untouched = await userState(page);
  expect(untouched?.progress[HELLO]?.completedContentVersion).toBe("2026.12.1");
  expect(untouched?.drafts[QUIZ]).toBeDefined();
  expect(untouched?.fontSize).toBe(20);
  expect((await page.evaluate(() => window.__clearnerMock.state.calls.filter((call) => call.cmd === "clear_progress").length))).toBe(0);
});

test("两次确认后：进度清空、代码与字号保留、旧会话失效（DAT-003）", async ({ page }) => {
  await makeProgress(page);
  const oldContext = (await contextOf(page))!;
  await goSettings(page);
  await page.locator('[data-settings-section="clear"] button[data-clear-start]').click();
  await page.locator(".ant-modal.confirm-clear-step-1 .ant-btn-primary").click();
  await expect(page.locator(".ant-modal.confirm-clear-step-2")).toBeVisible();
  await page.locator(".ant-modal.confirm-clear-step-2 .ant-btn-primary").click();
  await expect(page.locator(PATH)).toBeVisible();

  const cleared = await userState(page);
  expect(cleared?.user.displayName).toBe("清空用户");
  expect(cleared?.progress[HELLO]?.completedContentVersion ?? null).toBeNull();
  expect(cleared?.drafts[QUIZ]).toBeUndefined();
  expect(cleared?.fontSize).toBe(20);
  // DAT-003：代码文件保留，且 generation / revision 已推进（旧版本再存会 STALE）。
  expect(cleared?.code[HELLO]?.source).toContain("EXPECT_AC");
  expect(cleared?.code[HELLO]?.generation).toBe(2);
  const newContext = (await contextOf(page))!;
  expect(newContext.sessionId).not.toBe(oldContext.sessionId);
  expect(await invokeCode(page, "load_code", { userContext: oldContext, problemId: HELLO })).toBe("SESSION_EXPIRED");
  expect(await invokeCode(page, "get_quiz_history", { userContext: newContext, quizId: QUIZ })).toBeNull();

  await expect(page.locator(`${PATH} [data-problem-id="${HELLO}"]`)).toHaveAttribute("data-completed", "false");
  await goSettings(page);
  await expect(page.locator("#font-size")).toHaveValue("20");
  await openProblem(page, HELLO);
  await expect(page.locator(".cm-content")).toContainText("EXPECT_AC");
  await expect(page.locator(".result-panel [data-summary]")).toHaveCount(0);
  await openQuiz(page, QUIZ);
  await expect(page.locator('[data-route="quiz"] input:checked')).toHaveCount(0);
  await expect(page.locator('[data-route="quiz"]')).toHaveAttribute("data-quiz-history-count", "0");
});

test("综合练习与教程阅读进度也在清空范围内（DAT-003）", async ({ page }) => {
  await makeProgress(page);
  await openTutorial(page, "intro-c-basics");
  await page.locator("button.mark-read").click();
  await expect(page.locator("[data-read]")).toHaveAttribute("data-read", "true");
  await goSettings(page);
  await page.locator('[data-settings-section="clear"] button[data-clear-start]').click();
  await page.locator(".ant-modal.confirm-clear-step-1 .ant-btn-primary").click();
  await page.locator(".ant-modal.confirm-clear-step-2 .ant-btn-primary").click();
  await expect(page.locator(PATH)).toBeVisible();
  await expect(page.locator(`${PATH} [data-lesson-id="intro-c-basics"][data-tutorial-read="false"]`)).toHaveCount(1);
  await expect(page.locator(`${PATH} [data-lesson-id="intro-c-basics"]`)).toHaveAttribute("data-lesson-status", "NOT_STARTED");
  expect((await userState(page))?.tutorials["intro-c-basics"]).toBeUndefined();
});
