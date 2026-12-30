/// <reference types="vitest/config" />
import { fileURLToPath } from "node:url";
import { defineConfig, loadEnv, type UserConfig } from "vite";
import react from "@vitejs/plugin-react";

// Tauri 开发态约定：前端 1420、HMR 1421，须与 apps/desktop/src-tauri/tauri.conf.json 的 devUrl 一致。
// Playwright E2E 跑 `vite --mode e2e`：端口改用 1421，网关装配点由 alias 换成 e2e/mock/index.ts（架构 §18.1）。
export default defineConfig(({ mode }) => {
  // 前缀传空字符串：连同 TAURI_DEV_HOST / TAURI_ENV_* 一起读入（由 tauri cli 以环境变量注入）。
  const env = loadEnv(mode, ".", "");
  const devHost = env["TAURI_DEV_HOST"];
  const debug = Boolean(env["TAURI_ENV_DEBUG"]);
  const e2e = mode === "e2e";

  const server: NonNullable<UserConfig["server"]> = {
    port: e2e ? 1421 : 1420,
    strictPort: true,
    // E2E 显式听 IPv4：Playwright 的 webServer 探活与 baseURL 都是 127.0.0.1，而 `localhost` 在部分
    // Windows 机器上只解析到 ::1（Vite 默认 host 只听 localhost）。
    host: e2e ? "127.0.0.1" : devHost || false,
    // src-tauri 的变更由 cargo 处理，避免触发前端整页刷新。
    watch: { ignored: ["**/src-tauri/**"] },
  };
  if (devHost) {
    server.hmr = { host: devHost, port: 1421 };
  }

  return {
    plugins: [react()],
    // 保留 tauri cli 打印的 Rust 日志。
    clearScreen: false,
    server,
    // 只劫持对装配点 `./gateways` / `../gateways` 的导入；`gateways/types`、`gateways/ipc` 原样保留。
    ...(e2e
      ? {
          resolve: {
            alias: [{ find: /^(?:\.\.?\/)+gateways$/, replacement: fileURLToPath(new URL("./e2e/mock/index.ts", import.meta.url)) }],
          },
        }
      : {}),
    // Vite 默认只暴露 VITE_ 前缀；Tauri 约定的 TAURI_ENV_* 需要显式放行。
    envPrefix: ["VITE_", "TAURI_ENV_*"],
    build: {
      // WebView2 (Windows) 与 WKWebView (macOS) 的基线；Tauri 文档推荐值。
      target: env["TAURI_ENV_PLATFORM"] === "windows" ? "chrome105" : "safari13",
      // Vite 8 内置 oxc；"esbuild" 需要单独安装 esbuild 包，不再随 vite 附带。
      minify: debug ? false : "oxc",
      // 桌面应用从本地磁盘加载，0(b) 不做代码分割；CodeMirror + React 单 chunk 约 750 kB 属预期。
      chunkSizeWarningLimit: 900,
      sourcemap: debug,
    },
    test: {
      // 0(b) 的前端测试只覆盖纯逻辑（自动保存控制器、store），不需要 DOM。
      environment: "node",
      include: ["src/**/*.test.ts"],
    },
  };
});
