/**
 * 判题闭环（JDG-00x、RST-002～006；架构 §9.2）：推荐 → 教程目录 → 练习；SUBMIT 首个失败即停 → 改对后 AC →
 * 学习路径反映完成；隐藏用例不显示 I/O；编译诊断；取消得到 CANCELLED；工具链缺失禁用按钮（INS-003）；
 * 关闭握手先刷盘再 `confirm_close`（TBD-22）。
 */

import { expect, test } from "@playwright/test";

import {
  PATH,
  PROBLEM,
  appendToEditor,
  bootstrap,
  closes,
  emitToolchain,
  goHome,
  judgeButton,
  openProblem,
  requestClose,
  resultStatus,
  scenario,
  userState,
} from "./helpers";

test.beforeEach(async ({ page }) => {
  await bootstrap(page, "判题用户");
});

test("提交 WA → 改对后 AC → 学习路径反映完成；隐藏用例没有 I/O（JDG-009，架构 §8.3）", async ({ page }) => {
  // 推荐项：第一个未完成小单元的教程（LRN-014）→ 目录跳转 → 正文下方的练习入口（LRN-007）。
  await expect(page.locator(`${PATH} [data-recommended-type]`)).toHaveAttribute("data-recommended-type", "LESSON");
  await page.locator(".recommended-target").click();
  const tutorial = page.locator('[data-route="tutorial"][data-tutorial-id="intro-c-basics"]');
  await expect(tutorial).toBeVisible();
  await tutorial.locator('.toc button[data-anchor="variables"]').click();
  await expect(tutorial.locator('.toc button[data-anchor="variables"]')).toHaveAttribute("aria-current", "location");
  await tutorial.locator(`[data-problem-id="${PROBLEM}"]`).click();
  const workspace = page.locator(`[data-route="workspace"][data-problem-id="${PROBLEM}"]`);
  await expect(workspace.locator(".cm-content")).toBeVisible();
  await expect(page.locator(".toolchain-ready")).toBeVisible();

  // 模板不含标记 → 第 1 个用例 WA；SUBMIT 首个失败即停，表格只有 1 行。
  await judgeButton(page, "SUBMIT").click();
  await expect(resultStatus(page)).toHaveClass(/status-fail/);
  await expect(page.locator("table.results tbody tr")).toHaveCount(1);
  await expect(page.locator("table.results tbody tr.case-wa")).toHaveCount(1);
  await expect(page.locator("table.results tbody tr .diff")).toHaveCount(1);

  await appendToEditor(page, "\n// EXPECT_AC");
  await judgeButton(page, "SUBMIT").click();
  await expect(resultStatus(page)).toHaveClass(/status-ok/);
  const rows = page.locator("table.results tbody tr");
  await expect(rows).toHaveCount(5);
  await expect(page.locator("table.results tbody tr.case-passed")).toHaveCount(5);
  // 公开用例（前 2 个）有可展开的 I/O；隐藏用例只有编号 / 状态 / 耗时。
  await expect(rows.nth(0).locator("details")).toHaveCount(1);
  await expect(rows.nth(1).locator("details")).toHaveCount(1);
  await expect(rows.nth(2).locator("details")).toHaveCount(0);
  await expect(rows.nth(4).locator("details")).toHaveCount(0);

  // 顶栏回学习路径（路由器跳转：工作区的离开前刷盘照常执行）。
  await goHome(page);
  await expect(page.locator(`${PATH} [data-problem-id="${PROBLEM}"]`)).toHaveAttribute("data-completed", "true");
  expect((await userState(page))?.progress[PROBLEM]?.completedContentVersion).toBe("2026.12.1");
});

test("编译错误：诊断列表定位到源码行，没有用例表格（RST-003）", async ({ page }) => {
  await openProblem(page, PROBLEM);
  await appendToEditor(page, "\n// EXPECT_CE");
  await judgeButton(page, "SUBMIT").click();
  await expect(resultStatus(page)).toHaveClass(/status-fail/);
  await expect(page.locator(".diagnostics li")).toHaveCount(1);
  await expect(page.locator(".diagnostics li code")).toHaveText("expected ';' before 'return'");
  await expect(page.locator("table.results")).toHaveCount(0);
  // 点击诊断位置把光标移到对应行（编辑器获得焦点）。
  await page.locator(".diagnostics li button.link").click();
  await expect(page.locator(".cm-content")).toBeFocused();
});

test("取消进行中的任务得到 CANCELLED；工具链缺失禁用运行 / 提交（INS-003）", async ({ page }) => {
  await openProblem(page, PROBLEM);
  await emitToolchain(page, { state: "missing", summary: "未找到编译器", dir: null, progress: null, verified: null, detail: null });
  await expect(page.locator(".toolchain-missing")).toBeVisible();
  await expect(judgeButton(page, "RUN")).toBeDisabled();
  await expect(judgeButton(page, "SUBMIT")).toBeDisabled();
  await emitToolchain(page, { state: "ready", summary: "编译器就绪", dir: "C:\\mock\\.toolchain\\ucrt64", progress: null, verified: null, detail: null });
  await expect(judgeButton(page, "RUN")).toBeEnabled();

  await scenario(page, "judge-active");
  await appendToEditor(page, "\n// EXPECT_AC");
  await judgeButton(page, "RUN").click();
  await expect(page.locator(".result-panel .stage")).toContainText("已完成 1");
  await expect(judgeButton(page, "SUBMIT")).toBeDisabled();
  const cancel = page.locator(".result-panel .actions button", { hasText: "取消" });
  await expect(cancel).toBeEnabled();
  await cancel.click();
  await expect(resultStatus(page)).toHaveClass(/status-muted/);
  await expect(judgeButton(page, "SUBMIT")).toBeEnabled();
  const events = await page.evaluate(() => window.__clearnerMock.state.judgeEvents.map((event) => event.type));
  expect(events.at(-1)).toBe("JudgeFinished");
  // 事件序号单调递增（架构 §8.4）。
  const sequences = await page.evaluate(() => window.__clearnerMock.state.judgeEvents.map((event) => event.sequence));
  expect([...sequences].sort((a, b) => a - b)).toEqual(sequences);
  await scenario(page, "default");
});

test("关闭握手：请求关闭时先把去抖中的修改刷盘，再 confirm_close（TBD-22）", async ({ page }) => {
  await openProblem(page, PROBLEM);
  await appendToEditor(page, "\nint close_marker = 1;");
  // 键入后立刻请求关闭：800 ms 去抖尚未触发，只能靠 flushAll。
  const attemptId = await requestClose(page);
  await expect.poll(() => closes(page)).toContainEqual({ attemptId, outcome: "confirmed" });
  expect((await userState(page))?.code[PROBLEM]?.source).toContain("close_marker");
  await expect(page.locator(".overlay")).toHaveCount(1);
});
