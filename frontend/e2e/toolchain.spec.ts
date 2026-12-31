/**
 * 工具链完整性（INS-003；架构 §11.4）：严格模式下只有 `ready` 能启动判题；损坏只禁用判题并指出修复入口，
 * 设置页列出失败明细；手动校验的进度经 `toolchain-status` 事件推进，校验期间后端拒绝判题，
 * 最终状态以命令返回值为准。
 */

import { expect, test } from "@playwright/test";

import { PROBLEM, bootstrap, contextOf, goSettings, invokeCode, judgeButton, openProblem, scenario } from "./helpers";

const SECTION = '[data-settings-section="toolchain"]';

test.beforeEach(async ({ page }) => {
  await bootstrap(page, "工具链用户");
});

test("损坏：运行 / 提交禁用并指向设置页，明细列出四类失败与修复指引；未修复时重新校验仍损坏", async ({ page }) => {
  await openProblem(page, PROBLEM);
  await scenario(page, "toolchain-corrupt");
  await expect(page.locator(".workspace-header .toolchain-corrupt")).toBeVisible();
  await expect(judgeButton(page, "RUN")).toBeDisabled();
  await expect(judgeButton(page, "SUBMIT")).toBeDisabled();
  await expect(page.locator(".result-panel .toolchain-corrupt")).toContainText("设置");
  // 后端同样拒绝（不是前端自己推断）：detail 就是整份完整性明细。
  const code = await invokeCode(page, "start_judge", {
    userContext: await contextOf(page),
    problemId: PROBLEM,
    mode: "RUN",
    source: "int main(void) { return 0; }",
    generation: 1,
    revision: 1,
  });
  expect(code).toBe("TOOLCHAIN_INTEGRITY_FAILED");

  await goSettings(page);
  const section = page.locator(SECTION);
  await expect(section).toHaveAttribute("data-toolchain-state", "corrupt");
  await expect(section.locator("[data-toolchain-verified]")).toHaveCount(0);
  await expect(section.locator("[data-toolchain-repair]")).toBeVisible();
  // 四类明细按后端字段顺序合并：缺失 / 无法读取 / 大小不符 / 哈希不匹配。
  const paths = await section
    .locator("ul[data-toolchain-detail] li[data-integrity-path]")
    .evaluateAll((items) => items.map((item) => (item as HTMLElement).dataset["integrityPath"] ?? ""));
  expect(paths).toEqual(["bin/cc1.exe", "lib/libmingwex.a", "bin/gcc.exe", "bin/as.exe", "lib/libc.a"]);
  await expect(section.locator("li[data-integrity-path='bin/gcc.exe']")).toContainText("大小不符");

  // 重新校验：进度事件先到（按钮禁用、修复指引暂隐），最终以返回的损坏状态收口。
  await section.locator("button[data-toolchain-verify]").click();
  await expect(section.locator("[data-toolchain-progress]")).toBeVisible();
  await expect(section.locator("[data-toolchain-repair]")).toHaveCount(0);
  await expect(section.locator("button[data-toolchain-verify]")).toBeDisabled();
  await expect(section).toHaveAttribute("data-toolchain-state", "corrupt");
  await expect(section.locator("button[data-toolchain-verify]")).toBeEnabled();
  await expect(section.locator("[data-toolchain-progress]")).toHaveCount(0);
  await expect(section.locator("[data-toolchain-repair]")).toBeVisible();
});

test("手动校验：进度条随事件推进，校验期间后端拒绝判题，通过后显示校验记录并恢复判题", async ({ page }) => {
  await goSettings(page);
  const section = page.locator(SECTION);
  await expect(section).toHaveAttribute("data-toolchain-state", "ready");
  await expect(section.locator("[data-toolchain-verified]")).toHaveAttribute("data-file-count", "1910");
  // TBD-12（D33）：Ready 只代表文件完整；ANSI 路径限制与修复方向常驻可见。
  await expect(section.locator("[data-toolchain-path-limit]")).toContainText("TBD-12");
  await expect(section.locator("[data-toolchain-path-limit]")).toContainText("纯 ASCII");

  await section.locator("button[data-toolchain-verify]").click();
  await expect(section.locator('[data-toolchain-progress][data-done="0"][data-total="12"]')).toBeVisible();
  await expect(section.locator("button[data-toolchain-verify]")).toBeDisabled();
  expect(
    await invokeCode(page, "start_judge", {
      userContext: await contextOf(page),
      problemId: PROBLEM,
      mode: "RUN",
      source: "int main(void) { return 0; }",
      generation: 1,
      revision: 1,
    }),
  ).toBe("TOOLCHAIN_UNAVAILABLE");
  await expect(section.locator('[data-toolchain-progress][data-done="6"]')).toBeVisible();

  await expect(section).toHaveAttribute("data-toolchain-state", "ready");
  await expect(section.locator("[data-toolchain-progress]")).toHaveCount(0);
  await expect(section.locator("[data-toolchain-verified]")).toBeVisible();
  await expect(section.locator("button[data-toolchain-verify]")).toBeEnabled();
  expect(await page.evaluate(() => window.__clearnerMock.state.toolchainProgress)).toEqual([0, 6, 12]);

  // 回到工作区：运行 / 提交恢复可用。
  await openProblem(page, PROBLEM);
  await expect(judgeButton(page, "RUN")).toBeEnabled();
  await expect(judgeButton(page, "SUBMIT")).toBeEnabled();
});
