/**
 * 用户切换与协调区（USR-005；架构 §8.1、§9.3）：会话轮换、进度 / 草稿按用户隔离、切回恢复；
 * 后端阻止切换时保留原上下文并提示；判题进行中菜单禁用、后端拒绝切换与清空，取消后恢复。
 */

import { expect, test, type Page } from "@playwright/test";

import {
  PATH,
  PROBLEM,
  QUIZ,
  answer,
  bootstrap,
  checkedOptions,
  commandLog,
  contextOf,
  invokeCode,
  judgeButton,
  openProblem,
  openQuiz,
  openSwitchDialog,
  openTutorial,
  displayName,
  quizPage,
  resultStatus,
  scenario,
  userState,
} from "./helpers";

test.beforeEach(async ({ page }) => {
  await bootstrap(page, "甲");
});

/** 在已打开的切换对话框里新建档案并切换过去（create_user 后 switch_user）。 */
async function createInDialog(page: Page, name: string): Promise<void> {
  const dialog = page.locator("[data-switch-user]");
  await dialog.getByLabel("你的名字").fill(name);
  await dialog.locator("button[type=submit]").click();
  await expect(displayName(page)).toHaveText(name);
}

test("切换用户：会话轮换、进度与草稿按用户隔离、切回后草稿恢复（USR-005）", async ({ page }) => {
  const oldContext = (await contextOf(page))!;
  await openQuiz(page);
  await answer(page, QUIZ, "q1", "A");
  await expect.poll(async () => (await userState(page))?.drafts[QUIZ] ?? null).not.toBeNull();

  await openSwitchDialog(page);
  await expect(page.locator("[data-switch-user] li.user-item[data-user-id]")).toHaveCount(1);
  await expect(page.locator("[data-switch-user] li.user-item[data-current='true']")).toHaveCount(1);
  await createInDialog(page, "乙");

  // 新上下文：userId 不同、sessionId 已轮换（架构 §8.1）。
  const newContext = (await contextOf(page))!;
  expect(newContext.userId).not.toBe(oldContext.userId);
  expect(newContext.sessionId).not.toBe(oldContext.sessionId);
  await expect(page.locator(`${PATH} [data-quiz-id="${QUIZ}"]`)).toHaveAttribute("data-quiz-status", "NOT_PASSED");
  await openQuiz(page);
  await expect(quizPage(page)).toHaveAttribute("data-quiz-state", "answering");
  await expect(quizPage(page).locator("input:checked")).toHaveCount(0);
  await expect(quizPage(page)).toHaveAttribute("data-quiz-history-count", "0");
  // 旧上下文的写入被拒（DAT-003：旧会话不得覆盖）。
  expect(await invokeCode(page, "save_quiz_draft", { userContext: oldContext, quizId: QUIZ, answers: { q1: ["B"] } })).toBe("SESSION_EXPIRED");

  // 切回原档案：草稿恢复。
  await openSwitchDialog(page);
  await expect(page.locator("[data-switch-user] li.user-item[data-user-id]")).toHaveCount(2);
  await page.locator(`[data-switch-user] button[data-switch-to="${oldContext.userId}"]`).click();
  await expect(displayName(page)).toHaveText("甲");
  await openQuiz(page);
  await expect.poll(() => checkedOptions(page, QUIZ, "q1")).toEqual(["A"]);
});

test("切换前先按旧会话刷盘：教程阅读位置在 switch_user 之前写回原档案（架构 §9.3）", async ({ page }) => {
  const original = (await contextOf(page))!;
  await openTutorial(page, "intro-c-basics");
  const tutorial = page.locator('[data-route="tutorial"][data-tutorial-id="intro-c-basics"]');
  // 目录跳转只记当前位置、不写（位置只在卸载 / 关闭握手 / 切换前的 flushAll 写回）。
  await tutorial.locator('.toc button[data-anchor="printf"]').click();
  await expect(tutorial.locator('.toc button[data-anchor="printf"]')).toHaveAttribute("aria-current", "location");
  expect((await userState(page))?.tutorials["intro-c-basics"] ?? null).toBeNull();
  await openSwitchDialog(page);
  await createInDialog(page, "乙");
  const saved = await page.evaluate(
    (userId) => window.__clearnerMock.state.users.find((entry) => entry.user.userId === userId)?.tutorials["intro-c-basics"] ?? null,
    original.userId,
  );
  expect(saved?.lastAnchor ?? null).toBe("printf");
  const commands = await commandLog(page);
  const writeAt = commands.indexOf("update_tutorial_progress");
  expect(writeAt).toBeGreaterThanOrEqual(0);
  expect(writeAt).toBeLessThan(commands.indexOf("switch_user"));
});

test("切换被后端阻止：对话框显示原因，当前上下文不变（USR-005）", async ({ page }) => {
  await openSwitchDialog(page);
  await createInDialog(page, "乙");
  const other = (await contextOf(page))!;
  await openSwitchDialog(page);
  // 对话框里列出两个档案；当前是「乙」，切回「甲」。
  const original = await page.evaluate(() => window.__clearnerMock.state.users.map((entry) => entry.user.userId)[0] ?? null);
  await page.locator(`[data-switch-user] button[data-switch-to="${original}"]`).click();
  await expect(displayName(page)).toHaveText("甲");
  const before = (await contextOf(page))!;
  await scenario(page, "switch-blocked");
  await openSwitchDialog(page);
  await page.locator(`[data-switch-user] button[data-switch-to="${other.userId}"]`).click();
  const dialog = page.locator("[data-switch-user]");
  await expect(dialog.locator("[data-switch-error]")).toHaveAttribute("data-switch-error", "USER_SWITCH_BLOCKED");
  await expect(displayName(page)).toHaveText("甲");
  expect((await contextOf(page))?.sessionId).toBe(before.sessionId);
  await scenario(page, "default");
  await dialog.locator(`button[data-switch-to="${other.userId}"]`).click();
  await expect(displayName(page)).toHaveText("乙");
  expect((await contextOf(page))?.sessionId).not.toBe(before.sessionId);
});

test("判题进行中：菜单禁用切换 / 新建，后端拒绝切换与清空；取消任务后恢复（架构 §9.3）", async ({ page }) => {
  await openSwitchDialog(page);
  await createInDialog(page, "乙");
  const ctx = (await contextOf(page))!;
  const otherUserId = (await page.evaluate(() => window.__clearnerMock.state.users[0]?.user.userId ?? null))!;
  await openProblem(page, PROBLEM);
  await scenario(page, "judge-active");
  await page.locator(".cm-content").click();
  await page.keyboard.press("Control+End");
  await page.keyboard.insertText("\n// EXPECT_AC");
  await judgeButton(page, "SUBMIT").click();
  await expect(page.locator(".result-panel .stage")).toContainText("已完成 1");

  // 前端：判题进行中禁用「切换 / 新建」。
  await page.locator(".workspace-header button[data-user-name]").click();
  await expect(page.locator(".user-menu [role='menuitem'][data-menu-id$='-switch']")).toHaveAttribute("aria-disabled", "true");
  await expect(page.locator(".user-menu [role='menuitem'][data-menu-id$='-create']")).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  await expect(page.locator(".user-menu")).toBeHidden();

  // 后端兜底：协调区拒绝切换与清空，不写任何数据。
  expect(await invokeCode(page, "switch_user", { userContext: ctx, userId: otherUserId })).toBe("USER_SWITCH_BLOCKED");
  expect(await invokeCode(page, "clear_progress", { userContext: ctx })).toBe("USER_SWITCH_BLOCKED");
  expect((await contextOf(page))?.sessionId).toBe(ctx.sessionId);

  await page.locator(".result-panel .actions button", { hasText: "取消" }).click();
  await expect(resultStatus(page)).toHaveClass(/status-muted/);
  await scenario(page, "default");
  await page.locator(".workspace-header button[data-user-name]").click();
  await expect(page.locator(".user-menu [role='menuitem'][data-menu-id$='-switch']")).toHaveAttribute("aria-disabled", "false");
});
