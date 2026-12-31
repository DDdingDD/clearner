/**
 * 第三方许可（INS-006 / NFR-PKG-003；架构 §16.1）：四组结构化清单（工具链 / Rust / npm / WebView2）按需加载、
 * 每组带总数，超过 50 条折叠到「显示全部」；来源页只是文字不是链接；内置编译器的许可全文缺失
 * （`notices-unavailable`）只影响 `<pre>`，四组清单照常。阶段 2(b)：每条可按需「查看全文」（`get_license_text`），
 * 没收录的包说明而不报错。
 */

import { expect, test } from "@playwright/test";

import { bootstrap, goSettings, scenario } from "./helpers";

const SECTION = '[data-settings-section="notices"]';

/** 各组 `[group, count]`：与 mock 的 NOTICES_ENTRIES 一致。 */
const GROUP_COUNTS = [
  ["toolchain", "2"],
  ["rust", "53"],
  ["npm", "3"],
  ["webview2", "1"],
];

test.beforeEach(async ({ page }) => {
  await bootstrap(page, "许可用户");
});

test("四组清单按需加载并标出总数，长组可展开；许可全文不可用时四组仍在", async ({ page }) => {
  await goSettings(page);
  const section = page.locator(SECTION);
  // 按需加载：未点按钮前四组都不在。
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
  // WebView2 组标题与那一条（名称 / 版本 / 许可证名）。
  await expect(section.locator('[data-notices-group="webview2"] h3')).toContainText("Microsoft Edge WebView2 固定版运行时");
  await expect(section.locator('[data-notices-group="webview2"] li')).toContainText("159.0.4402.78");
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

  // 许可全文不可用：说明文字替代 <pre>，四组清单与计数不受影响（结构化清单编译期内嵌）。
  await scenario(page, "notices-unavailable");
  await section.locator("button[data-notices-load]").click();
  await expect(section.locator("[data-notices-unavailable]")).toBeVisible();
  await expect(section.locator("pre.notices[data-notices-text]")).toHaveCount(0);
  await expect(groups).toHaveCount(GROUP_COUNTS.length);
  await expect(section.locator('[data-notices-group="rust"]')).toHaveAttribute("data-notice-count", "53");
});

test("每条可按需查看许可全文：首次点击才加载、可收起、未收录只说明、同文本共用 textId", async ({ page }) => {
  await goSettings(page);
  const section = page.locator(SECTION);
  await section.locator("button[data-notices-load]").click();
  await expect(section.locator("[data-notices-group]")).toHaveCount(GROUP_COUNTS.length);

  // 清单加载后没有任何全文块；按钮初始 closed。
  await expect(section.locator("pre.license-text[data-license-text-body]")).toHaveCount(0);
  const gccButton = section.locator('button[data-license-text="mingw-w64-ucrt-x86_64-gcc"][data-license-group="toolchain"]');
  await expect(gccButton).toHaveAttribute("data-license-state", "closed");

  // 首次点击：加载 → ready；全文块带 textId / fileName，内容是多文件拼接。
  await gccButton.click();
  await expect(gccButton).toHaveAttribute("data-license-state", "ready");
  const body = section.locator('pre.license-text[data-license-text-body][data-text-id="copying-runtime-51de840a"]');
  await expect(body).toHaveAttribute("data-file-name", "COPYING.RUNTIME");
  await expect(body).toContainText("===== COPYING.RUNTIME =====");
  await expect(body).toContainText("===== COPYING3 =====");
  await expect(section.locator("pre.license-text[data-license-text-body]")).toHaveCount(1);

  // 收起：closed、全文块消失；再点开直接 ready（已加载过，不重新请求）。
  await gccButton.click();
  await expect(gccButton).toHaveAttribute("data-license-state", "closed");
  await expect(section.locator("pre.license-text[data-license-text-body]")).toHaveCount(0);
  await gccButton.click();
  await expect(gccButton).toHaveAttribute("data-license-state", "ready");
  await expect(section.locator("pre.license-text[data-license-text-body]")).toHaveCount(1);

  // WebView2 组那一条：全文是微软许可条款。
  const webview2 = section.locator('[data-notices-group="webview2"] button[data-license-text][data-license-group="webview2"]');
  await expect(webview2).toHaveCount(1);
  await webview2.click();
  await expect(webview2).toHaveAttribute("data-license-state", "ready");
  await expect(section.locator('[data-notices-group="webview2"] pre.license-text')).toContainText(
    "MICROSOFT EDGE WEBVIEW2 RUNTIME (FIXED VERSION) - LICENSE TERMS",
  );

  // 按内容去重：antd 与 react 的 MIT 文本相同 → 同一个 textId，各自展开。
  for (const name of ["antd", "react"]) {
    await section.locator(`[data-notices-group="npm"] button[data-license-text="${name}"]`).click();
  }
  await expect(section.locator('[data-notices-group="npm"] pre.license-text[data-text-id="license-3c82654b"]')).toHaveCount(2);

  // 未收录（tokio → null）：说明文字、没有全文块、不是错误。
  const tokio = section.locator('[data-notices-group="rust"] button[data-license-text="tokio"]');
  await tokio.click();
  await expect(tokio).toHaveAttribute("data-license-state", "missing");
  await expect(section.locator('[data-notices-group="rust"] [data-license-text-missing]')).toBeVisible();
  await expect(section.locator('[data-notices-group="rust"] pre.license-text')).toHaveCount(0);
  await expect(section.locator('.error[role="alert"]')).toHaveCount(0);
});
