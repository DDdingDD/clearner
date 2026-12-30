/**
 * 历史摘要（JDG-011；架构 §8.1 `get_judge_result`）：重启后完整报告只剩摘要，工作区显示
 * `section[data-summary="history"]`，没有逐用例表格；重新判题后摘要让位给完整结果；别的题不显示它。
 */

import { expect, test } from "@playwright/test";

import { PROBLEM, bootstrap, judgeButton, openProblem, replaceEditorText, restart, resultStatus } from "./helpers";

test("重启后工作区显示上次提交摘要，没有逐用例详情（JDG-011）", async ({ page }) => {
  await bootstrap(page, "摘要用户");
  await openProblem(page, PROBLEM);
  await judgeButton(page, "SUBMIT").click();
  await expect(resultStatus(page)).toHaveClass(/status-fail/);
  await expect(page.locator("table.results tbody tr")).toHaveCount(1);
  await expect(page.locator("[data-summary]")).toHaveCount(0);

  await restart(page, "workspace");
  const summary = page.locator('section[data-summary="history"]');
  await expect(summary).toBeVisible();
  await expect(summary.locator("[data-summary-status]")).toHaveAttribute("data-summary-status", "WA");
  await expect(page.locator("table.results")).toHaveCount(0);
  await expect(resultStatus(page)).toHaveCount(0);
  // 摘要来自 get_judge_result（带 lastTaskId 的题目），不是 get_current_judge 的完整报告。
  // 开发态 StrictMode 会把 effect 跑两遍，所以只断言「至少一次、参数是 lastTaskId」。
  const calls = await page.evaluate(() => window.__clearnerMock.state.calls.filter((call) => call.cmd === "get_judge_result").map((call) => call.args?.["taskId"]));
  expect(calls.length).toBeGreaterThanOrEqual(1);
  const lastTaskId = await page.evaluate((problemId) => window.__clearnerMock.state.users.find((entry) => entry.progress[problemId])?.progress[problemId]?.lastTaskId ?? null, PROBLEM);
  expect(calls.every((taskId) => taskId === lastTaskId)).toBe(true);

  // 重新提交：摘要让位给完整结果。
  await replaceEditorText(page, "// EXPECT_AC\n");
  await judgeButton(page, "SUBMIT").click();
  await expect(resultStatus(page)).toHaveClass(/status-ok/);
  await expect(page.locator("[data-summary]")).toHaveCount(0);
  await expect(page.locator("table.results tbody tr")).toHaveCount(5);

  // 别的题不显示这份摘要。
  await openProblem(page, "hello-c");
  await expect(page.locator("[data-summary]")).toHaveCount(0);
});
