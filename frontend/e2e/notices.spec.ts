/**
 * 第三方许可（INS-006 / NFR-PKG-003；架构 §16.1）：三组结构化清单（工具链 / Rust / npm）按需加载、每组带总数，
 * 超过 50 条折叠到「显示全部」；来源页只是文字不是链接；内置编译器的许可全文缺失（`notices-unavailable`）
 * 只影响 `<pre>`，三组清单照常。
 */

import { expect, test } from "@playwright/test";

import { bootstrap, goSettings, scenario } from "./helpers";

const SECTION = '[data-settings-section="notices"]';

/** 各组 `[group, count]`：与 mock 的 NOTICES_ENTRIES 一致。 */
const GROUP_COUNTS = [
  ["toolchain", "2"],
  ["rust", "53"],
  ["npm", "3"],
];

test.beforeEach(async ({ page }) => {
  await bootstrap(page, "许可用户");
});

test("三组清单按需加载并标出总数，长组可展开；许可全文不可用时三组仍在", async ({ page }) => {
  await goSettings(page);
  const section = page.locator(SECTION);
  // 按需加载：未点按钮前三组都不在。
  await expect(section.locator("[data-notices-group]")).toHaveCount(0);

  await section.locator("button[data-notices-load]").click();
  await expect(section.locator("pre.notices[data-notices-text]")).toBeVisible();
  const groups = section.locator("[data-notices-group]");
  await expect(groups).toHaveCount(GROUP_COUNTS.length);
  expect(
    await groups.evaluateAll((nodes) =>
      nodes.map((node) => [(node as HTMLElement).dataset["noticesGroup"], (node as HTMLElement).dataset["noticeCount"]]),
    ),
  ).toEqual(GROUP_COUNTS);

  // 每条：名称 / 版本 / 许可证 / 来源页；`license = null` 显示「许可证未知」而不是空白。
  const gcc = section.locator('[data-notices-group="toolchain"] li[data-notice-name="mingw-w64-ucrt-x86_64-gcc"]');
  await expect(gcc).toContainText("16.2.0-9");
  await expect(gcc).toContainText("GPL-3.0-or-later WITH GCC-exception-3.1");
  await expect(gcc).toContainText("https://packages.msys2.org/package/mingw-w64-ucrt-x86_64-gcc");
  await expect(section.locator('[data-notices-group="npm"] li[data-notice-name="left-pad"] .notice-license-unknown')).toBeVisible();
  await expect(section.locator('[data-notices-group="rust"] li[data-notice-name="serde"]')).toContainText("MIT OR Apache-2.0");
  // 来源页只是文字（没有 opener，也不该从应用里打开外部链接）。
  await expect(section.locator("[data-notices-group] a")).toHaveCount(0);

  // rust 组 53 条：先列 50，展开后 53，展开按钮消失；没超过阈值的组没有展开按钮。
  const rust = section.locator('[data-notices-group="rust"]');
  await expect(rust.locator("ul.notice-list li")).toHaveCount(50);
  await expect(rust.locator("button[data-notices-expand='rust']")).toContainText("还有 3 项");
  await rust.locator("button[data-notices-expand='rust']").click();
  await expect(rust.locator("ul.notice-list li")).toHaveCount(53);
  await expect(rust.locator("button[data-notices-expand='rust']")).toHaveCount(0);
  await expect(section.locator('[data-notices-group="toolchain"] button[data-notices-expand]')).toHaveCount(0);

  // 许可全文不可用：说明文字替代 <pre>，三组清单与计数不受影响（结构化清单编译期内嵌）。
  await scenario(page, "notices-unavailable");
  await section.locator("button[data-notices-load]").click();
  await expect(section.locator("[data-notices-unavailable]")).toBeVisible();
  await expect(section.locator("pre.notices[data-notices-text]")).toHaveCount(0);
  await expect(groups).toHaveCount(GROUP_COUNTS.length);
  await expect(section.locator('[data-notices-group="rust"]')).toHaveAttribute("data-notice-count", "53");
});
