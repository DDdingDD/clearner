/**
 * E2E 公共步骤（架构 §18.1）。Playwright 一律走 hash 路由：首次进入用 `page.goto`，
 * 页内跳转像用户一样点顶栏 / 链接（路由器发起的跳转，工作区的离开前刷盘照常执行）后等 `data-route`；
 * `page.reload()` 等价于应用重启（MockGateway 的会话内数据丢失、落库数据保留）。
 * 断言尽量用稳定钩子与 MockGateway 的状态，不靠中文文案。
 */

import { expect, type Page } from "@playwright/test";

import type { ToolchainStatus } from "../src/gateways/types";
import type { MockScenario, MockUserState } from "./mock/state";

export const PATH = '[data-route="learning-path"]';
export const QUIZ = "intro-c-quiz";
export const PROBLEM = "sum-two-numbers";

// ------------------------------------------------------------------ MockGateway 入口

export function scenario(page: Page, name: MockScenario): Promise<void> {
  return page.evaluate((value) => {
    window.__clearnerMock.scenario(value);
  }, name);
}

export function contextOf(page: Page): Promise<{ userId: string; sessionId: string } | null> {
  return page.evaluate(() => window.__clearnerMock.context());
}

/** 直接发命令，返回错误码（成功为 null）：断言后端契约，不经过 UI。 */
export function invokeCode(page: Page, cmd: string, args: Record<string, unknown> = {}): Promise<string | null> {
  return page.evaluate(
    async ([command, arguments_]) => {
      try {
        await window.__clearnerMock.invoke(command, arguments_);
        return null;
      } catch (caught) {
        return typeof (caught as { code?: unknown }).code === "string" ? (caught as { code: string }).code : String(caught);
      }
    },
    [cmd, args] as const,
  );
}

export function requestClose(page: Page): Promise<string> {
  return page.evaluate(() => window.__clearnerMock.requestClose());
}

export function closes(page: Page): Promise<Array<{ attemptId: string; outcome: string }>> {
  return page.evaluate(() => window.__clearnerMock.state.closes.map((entry) => ({ attemptId: entry.attemptId, outcome: entry.outcome })));
}

export function emitToolchain(page: Page, status: ToolchainStatus): Promise<void> {
  return page.evaluate((value) => {
    window.__clearnerMock.emitToolchain(value);
  }, status);
}

/** 当前用户的落库状态（用户、代码、进度、草稿、字号）。 */
export function userState(page: Page): Promise<MockUserState | null> {
  return page.evaluate(() => {
    const state = window.__clearnerMock.state;
    return state.users.find((entry) => entry.user.userId === state.currentUserId) ?? null;
  });
}

/** 前端实际发出的命令名序列（去掉高频的 `get_*`，便于断言）。 */
export function commandLog(page: Page): Promise<string[]> {
  return page.evaluate(() => window.__clearnerMock.state.calls.map((call) => call.cmd));
}

// ------------------------------------------------------------------ 页面导航

/** 等待 MockGateway 装配完成（模块求值即赋值 `window.__clearnerMock`）。 */
export async function waitMock(page: Page): Promise<void> {
  await page.waitForFunction(() => Boolean(window.__clearnerMock));
}

/** 首次启动：建档页 → 输入名字 → 开始使用 → 学习路径。 */
export async function bootstrap(page: Page, name: string): Promise<void> {
  await page.goto("/");
  await waitMock(page);
  await expect(page.locator('[data-route="profile"]')).toBeVisible();
  await page.getByLabel("你的名字").fill(name);
  await page.getByRole("button", { name: "开始使用" }).click();
  await expect(page.locator(PATH)).toBeVisible();
}

/** 重启等价物：刷新页面（会话内数据丢失，落库数据保留），等路由重新挂载。 */
export async function restart(page: Page, route: string): Promise<void> {
  await page.reload();
  await waitMock(page);
  await expect(page.locator(`[data-route="${route}"]`)).toBeVisible();
}

// 顶栏链接是路由器发起的跳转：从工作区离开时「离开前刷盘」（架构 §7.3 第 10 条）照常执行，
// 而直接改 `location.hash` 是 POP 导航，路由器会绕过 blocker 并告警。
async function clickNav(page: Page, hash: "#/" | "#/problems" | "#/settings"): Promise<void> {
  await page.locator(`.workspace-header a.nav-link[href="${hash}"]`).click();
}

export async function goHome(page: Page): Promise<void> {
  await clickNav(page, "#/");
  await expect(page.locator(PATH)).toBeVisible();
}

export async function goSettings(page: Page): Promise<void> {
  await clickNav(page, "#/settings");
  await expect(page.locator('[data-route="settings"]')).toBeVisible();
}

export function quizPage(page: Page, quizId: string = QUIZ) {
  return page.locator(`[data-route="quiz"][data-quiz-id="${quizId}"]`);
}

/** 学习路径页的测验节点 → 测验页（1c 起节点是链接，LRN-014）。 */
export async function openQuiz(page: Page, quizId: string = QUIZ): Promise<void> {
  await goHome(page);
  await page.locator(`${PATH} .quiz-node[data-quiz-id="${quizId}"] a`).click();
  await expect(quizPage(page, quizId)).toBeVisible();
}

/** 学习路径页的小单元教程链接 → 教程页。 */
export async function openTutorial(page: Page, tutorialId: string): Promise<void> {
  await goHome(page);
  await page.locator(`${PATH} a.tutorial-link[data-tutorial-id="${tutorialId}"]`).click();
  await expect(page.locator(`[data-route="tutorial"][data-tutorial-id="${tutorialId}"]`)).toBeVisible();
}

// ------------------------------------------------------------------ 工作区

/** 顶栏「练习」→ 列表里的题目链接 → 工作区。 */
export async function openProblem(page: Page, problemId: string): Promise<void> {
  await clickNav(page, "#/problems");
  const link = page.locator(`[data-route="problems"] a.problem-link[data-problem-id="${problemId}"]`);
  await link.click();
  await expect(page.locator(`[data-route="workspace"][data-problem-id="${problemId}"]`)).toBeVisible();
  await expect(page.locator(".cm-content")).toBeVisible();
}

/** 在编辑器文末追加文本（CodeMirror 6 contenteditable）。 */
export async function appendToEditor(page: Page, text: string): Promise<void> {
  await page.locator(".cm-content").click();
  await page.keyboard.press("Control+End");
  await page.keyboard.insertText(text);
}

/** 整体替换编辑器文本。 */
export async function replaceEditorText(page: Page, text: string): Promise<void> {
  await page.locator(".cm-content").click();
  await page.keyboard.press("Control+a");
  await page.keyboard.insertText(text);
}

export function judgeButton(page: Page, mode: "RUN" | "SUBMIT") {
  return page.locator(`.result-panel button[data-judge="${mode}"]`);
}

export function resultStatus(page: Page) {
  return page.locator(".result-panel header .status");
}

export function editorText(page: Page): Promise<string> {
  return page.locator(".cm-content").innerText();
}

// ------------------------------------------------------------------ 测验

export async function answer(page: Page, quizId: string, questionId: string, ...optionIds: string[]): Promise<void> {
  for (const optionId of optionIds) {
    await quizPage(page, quizId).locator(`fieldset[data-question-id="${questionId}"] input[data-option-id="${optionId}"]`).check();
  }
}

export function checkedOptions(page: Page, quizId: string, questionId: string): Promise<string[]> {
  return quizPage(page, quizId)
    .locator(`fieldset[data-question-id="${questionId}"] input[data-option-id]:checked`)
    .evaluateAll((inputs) => inputs.map((input) => (input as HTMLInputElement).dataset["optionId"] ?? ""));
}

// ------------------------------------------------------------------ 用户菜单

export async function openSwitchDialog(page: Page): Promise<void> {
  await expect(page.locator(".workspace-header button[data-user-name]")).toBeVisible();
  await page.locator(".workspace-header button[data-user-name]").click();
  await page.locator(".user-menu [role='menuitem'][data-menu-id$='-switch']").click();
  await expect(page.locator("[data-switch-user]")).toBeVisible();
}

export function displayName(page: Page) {
  return page.locator(".workspace-header .display-name");
}
