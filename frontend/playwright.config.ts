import { defineConfig } from "@playwright/test";

/**
 * Playwright E2E（架构 §18.1）：`vite --mode e2e` 起前端，IPC 由 MockGateway 替换，
 * 不需要 Rust 侧；只跑 Chromium（WebView2 同源），用例在 `e2e/`。
 * 每个用例一个全新浏览器上下文：MockGateway 的落库状态在 sessionStorage，天然隔离。
 */
export default defineConfig({
  testDir: "./e2e",
  testMatch: "**/*.spec.ts",
  fullyParallel: true,
  forbidOnly: Boolean(process.env["CI"]),
  retries: process.env["CI"] ? 2 : 0,
  reporter: process.env["CI"] ? [["github"], ["list"]] : [["list"]],
  use: {
    baseURL: "http://127.0.0.1:1421",
    locale: "zh-CN",
    viewport: { width: 1400, height: 900 },
    trace: "retain-on-failure",
  },
  projects: [{ name: "chromium", use: { browserName: "chromium" } }],
  webServer: {
    command: "vite --mode e2e",
    url: "http://127.0.0.1:1421",
    reuseExistingServer: !process.env["CI"],
    timeout: 60_000,
  },
});
