#!/usr/bin/env node
/**
 * 发布产物离线检查（架构 §13.3、§18.1；CI 的 Windows 作业在 `npm run build` 之后运行）。
 *
 * 桌面应用从本地磁盘加载：dist 不得引用任何远程资源（字体、样式、脚本、图片），也不得包含
 * Playwright E2E 用的 MockGateway（它只在 `vite --mode e2e` 的 alias 下可达）。
 *
 * 检查项：
 *   ① index.html：<link href> / <script src> / <img src> / <source src> / <video|audio src> 不指向 http(s)；
 *   ② 所有 .css：`url(http…)、`@import "http…`、`@import url(http…`；
 *   ③ 所有 .js：不含哨兵 `__clearner_mock_gateway__` 与 `__clearnerMock`。
 * 退出码：0 通过；1 发现违规；2 操作错误（dist 缺失，先 `npm run build`）。
 */

import { readdir, readFile, stat } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const frontendDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const distDir = path.join(frontendDir, "dist");

/** 与 e2e/mock/index.ts 的 MOCK_GATEWAY_SENTINEL 一致。 */
const SENTINELS = ["__clearner_mock_gateway__", "__clearnerMock"];

/** HTML 里引用外部资源的属性（含 `srcset`、`poster` 等少见写法）。 */
const HTML_REMOTE = /\b(?:href|src|srcset|poster|action)\s*=\s*["']\s*https?:\/\//i;
/** CSS 的 url(...) 与 @import。 */
const CSS_REMOTE = /url\(\s*['"]?\s*https?:\/\/|@import\s+(?:url\(\s*)?['"]?\s*https?:\/\//i;

async function walk(dir) {
  const entries = await readdir(dir, { withFileTypes: true });
  const files = [];
  for (const entry of entries) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      files.push(...(await walk(full)));
    } else {
      files.push(full);
    }
  }
  return files;
}

async function main() {
  const indexPath = path.join(distDir, "index.html");
  let indexStat;
  try {
    indexStat = await stat(indexPath);
  } catch {
    console.error(`操作错误：找不到 ${indexPath}；先运行 npm run build`);
    process.exit(2);
  }
  if (!indexStat.isFile()) {
    console.error(`操作错误：${indexPath} 不是文件`);
    process.exit(2);
  }

  const files = await walk(distDir);
  const htmlFiles = files.filter((file) => file.endsWith(".html"));
  const cssFiles = files.filter((file) => file.endsWith(".css"));
  const jsFiles = files.filter((file) => file.endsWith(".js"));
  const violations = [];

  for (const file of htmlFiles) {
    const text = await readFile(file, "utf8");
    for (const match of text.matchAll(new RegExp(HTML_REMOTE.source, "gi"))) {
      violations.push(`${path.relative(distDir, file)}: ${match[0]}`);
    }
  }
  for (const file of cssFiles) {
    const text = await readFile(file, "utf8");
    for (const match of text.matchAll(new RegExp(CSS_REMOTE.source, "gi"))) {
      violations.push(`${path.relative(distDir, file)}: ${match[0]}`);
    }
  }
  for (const file of jsFiles) {
    const text = await readFile(file, "utf8");
    for (const sentinel of SENTINELS) {
      let from = 0;
      let at = text.indexOf(sentinel, from);
      while (at !== -1) {
        violations.push(`${path.relative(distDir, file)}: 含 E2E MockGateway 哨兵 ${sentinel}`);
        from = at + sentinel.length;
        at = text.indexOf(sentinel, from);
      }
    }
  }

  console.log(`dist：${htmlFiles.length} 个 html、${cssFiles.length} 个 css、${jsFiles.length} 个 js`);
  if (violations.length > 0) {
    console.error(`离线检查失败（${violations.length} 处）：`);
    for (const violation of violations) {
      console.error(`  - ${violation}`);
    }
    process.exit(1);
  }
  console.log("离线检查通过：没有远程资源引用，也不含 MockGateway。");
}

main().catch((error) => {
  console.error(`操作错误：${error instanceof Error ? error.message : String(error)}`);
  process.exit(2);
});
