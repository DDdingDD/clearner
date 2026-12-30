/**
 * 用户切换与协调区（USR-005/006；架构 §8.1、§9.3）：会话轮换、进度 / 草稿按用户隔离、切回恢复；
 * 后端阻止切换时保留原上下文并提示；判题进行中菜单禁用、后端拒绝切换与清空，取消后恢复；
 * 重命名 / 删除档案不轮换会话，删除的两步确认与三条后端规则。
 */

import { expect, test, type Page } from "@playwright/test";

import {
  PATH,
  PROBLEM,
  QUIZ,
  answer,
  appendToEditor,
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

// ------------------------------------------------------------------ 重命名 / 删除档案（USR-006）

/** 在对话框里展开某档案的行内重命名表单（已展开则不重复点切换按钮）并填入新名字。 */
async function fillRename(page: Page, userId: string, name: string): Promise<void> {
  const dialog = page.locator("[data-switch-user]");
  const form = dialog.locator(`form[data-rename-form="${userId}"]`);
  if ((await form.count()) === 0) {
    await dialog.locator(`button[data-rename-user="${userId}"]`).click();
  }
  await expect(form).toBeVisible();
  await form.locator("input").fill(name);
}

test("重命名档案：当前用户头部即更新、非当前档案列表更新、会话不变；非法名由后端拒绝（USR-006）", async ({ page }) => {
  const ctx = (await contextOf(page))!;
  await openSwitchDialog(page);
  // 当前档案：行内表单保存后 userId 不变、sessionId 不变（不轮换），头部名字随之更新。
  await fillRename(page, ctx.userId, "  甲·改  ");
  await page.locator(`[data-switch-user] button[data-rename-submit]`).click();
  await expect(page.locator(`[data-switch-user] form[data-rename-form="${ctx.userId}"]`)).toHaveCount(0);
  await expect(page.locator(`[data-switch-user] li.user-item[data-user-id="${ctx.userId}"] .user-name`)).toHaveText("甲·改");
  await expect(displayName(page)).toHaveText("甲·改");
  expect((await contextOf(page))?.sessionId).toBe(ctx.sessionId);
  expect(await page.evaluate((userId) => window.__clearnerMock.state.users.find((entry) => entry.user.userId === userId)?.user.displayName, ctx.userId)).toBe("甲·改");

  // 非当前档案也能改名；列表按返回值更新，不重新拉取。
  await createInDialog(page, "乙");
  const other = (await contextOf(page))!;
  await openSwitchDialog(page);
  await fillRename(page, ctx.userId, "丙");
  await page.locator(`[data-switch-user] button[data-rename-submit]`).click();
  await expect(page.locator(`[data-switch-user] li.user-item[data-user-id="${ctx.userId}"] .user-name`)).toHaveText("丙");
  await expect(displayName(page)).toHaveText("乙");
  // 取消按钮收起表单、不发命令。
  await fillRename(page, ctx.userId, "丁");
  await page.locator(`[data-switch-user] button[data-rename-cancel]`).click();
  await expect(page.locator(`[data-switch-user] form[data-rename-form]`)).toHaveCount(0);
  expect(await page.evaluate((userId) => window.__clearnerMock.state.users.find((entry) => entry.user.userId === userId)?.user.displayName, ctx.userId)).toBe("丙");

  // 前端即时提示：空白 / 超长时提交按钮禁用；后端兜底按 code 拒绝。
  await fillRename(page, ctx.userId, "   ");
  await expect(page.locator(`[data-switch-user] button[data-rename-submit]`)).toBeDisabled();
  await fillRename(page, ctx.userId, "字".repeat(33));
  await expect(page.locator(`[data-switch-user] button[data-rename-submit]`)).toBeDisabled();
  expect(await invokeCode(page, "rename_user", { userContext: other, userId: ctx.userId, displayName: "   " })).toBe("INTERNAL_ERROR");
  expect(await invokeCode(page, "rename_user", { userContext: other, userId: "no-such-user", displayName: "丁" })).toBe("CONTENT_NOT_FOUND");
  expect(await invokeCode(page, "rename_user", { userContext: ctx, userId: ctx.userId, displayName: "丁" })).toBe("SESSION_EXPIRED");
  expect(await page.evaluate((userId) => window.__clearnerMock.state.users.find((entry) => entry.user.userId === userId)?.user.displayName, ctx.userId)).toBe("丙");
});

test("删除档案：一步取消不改、两次确认后列表减少且会话不变；当前 / 最后一个 / 判题中不可删（USR-006）", async ({ page }) => {
  await openSwitchDialog(page);
  await createInDialog(page, "乙");
  const ctx = (await contextOf(page))!;
  const victim = (await page.evaluate(() => window.__clearnerMock.state.users[0]?.user.userId ?? null))!;
  const list = page.locator("[data-switch-user] li.user-item[data-user-id]");
  const deleteButton = page.locator(`[data-switch-user] button[data-delete-user="${victim}"]`);

  // 判题进行中：菜单项禁用、对话框打不开（前端），后端同样拒绝删除；取消任务后恢复。
  await openProblem(page, PROBLEM);
  await scenario(page, "judge-active");
  await appendToEditor(page, "\n// EXPECT_AC");
  await judgeButton(page, "SUBMIT").click();
  await expect(page.locator(".result-panel .stage")).toContainText("已完成 1");
  expect(await invokeCode(page, "delete_user", { userContext: ctx, userId: victim })).toBe("USER_SWITCH_BLOCKED");
  await page.locator(".result-panel .actions button", { hasText: "取消" }).click();
  await expect(resultStatus(page)).toHaveClass(/status-muted/);
  await scenario(page, "default");

  // 当前档案没有删除按钮；后端：当前 → current-user。
  await openSwitchDialog(page);
  await expect(page.locator(`[data-switch-user] li.user-item[data-current='true'] button[data-delete-user]`)).toHaveCount(0);
  expect(await invokeCode(page, "delete_user", { userContext: ctx, userId: ctx.userId })).toBe("USER_DELETE_BLOCKED");

  // 第一步取消：不发命令、列表不变。
  const deleteCalls = async () => page.evaluate(() => window.__clearnerMock.state.calls.filter((call) => call.cmd === "delete_user").length);
  const callsBefore = await deleteCalls();
  await expect(deleteButton).toBeEnabled();
  await deleteButton.click();
  await expect(page.locator(".ant-modal.confirm-delete-user-step-1")).toBeVisible();
  await page.locator(".ant-modal.confirm-delete-user-step-1 .ant-btn:not(.ant-btn-primary)").click();
  await expect(page.locator(".ant-modal.confirm-delete-user-step-1")).toHaveCount(0);
  await expect(list).toHaveCount(2);
  expect(await deleteCalls()).toBe(callsBefore);

  // 后端阻止（模拟前端判定空闲之后才进入协调区）：错误只按 code 显示，列表不变，上下文不变。
  await scenario(page, "switch-blocked");
  await deleteButton.click();
  await page.locator(".ant-modal.confirm-delete-user-step-1 .ant-btn-primary").click();
  await expect(page.locator(".ant-modal.confirm-delete-user-step-2")).toBeVisible();
  await page.locator(".ant-modal.confirm-delete-user-step-2 .ant-btn-primary").click();
  await expect(page.locator("[data-switch-user] [data-delete-error]")).toHaveAttribute("data-delete-error", "USER_SWITCH_BLOCKED");
  await expect(list).toHaveCount(2);
  await scenario(page, "default");

  // 两次确认后：档案与全部数据消失，当前用户与 sessionId 不变，头部不变。
  await deleteButton.click();
  await page.locator(".ant-modal.confirm-delete-user-step-1 .ant-btn-primary").click();
  await expect(page.locator(".ant-modal.confirm-delete-user-step-2")).toBeVisible();
  await page.locator(".ant-modal.confirm-delete-user-step-2 .ant-btn-primary").click();
  await expect(list).toHaveCount(1);
  await expect(page.locator(`[data-switch-user] li.user-item[data-current='true'] .user-name`)).toHaveText("乙");
  await expect(displayName(page)).toHaveText("乙");
  expect((await contextOf(page))?.sessionId).toBe(ctx.sessionId);
  expect(await page.evaluate((userId) => window.__clearnerMock.state.users.some((entry) => entry.user.userId === userId), victim)).toBe(false);
  // 被删档案的上下文一律 SESSION_EXPIRED；只剩一个档案时不存在删除按钮，后端同样拒绝。
  expect(await invokeCode(page, "load_code", { userContext: { userId: victim, sessionId: ctx.sessionId }, problemId: PROBLEM })).toBe("SESSION_EXPIRED");
  await expect(page.locator("[data-switch-user] button[data-delete-user]")).toHaveCount(0);
  expect(await invokeCode(page, "delete_user", { userContext: ctx, userId: victim })).toBe("USER_DELETE_BLOCKED");
});
