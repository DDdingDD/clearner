#!/usr/bin/env node
/**
 * 桌面骨架最小冒烟（阶段 0(b)，手动运行，不进 CI）：tauri-driver + msedgedriver + webdriver 客户端。
 *
 * 前置：
 *   - `cargo install tauri-driver`；
 *   - msedgedriver 与本机 WebView2 运行时同版本，解压到 target/msedgedriver/msedgedriver.exe
 *     （或用环境变量 MSEDGEDRIVER 指定路径）；
 *   - `cargo build --locked -p clearner-desktop` 已产出 target/debug/clearner.exe（dev 配置加载 devUrl，不内嵌 dist）。
 *
 * 可选环境变量：`CLEARNER_SMOKE_EXE` 指定被测 exe；`CLEARNER_SMOKE_EMBEDDED=1` 表示该 exe 已内嵌前端资产
 * （`cargo build --release --locked --features tauri/custom-protocol -p clearner-desktop`），此时不起 vite。
 *
 * 流程：起 vite(1420) → 起 tauri-driver(4444) → 新建会话 → 建档 → 学习路径（12 单元 / 24 小单元 / 36 题 / 12 测验可点）
 *      → 顶栏进练习列表 → 点进「两数之和」→ 编辑器挂载 → 键入 → 自动保存落盘 → 运行(WA) → 提交(WA)
 *      → 粘贴正确程序提交(AC) → 返回列表看到「已完成」→ 再进题
 *      → 顶栏回学习路径（反映 AC）→ 进教程（标题 id / 目录 / 跳转高亮）→ 标记已读 → 返回看到小单元「进行中 / 已读」
 *      → 进测验：提交前无答案 / 解析 → 全选正确项提交 → 满分通过、解析可见、历史 1 条 → 再测一次 → 路径显示已通过
 *      → 用户菜单：新建第二个档案并切换 → 路径为空且显示新用户名 → 切回原档案进度恢复
 *      → 重命名第二个档案 → 删除第二个档案（第一次确认取消不改 → 两次确认后列表回到 1 个）
 *      → 设置页改字号 → 许可区（全文可用或提示不可用 + 工具链 / Rust / npm / WebView2 四组结构化清单 + 按需查看 gcc 许可全文）
 *      → 工具链区（启动期校验记录 → 手动重新校验经校验中回到就绪）→ 经学习路径进题，编辑器字号生效
 *      → 关闭握手(WM_CLOSE → 前端刷盘 → 自行退出)
 *      → 重开同一数据目录直接进学习路径且已读 / 已完成 / 字号都持久化 → 进题内容一致 + 上次提交摘要（JDG-011）
 *      → 清空学习进度：第一次确认取消不改数据 → 两次确认后进度清空、代码文件保留
 *      → 第二实例立即退出 → 再次关闭握手。
 * 只用 `webdriver` 包的原始 W3C 协议命令（没有 webdriverio 的 `$`/`waitUntil` 便捷方法）。
 * `data-problem-id` 在学习路径、练习列表、教程页都有：列表相关断言一律用 `[data-route="problems"]` 限定。
 * 数据目录隔离到 target/smoke-data；退出码 0 表示全部断言通过。
 */

import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { createConnection } from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { ELEMENT_KEY, WebDriver } from "webdriver";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const frontendDir = path.join(repoRoot, "frontend");
const targetDir = path.join(repoRoot, "target");
const appExe = process.env["CLEARNER_SMOKE_EXE"] ?? path.join(targetDir, "debug", "clearner.exe");
// `CLEARNER_SMOKE_EMBEDDED=1`：exe 已内嵌前端资产（`--features tauri/custom-protocol` 的发布构建），不起 vite。
const embeddedAssets = process.env["CLEARNER_SMOKE_EMBEDDED"] === "1";
const msedgedriver = process.env["MSEDGEDRIVER"] ?? path.join(targetDir, "msedgedriver", "msedgedriver.exe");
const dataDir = path.join(targetDir, "smoke-data");
const driverLog = path.join(targetDir, "smoke-driver.log");
const VITE_PORT = 1420;
const DRIVER_PORT = 4444;
const CSS = "css selector";

// W3C WebDriver 键码（webdriver 9 的纯客户端不再内置 Key 常量）。
const KEY_CTRL = "\uE009";
const KEY_END = "\uE010";
const KEY_ENTER = String.fromCharCode(0xe007);

/** 每次 newSession 都由 tauri-driver 拉起一份应用进程（同一数据目录，用于重启恢复场景）。 */
const SESSION = {
  hostname: "127.0.0.1",
  port: DRIVER_PORT,
  path: "/",
  capabilities: { "tauri:options": { application: appExe } },
  logLevel: "error",
};

const results = [];
let failures = 0;
let driverOutput = "";

function check(name, ok, detail = "") {
  results.push({ name, ok, detail });
  if (!ok) {
    failures += 1;
  }
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
}

async function waitForPort(port, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const open = await new Promise((resolve) => {
      // Windows 上 localhost 可能只解析到 ::1（vite 以 host:false 监听 localhost），两个地址族都要试。
      const socket = createConnection({ port, host: "localhost", autoSelectFamily: true });
      socket.once("connect", () => {
        socket.destroy();
        resolve(true);
      });
      socket.once("error", () => resolve(false));
    });
    if (open) {
      return true;
    }
    await sleep(200);
  }
  return false;
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

async function waitFor(probe, timeoutMs, message) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const value = await probe().catch(() => null);
    if (value) {
      return value;
    }
    await sleep(150);
  }
  throw new Error(`${message}（${timeoutMs} ms）`);
}

/** W3C 元素引用形如 `{ "element-6066-…": "<id>" }`；兼容直接的 id 字符串。 */
function elementId(element) {
  if (typeof element === "string") {
    return element;
  }
  const key = Object.keys(element).find((name) => name === ELEMENT_KEY || name.startsWith("element-"));
  if (!key) {
    throw new Error(`无法识别的元素引用：${JSON.stringify(element)}`);
  }
  return element[key];
}

/** tauri-driver 对失败的查找会以 HTTP 200 返回错误体，客户端不会 reject，这里统一识别。 */
function unwrap(result, what) {
  if (result && typeof result === "object" && typeof result["error"] === "string") {
    const error = new Error(`${what} 失败：${result["error"]}`);
    error.code = result["error"];
    throw error;
  }
  return result;
}

const find = async (driver, selector) => {
  try {
    return unwrap(await driver.findElement(CSS, selector), `findElement ${selector}`);
  } catch (error) {
    if (error.code === "no such element") {
      return null;
    }
    throw error;
  }
};
const findAll = async (driver, selector) => {
  const elements = unwrap(await driver.findElements(CSS, selector), `findElements ${selector}`);
  return Array.isArray(elements) ? elements : [];
};
const textOf = async (driver, element) =>
  String(unwrap(await driver.getElementText(elementId(element)), "getElementText") ?? "")
    .replace(/\s+/g, " ")
    .trim();
const attrOf = async (driver, element, name) =>
  String(unwrap(await driver.getElementAttribute(elementId(element), name), "getElementAttribute") ?? "");
/** DOM 属性（如受控输入框的实时 `value`，不是 HTML attribute）。 */
const propOf = async (driver, element, name) =>
  String(unwrap(await driver.getElementProperty(elementId(element), name), "getElementProperty") ?? "");
const click = (driver, element) => unwrap(driver.elementClick(elementId(element)), "elementClick");
const sendKeys = (driver, element, text) => unwrap(driver.elementSendKeys(elementId(element), text), "elementSendKeys");

/**
 * 等待元素出现且几何位置连续两次读数一致（间隔一个轮询周期）后再交还给调用方点击。
 * antd 对话框入场有约 0.3 s 的缩放动画：WebDriver 的 elementClick 按命中测试那一刻的几何中心派发事件，
 * 动画中按钮下一帧就移开了，点击「成功」却没有触发 onClick——对话框内的按钮一律等停稳再点。
 */
async function waitForStill(driver, selector, timeoutMs, message) {
  let previous = null;
  return waitFor(async () => {
    const element = await find(driver, selector);
    if (!element) {
      return null;
    }
    const rect = unwrap(await driver.getElementRect(elementId(element)), `getElementRect ${selector}`);
    const box = `${Math.round(rect.x)},${Math.round(rect.y)},${Math.round(rect.width)},${Math.round(rect.height)}`;
    if (previous === box) {
      return element;
    }
    previous = box;
    return null;
  }, timeoutMs, message);
}

async function findFile(dir, name) {
  if (!existsSync(dir)) {
    return null;
  }
  let entries;
  try {
    entries = await readdir(dir, { withFileTypes: true });
  } catch {
    return null;
  }
  for (const entry of entries) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      const nested = await findFile(full, name);
      if (nested) {
        return nested;
      }
    } else if (entry.name === name) {
      return full;
    }
  }
  return null;
}

function collectOutput(child) {
  child.stdout.on("data", (chunk) => {
    driverOutput += chunk.toString();
  });
  child.stderr.on("data", (chunk) => {
    driverOutput += chunk.toString();
  });
}

/** 运行外部命令并返回退出码（stdout 丢弃）；`env` 叠加在当前环境之上。 */
function runCommand(command, args, env = {}) {
  return new Promise((resolve) => {
    const child = spawn(command, args, { stdio: "ignore", env: { ...process.env, ...env } });
    child.once("error", () => resolve(-1));
    child.once("exit", (code) => resolve(code ?? -1));
  });
}

/** 依次按下若干「修饰键 + 普通键」组合（如 Ctrl+A）。 */
async function pressKeys(driver, combinations) {
  const actions = [];
  for (const [modifier, key] of combinations) {
    actions.push(
      { type: "keyDown", value: modifier },
      { type: "keyDown", value: key },
      { type: "keyUp", value: key },
      { type: "keyUp", value: modifier },
    );
  }
  await driver.performActions([{ type: "key", id: "keyboard", actions }]);
  await driver.releaseActions();
}

/** tasklist 查询镜像名是否仍在运行（只用于等待应用自行退出）。 */
async function isProcessAlive(imageName) {
  const output = await new Promise((resolve) => {
    const child = spawn("tasklist.exe", ["/FI", `IMAGENAME eq ${imageName}`, "/NH", "/FO", "CSV"], {
      stdio: ["ignore", "pipe", "pipe"],
    });
    let text = "";
    child.stdout.on("data", (chunk) => {
      text += chunk.toString();
    });
    child.once("exit", () => resolve(text));
  });
  return output.toLowerCase().includes(imageName.toLowerCase());
}

/** 等待 clearner.exe 退出（轮询 tasklist），超时返回 false。 */
async function waitExit(timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (!(await isProcessAlive("clearner.exe"))) {
      return true;
    }
    await sleep(150);
  }
  return false;
}

/** 数据目录里最新一天的日志全文（同一天多次启动追加在同一文件）。 */
async function readLogText() {
  const logsDir = path.join(dataDir, "logs");
  const names = (await readdir(logsDir).catch(() => []))
    .filter((name) => name.startsWith("clearner.log."))
    .sort();
  const latest = names.at(-1);
  return latest ? readFile(path.join(logsDir, latest), "utf8") : "";
}

const countOf = (text, needle) => text.split(needle).length - 1;

async function main() {
  if (!existsSync(appExe)) {
    throw new Error(`缺少 ${appExe}；先运行 cargo build --locked -p clearner-desktop`);
  }
  if (!existsSync(msedgedriver)) {
    throw new Error(
      `缺少 msedgedriver：${msedgedriver}；下载与本机 WebView2 同版本的 edgedriver_win64.zip 并解压到 target/msedgedriver`,
    );
  }

  await rm(dataDir, { recursive: true, force: true });
  await mkdir(dataDir, { recursive: true });

  // 1. Vite dev server（dev 配置的 exe 从 devUrl 加载前端；内嵌资产的发布构建不需要）。
  const vite = embeddedAssets
    ? null
    : spawn(process.execPath, [path.join(frontendDir, "node_modules", "vite", "bin", "vite.js")], {
        cwd: frontendDir,
        stdio: ["ignore", "pipe", "pipe"],
      });
  if (vite) {
    collectOutput(vite);
  }

  // 2. tauri-driver：应用进程继承下面的环境变量，数据目录与开发态隔离。
  const tauriDriver = spawn(
    "tauri-driver",
    ["--native-driver", msedgedriver, "--port", String(DRIVER_PORT)],
    { env: { ...process.env, CLEARNER_DATA_DIR: dataDir, CLEARNER_TRACE: "info" }, stdio: ["ignore", "pipe", "pipe"] },
  );
  collectOutput(tauriDriver);

  let driver = null;
  try {
    if (!embeddedAssets && !(await waitForPort(VITE_PORT, 30_000))) {
      throw new Error("vite 未在 30 s 内监听 1420");
    }
    if (!(await waitForPort(DRIVER_PORT, 30_000))) {
      throw new Error(`tauri-driver 未在 30 s 内监听 ${DRIVER_PORT}`);
    }

    // 3. 新建会话 = 启动应用窗口。
    const sessionStart = Date.now();
    driver = await WebDriver.newSession(SESSION);
    check("窗口创建（WebDriver 会话）", true, `${Date.now() - sessionStart} ms`);

    // 固定版运行时首次启动要先初始化用户数据目录，页面可能晚于会话创建就绪（安装后 exe 首启实测
    // 一次 getTitle 为空）；和其它项一样等而不是一锤定音。
    const title = await waitFor(async () => ((await driver.getTitle()) === "Clearner" ? "Clearner" : null), 15_000, "窗口标题未变为 Clearner").catch((error) => {
      check("窗口标题", false, error.message);
      return null;
    });
    if (title !== null) {
      check("窗口标题", true);
    }

    // 4. 建档页。
    const nameInput = await waitFor(() => find(driver, "#display-name"), 30_000, "建档页未出现");
    check("首次启动进入建档页", true);
    await sendKeys(driver, nameInput, "冒烟测试");
    await click(driver, await find(driver, "button[type=submit]"));

    // 5. 学习路径页（LRN-001/004/014）：建档后进学习路径；推荐项是第一个未完成小单元；
    //    首版内容 12 大单元 / 24 小单元 / 12 测验 / 36 题，测验节点是指向测验页的链接（1c）。
    const PROBLEM = "sum-two-numbers";
    const QUIZ = "intro-c-quiz";
    const PATH = '[data-route="learning-path"]';
    const recommended = await waitFor(() => find(driver, `${PATH} [data-recommended-type]`), 30_000, "学习路径页未出现");
    check("建档后进入学习路径页", (await findAll(driver, PATH)).length === 1);
    const recommendedType = await attrOf(driver, recommended, "data-recommended-type");
    const recommendedId = await attrOf(driver, recommended, "data-recommended-id");
    check(
      "推荐项为第一个未完成小单元",
      recommendedType === "LESSON" && recommendedId === "first-program" && (await attrOf(driver, recommended, "data-all-completed")) === "false",
      `${recommendedType} ${recommendedId}`,
    );
    const unitCount = (await findAll(driver, `${PATH} section[data-unit-id]`)).length;
    const lessonCount = (await findAll(driver, `${PATH} li[data-lesson-id]`)).length;
    const quizCount = (await findAll(driver, `${PATH} .quiz-node[data-quiz-id]`)).length;
    check("学习路径列出 12 大单元 / 24 小单元 / 12 测验", unitCount === 12 && lessonCount === 24 && quizCount === 12, `${unitCount}/${lessonCount}/${quizCount}`);
    check("学习路径列出 36 道练习", (await findAll(driver, `${PATH} [data-problem-id]`)).length === 36);
    check("全部小单元未开始", (await findAll(driver, `${PATH} [data-lesson-status="NOT_STARTED"]`)).length === 24);
    const firstQuiz = await find(driver, `${PATH} [data-quiz-id="${QUIZ}"]`);
    check(
      "测验节点是指向测验页的链接且初始未通过",
      firstQuiz !== null && (await attrOf(driver, firstQuiz, "data-quiz-status")) === "NOT_PASSED" && (await findAll(driver, `${PATH} .quiz-node a[href='#/quizzes/${QUIZ}']`)).length === 1,
    );
    const firstTutorial = await find(driver, `${PATH} [data-tutorial-id="first-c-program"]`);
    check(
      "小单元带教程入口且初始未读",
      firstTutorial !== null && (await attrOf(driver, firstTutorial, "href")) === "#/tutorials/first-c-program" && (await findAll(driver, `${PATH} [data-lesson-id="first-program"][data-tutorial-read="false"]`)).length === 1,
    );

    // 6. 顶栏「练习」进列表：按学习路径顺序列出首版 36 题；点进「两数之和」。
    await click(driver, await waitFor(() => find(driver, ".workspace-header a[href='#/problems']"), 10_000, "未找到顶栏练习链接"));
    const listLink = await waitFor(() => find(driver, `[data-route="problems"] [data-problem-id="${PROBLEM}"]`), 30_000, "练习列表未出现");
    const listed = await findAll(driver, `[data-route="problems"] [data-problem-id]`);
    const firstId = listed[0] ? await attrOf(driver, listed[0], "data-problem-id") : "";
    check("练习列表列出 36 道练习", listed.length === 36, `${listed.length} 道`);
    check("列表按学习路径顺序（首项 hello-clearner）", firstId === "hello-clearner", firstId);
    await click(driver, listLink);

    // 7. 工作区：编辑器挂载（冷启动终点）。
    await waitFor(() => find(driver, ".cm-content"), 30_000, "编辑器未挂载");
    check("编辑器挂载", true, `${Date.now() - sessionStart} ms（含 WebView2 初始化、建档与列表）`);

    const heading = await find(driver, ".problem-panel h2");
    const headingText = heading ? await textOf(driver, heading) : "";
    check("题面面板渲染", headingText === "两数之和", headingText);
    check("题面 Markdown 渲染出标题", (await findAll(driver, ".problem-panel .markdown h2")).length > 0);
    // 公开样例来自题面的 sample-input / sample-expected 围栏（两数之和有 2 组）。
    const sampleInputs = await findAll(driver, '.problem-panel [data-sample="input"]');
    const sampleExpected = await findAll(driver, '.problem-panel [data-sample="expected"]');
    check("公开样例 2 组（输入/输出成对）", sampleInputs.length === 2 && sampleExpected.length === 2, `${sampleInputs.length}/${sampleExpected.length}`);
    // getText 可能带上也由 CSS 伪元素绘制的「输入：」标签，比对前去掉。
    const firstInput = sampleInputs[0] ? (await textOf(driver, sampleInputs[0])).replace("输入：", "").trim() : "";
    check("样例输入围栏内容", firstInput === "1 2", firstInput);
    check("提示初始折叠", (await findAll(driver, ".hints-panel .hint")).length === 0);

    const toolchainWaitStart = Date.now();
    // 严格模式（INS-003、架构 §11.4）：(b) 级全量校验通过前不是 ready，首启约 10 s；命中缓存的启动即时就绪。
    await waitFor(() => find(driver, ".workspace-header .toolchain-ready"), 60_000, "工具链未在 60 s 内就绪（启动期完整性校验）");
    check("工具链就绪徽标（启动期完整性校验通过，INS-003）", true, `${Date.now() - toolchainWaitStart} ms`);

    // 8. 键入：先把光标移到文末，再追加一行（不含会触发 closeBrackets 的字符）。
    const editor = await find(driver, ".cm-content");
    await click(driver, editor);
    await pressKeys(driver, [[KEY_CTRL, KEY_END]]);
    await sendKeys(driver, editor, "\nint smoke_marker = 1;");
    await waitFor(async () => (await textOf(driver, editor)).includes("int smoke_marker = 1;"), 10_000, "键入的文本未出现在编辑器");
    check("编辑器键入", true);

    // 9. 自动保存：约 800 ms 去抖后徽标变为「已保存」，磁盘文件同步更新。
    await waitFor(() => find(driver, ".save-state-saved"), 15_000, "保存徽标未变为已保存");
    const mainC = await findFile(path.join(dataDir, "users"), "main.c");
    const saved = mainC ? await readFile(mainC, "utf8") : "";
    check("自动保存落盘", saved.includes("int smoke_marker = 1;"), mainC ?? "未找到 main.c");

    // 10. 运行：模板未实现 A+B，预期公开用例 WA。
    const runStart = Date.now();
    await click(driver, await waitFor(() => find(driver, "button[data-judge=RUN]:not([disabled])"), 15_000, "运行按钮不可用"));
    const status = await waitFor(async () => {
      const element = await find(driver, ".status");
      return element ? textOf(driver, element) : null;
    }, 90_000, "判题未结束");
    const runMs = Date.now() - runStart;
    check("运行结束且状态为答案错误", status.startsWith("答案错误"), `${runMs} ms · ${status}`);
    const rows = await findAll(driver, "table.results tbody tr");
    check("运行显示全部公开用例", rows.length === 2, `${rows.length} 行`);

    // 11. 提交：首个失败即停，状态仍为答案错误；状态行标注「提交」。
    const submitStart = Date.now();
    await click(driver, await waitFor(() => find(driver, "button[data-judge=SUBMIT]:not([disabled])"), 15_000, "提交按钮不可用"));
    const submitStatus = await waitFor(async () => {
      const element = await find(driver, ".status");
      const value = element ? await textOf(driver, element) : null;
      return value && value.includes("提交") ? value : null;
    }, 90_000, "提交未结束");
    check("提交结束且状态为答案错误", submitStatus.startsWith("答案错误"), `${Date.now() - submitStart} ms · ${submitStatus}`);

    // 12. 正确程序 → 提交 AC。真实逐字键入会被 closeBrackets 自动补全干扰，改用剪贴板整体替换。
    const solved = [
      "#include <stdio.h>",
      "",
      "int main(void) {",
      "    int a, b;",
      "    if (scanf(\"%d %d\", &a, &b) != 2) {",
      "        return 0;",
      "    }",
      "    printf(\"%d\\n\", a + b);",
      "    return 0;",
      "}",
      "",
    ].join("\n");
    const clipFile = path.join(targetDir, "smoke-solution.c");
    await writeFile(clipFile, solved);
    const clipCode = await runCommand("powershell.exe", [
      "-NoProfile",
      "-Command",
      `Get-Content -Raw -LiteralPath '${clipFile}' | Set-Clipboard`,
    ]);
    check("正确程序已放入剪贴板", clipCode === 0, `exit=${clipCode}`);
    const editorForPaste = await find(driver, ".cm-content");
    await click(driver, editorForPaste);
    await pressKeys(driver, [
      [KEY_CTRL, "a"],
      [KEY_CTRL, "v"],
    ]);
    await waitFor(async () => (await textOf(driver, editorForPaste)).includes("scanf"), 10_000, "粘贴未生效");
    // 去抖保存由运行前的 flush 保证（SAV-004），这里不等待徽标。
    const acStart = Date.now();
    await click(driver, await waitFor(() => find(driver, "button[data-judge=SUBMIT]:not([disabled])"), 15_000, "提交按钮不可用"));
    const acStatus = await waitFor(async () => {
      const element = await find(driver, ".status");
      const value = element ? await textOf(driver, element) : null;
      return value && value.includes("提交") && !value.includes("答案错误") ? value : null;
    }, 90_000, "提交（正确程序）未结束");
    check("正确程序提交为已通过", acStatus.startsWith("已通过"), `${Date.now() - acStart} ms · ${acStatus}`);
    const acRows = await findAll(driver, "table.results tbody tr");
    const details = await findAll(driver, "table.results tbody details");
    check("提交显示全部用例（2 公开 + 7 隐藏）且仅公开用例可展开", acRows.length === 9 && details.length === 2, `${acRows.length} 行 / ${details.length} 个可展开`);

    // 13. 返回练习列表：离开路由前刷盘（useBlocker），列表应把本题标为已完成（JDG-009）；再点回本题继续。
    const backLink = await waitFor(() => find(driver, ".workspace-toolbar a[href='#/problems']"), 10_000, "未找到返回链接");
    await click(driver, backLink);
    const completedLink = await waitFor(
      () => find(driver, `[data-route="problems"] [data-problem-id="${PROBLEM}"][data-completed="true"]`),
      15_000,
      "返回列表后本题未标记已完成",
    );
    check("提交 AC 后返回列表标记已完成", true);
    await click(driver, completedLink);
    const reentered = await waitFor(() => find(driver, ".cm-content"), 15_000, "再次进入工作区时编辑器未挂载");
    check("再次进入工作区内容一致", (await textOf(driver, reentered)).includes("scanf"));

    // 14. 教程阅读（LRN-002/004/007/010/011）：顶栏回学习路径（反映 AC）→ 进教程 → 标题 id 与目录一致
    //     → 目录跳转后当前项高亮 → 标记已读 → 返回看到小单元「进行中 / 已读」。
    await click(driver, await waitFor(() => find(driver, ".workspace-header a[href='#/']"), 10_000, "未找到顶栏学习路径链接"));
    await waitFor(
      () => find(driver, `${PATH} [data-problem-id="${PROBLEM}"][data-completed="true"]`),
      15_000,
      "学习路径页未反映 AC",
    );
    check("学习路径页反映已完成", true);
    const TUTORIAL = "printf-and-variables";
    await click(driver, await waitFor(() => find(driver, `${PATH} [data-tutorial-id="${TUTORIAL}"]`), 10_000, "未找到教程链接"));
    await waitFor(() => find(driver, `[data-route="tutorial"][data-tutorial-id="${TUTORIAL}"]`), 15_000, "教程页未出现");
    await waitFor(async () => (await findAll(driver, ".tutorial-body [id]")).length > 0, 15_000, "教程正文未渲染出带 id 的标题");
    const bodyHeadings = await findAll(driver, ".tutorial-body h2[id], .tutorial-body h3[id]");
    const tocButtons = await findAll(driver, ".toc button[data-anchor]");
    const bodyIds = [];
    for (const heading of bodyHeadings) {
      bodyIds.push(await attrOf(driver, heading, "id"));
    }
    const tocIds = [];
    for (const button of tocButtons) {
      tocIds.push(await attrOf(driver, button, "data-anchor"));
    }
    check("教程 8 个标题都带锚点 id，目录项与之一致", bodyIds.length === 8 && JSON.stringify(tocIds) === JSON.stringify(bodyIds), `${bodyIds.length} / ${tocButtons.length}`);
    const readBadge = await waitFor(() => find(driver, '[data-route="tutorial"] [data-read]'), 10_000, "未找到已读徽标");
    check("教程初始未读", (await attrOf(driver, readBadge, "data-read")) === "false");
    const thirdToc = tocButtons[2];
    await click(driver, thirdToc);
    await waitFor(async () => (await attrOf(driver, thirdToc, "aria-current")) === "location", 5_000, "目录跳转后当前项未高亮");
    check("目录跳转后当前项高亮", await attrOf(driver, thirdToc, "data-anchor") === bodyIds[2]);
    check("教程页列出本节练习", (await findAll(driver, `.tutorial-problems [data-problem-id="hello-again"]`)).length === 1);
    await click(driver, await waitFor(() => find(driver, "button.mark-read:not([disabled])"), 10_000, "标记已读按钮不可用"));
    await waitFor(() => find(driver, '[data-route="tutorial"] [data-read="true"]'), 15_000, "标记已读未生效");
    check("标记为已读", true);
    await click(driver, await find(driver, ".tutorial-toolbar a[href='#/']"));
    const readLesson = await waitFor(
      () => find(driver, `${PATH} [data-lesson-id="variables-output"][data-tutorial-read="true"]`),
      15_000,
      "返回后小单元未显示已读",
    );
    check("小单元：教程已读、练习未完成 → 进行中", (await attrOf(driver, readLesson, "data-lesson-status")) === "IN_PROGRESS");

    // 15. 测验（QUIZ-001～011）：路径页测验链接可点 → 提交前页面没有任何答案 / 解析、提交按钮禁用 →
    //     全选正确项提交 → 满分通过、逐题解析可见、历史 1 条 → 再测一次回到作答态 → 返回路径看到 PASSED。
    //     正确答案从内容包读（本机脚本允许读 content/；前端产物里没有）。
    const quizPage = `[data-route="quiz"][data-quiz-id="${QUIZ}"]`;
    const quizJson = JSON.parse(await readFile(path.join(repoRoot, "content", "quizzes", QUIZ, "quiz.json"), "utf8"));
    await click(driver, await waitFor(() => find(driver, `${PATH} .quiz-node a[href='#/quizzes/${QUIZ}']`), 10_000, "未找到测验链接"));
    await waitFor(() => find(driver, `${quizPage}[data-quiz-state="answering"]`), 30_000, "测验页未进入作答态");
    const questionCount = (await findAll(driver, `${quizPage} fieldset[data-question-id]`)).length;
    check(
      "测验页：题目数正确、提交前无答案与解析、提交按钮禁用、无历史",
      questionCount === quizJson.questions.length &&
        (await findAll(driver, `${quizPage} [data-correct]`)).length === 0 &&
        (await findAll(driver, `${quizPage} .outcome-explanation`)).length === 0 &&
        (await find(driver, `${quizPage} button[data-quiz-submit][disabled]`)) !== null &&
        (await attrOf(driver, await find(driver, quizPage), "data-quiz-history-count")) === "0",
      `${questionCount} 题`,
    );
    for (const question of quizJson.questions) {
      for (const optionId of question.correct) {
        await click(
          driver,
          await find(driver, `${quizPage} fieldset[data-question-id="${question.questionId}"] input[data-option-id="${optionId}"]`),
        );
      }
    }
    const answeredText = await textOf(driver, await find(driver, `${quizPage} [data-answered-count]`));
    check(
      "全选正确项后已答数等于题数且提交可用",
      answeredText.includes(`${quizJson.questions.length} / ${quizJson.questions.length}`) &&
        (await find(driver, `${quizPage} button[data-quiz-submit]:not([disabled])`)) !== null,
      answeredText,
    );
    await click(driver, await find(driver, `${quizPage} button[data-quiz-submit]`));
    await waitFor(() => find(driver, `${quizPage}[data-quiz-state="result"][data-quiz-passed="true"]`), 30_000, "提交后未进入通过的结果态");
    const quizScore = await attrOf(driver, await find(driver, quizPage), "data-quiz-score");
    const quizTotal = await attrOf(driver, await find(driver, quizPage), "data-quiz-total");
    const correctCount = (await findAll(driver, `${quizPage} [data-correct="true"]`)).length;
    const explanationCount = (await findAll(driver, `${quizPage} .outcome-explanation`)).length;
    check(
      "提交满分通过：逐题正确、解析可见、历史 1 条",
      quizScore === String(quizJson.totalScore) &&
        quizTotal === String(quizJson.totalScore) &&
        correctCount === quizJson.questions.length &&
        explanationCount === quizJson.questions.length &&
        (await attrOf(driver, await find(driver, quizPage), "data-quiz-history-count")) === "1",
      `${quizScore}/${quizTotal} · ${correctCount} 题正确 · ${explanationCount} 条解析`,
    );
    await click(driver, await find(driver, `${quizPage} button[data-quiz-retake]`));
    await waitFor(() => find(driver, `${quizPage}[data-quiz-state="answering"]`), 10_000, "再测一次未回到作答态");
    check(
      "再测一次回到作答态：无选中项、历史仍 1 条",
      (await findAll(driver, `${quizPage} input:checked`)).length === 0 &&
        (await attrOf(driver, await find(driver, quizPage), "data-quiz-history-count")) === "1",
    );
    await click(driver, await find(driver, `${quizPage} .quiz-toolbar a[href='#/']`));
    await waitFor(() => find(driver, `${PATH} [data-quiz-id="${QUIZ}"][data-quiz-status="PASSED"]`), 15_000, "返回路径后测验未标为已通过");
    check("返回学习路径：测验已通过（LRN-013）", true);

    // 16. 用户切换（USR-005）：头部用户名打开菜单 → 对话框列出 1 个档案（当前）→ 新建第二个档案并切换 →
    //     顶栏显示新用户名、路径为空 → 切回原档案进度恢复（会话轮换后页面随 sessionId 重载）。
    // 菜单项的 `data-menu-id` 形如 `<uuid>-switch`（rc-menu 用「-」连接 key）；浮层根带 `classNames.root="user-menu"`。
    const openSwitchDialog = async () => {
      await click(driver, await waitFor(() => find(driver, ".workspace-header button[data-user-name]"), 10_000, "未找到用户菜单按钮"));
      await click(
        driver,
        await waitFor(() => find(driver, ".user-menu [role='menuitem'][data-menu-id$='-switch']"), 10_000, "用户菜单未出现「切换用户」"),
      );
      return waitForStill(driver, "[data-switch-user]", 10_000, "切换对话框未出现");
    };
    const displayName = async () => {
      const element = await find(driver, ".workspace-header .display-name");
      return element ? textOf(driver, element) : "";
    };
    await openSwitchDialog();
    const listedUsers = await findAll(driver, "[data-switch-user] li.user-item[data-user-id]");
    const originalUserId = listedUsers[0] ? await attrOf(driver, listedUsers[0], "data-user-id") : "";
    check(
      "切换对话框列出唯一档案并标为当前",
      listedUsers.length === 1 && (await attrOf(driver, listedUsers[0], "data-current")) === "true",
    );
    await sendKeys(driver, await find(driver, "[data-switch-user] #display-name"), "第二档案");
    await click(driver, await find(driver, "[data-switch-user] button[type=submit]"));
    await waitFor(async () => (await displayName()) === "第二档案" || null, 15_000, "切换到新档案后顶栏未显示新用户名");
    await waitFor(() => find(driver, `${PATH} [data-quiz-id="${QUIZ}"]`), 15_000, "切换后学习路径未重载");
    check(
      "新建档案并切换：顶栏显示新用户名、进度为空",
      (await displayName()) === "第二档案" &&
        (await findAll(driver, `${PATH} [data-lesson-status="NOT_STARTED"]`)).length === 24 &&
        (await find(driver, `${PATH} [data-problem-id="${PROBLEM}"][data-completed="true"]`)) === null &&
        (await attrOf(driver, await find(driver, `${PATH} [data-quiz-id="${QUIZ}"]`), "data-quiz-status")) === "NOT_PASSED",
    );
    await openSwitchDialog();
    await waitFor(
      () => find(driver, `[data-switch-user] li.user-item[data-user-id="${originalUserId}"] button[data-switch-to]:not([disabled])`),
      10_000,
      "切换对话框未列出原档案",
    );
    check("切换对话框列出 2 个档案", (await findAll(driver, "[data-switch-user] li.user-item[data-user-id]")).length === 2);
    await click(driver, await find(driver, `[data-switch-user] button[data-switch-to="${originalUserId}"]`));
    await waitFor(async () => (await displayName()) === "冒烟测试" || null, 15_000, "切回原档案后顶栏未显示原用户名");
    await waitFor(() => find(driver, `${PATH} [data-problem-id="${PROBLEM}"][data-completed="true"]`), 15_000, "切回原档案后进度未恢复");
    check(
      "切回原档案：练习已完成、测验已通过",
      (await attrOf(driver, await find(driver, `${PATH} [data-quiz-id="${QUIZ}"]`), "data-quiz-status")) === "PASSED" &&
        (await find(driver, `${PATH} [data-lesson-id="variables-output"][data-tutorial-read="true"]`)) !== null,
    );

    // 16b. 重命名 / 删除档案（USR-006）：对话框里对非当前档案行内改名 → 列表按返回值更新、顶栏不变 →
    //      删除非当前档案：第一次确认「取消」不改 → 两次确认后列表回到 1 个档案，当前用户与会话不变。
    await openSwitchDialog();
    const otherItem = await waitFor(() => find(driver, "[data-switch-user] li.user-item[data-current='false']"), 10_000, "未找到非当前档案");
    const otherUserId = await attrOf(driver, otherItem, "data-user-id");
    const otherRenameForm = `[data-switch-user] form[data-rename-form="${otherUserId}"]`;
    await click(driver, await find(driver, `[data-switch-user] button[data-rename-user="${otherUserId}"]`));
    const renameInput = await waitFor(() => find(driver, `${otherRenameForm} input`), 10_000, "重命名表单未出现");
    await click(driver, renameInput);
    await pressKeys(driver, [[KEY_CTRL, "a"]]);
    await sendKeys(driver, renameInput, "改名档案");
    await click(driver, await find(driver, `${otherRenameForm} button[data-rename-submit]`));
    await waitFor(async () => {
      const item = await find(driver, `[data-switch-user] li.user-item[data-user-id="${otherUserId}"] .user-name`);
      return item && (await textOf(driver, item)) === "改名档案" ? item : null;
    }, 10_000, "重命名后列表未显示新名字");
    await waitFor(async () => (await findAll(driver, "[data-switch-user] form[data-rename-form]")).length === 0 || null, 10_000, "重命名后表单未收起");
    check("重命名非当前档案：列表显示新名字、顶栏不变", (await displayName()) === "冒烟测试");
    const otherDelete = `[data-switch-user] button[data-delete-user="${otherUserId}"]`;
    await click(driver, await find(driver, otherDelete));
    await waitForStill(driver, ".ant-modal.confirm-delete-user-step-1", 10_000, "删除档案第一次确认未出现");
    await click(driver, await find(driver, ".ant-modal.confirm-delete-user-step-1 .ant-btn:not(.ant-btn-primary)"));
    await waitFor(async () => (await findAll(driver, ".ant-modal.confirm-delete-user-step-1")).length === 0, 10_000, "取消后删除确认未关闭");
    check("删除档案：第一次确认取消后列表不变", (await findAll(driver, "[data-switch-user] li.user-item[data-user-id]")).length === 2);
    await click(driver, await find(driver, otherDelete));
    await waitForStill(driver, ".ant-modal.confirm-delete-user-step-1", 10_000, "删除档案第一次确认未出现");
    await click(driver, await find(driver, ".ant-modal.confirm-delete-user-step-1 .ant-btn-primary"));
    await waitForStill(driver, ".ant-modal.confirm-delete-user-step-2", 10_000, "删除档案第二次确认未出现");
    await click(driver, await find(driver, ".ant-modal.confirm-delete-user-step-2 .ant-btn-primary"));
    await waitFor(
      async () => ((await findAll(driver, "[data-switch-user] li.user-item[data-user-id]")).length === 1 ? otherItem : null),
      10_000,
      "删除后列表未回到 1 个档案",
    );
    check(
      "删除档案：两次确认后列表回到 1 个、顶栏不变",
      (await find(driver, `[data-switch-user] li.user-item[data-user-id="${otherUserId}"]`)) === null && (await displayName()) === "冒烟测试",
    );
    // 关掉对话框再进设置页（遮罩会拦截顶栏点击）。
    await click(driver, await waitFor(() => find(driver, ".ant-modal-close"), 10_000, "未找到对话框关闭按钮"));
    await waitFor(async () => ((await findAll(driver, "[data-switch-user]")).length === 0 ? true : null), 10_000, "切换对话框未关闭");

    // 17. 设置页（EDT-003、INS-003、INS-006）：只读信息来自 BootContext；许可区可用或提示不可用；
    //     工具链区显示校验记录，手动重新校验经「校验中」回到就绪；字号改 20 后，经学习路径进题，编辑器字号随之变化。
    await click(driver, await waitFor(() => find(driver, ".workspace-header a[href='#/settings']"), 10_000, "未找到顶栏设置链接"));
    const fontInput = await waitFor(() => find(driver, '[data-route="settings"] #font-size'), 15_000, "设置页未出现");
    // 工具链区也用 .settings-info，这里只要「关于」区的（当前用户 / 数据目录）。
    const infoText = await textOf(driver, await find(driver, '[data-settings-section="about"] .settings-info'));
    check("设置页只读信息显示当前用户与数据目录", infoText.includes("冒烟测试") && infoText.includes(dataDir), infoText);
    const clearUser = await find(driver, '[data-settings-section="clear"] [data-clear-user]');
    check("清空进度区显示当前用户", clearUser !== null && (await textOf(driver, clearUser)) === "冒烟测试");
    await click(driver, await waitFor(() => find(driver, '[data-settings-section="notices"] button[data-notices-load]'), 10_000, "未找到许可区按钮"));
    await waitFor(
      () => find(driver, "[data-settings-section='notices'] pre.notices[data-notices-text], [data-settings-section='notices'] [data-notices-unavailable]"),
      15_000,
      "许可清单既未显示也未提示不可用",
    );
    const noticeBlocks = await findAll(driver, "[data-settings-section='notices'] pre.notices[data-notices-text]");
    const noticeUnavailable = (await findAll(driver, "[data-settings-section='notices'] [data-notices-unavailable]")).length;
    check(
      "第三方许可：清单可用或明确提示不可用（INS-006）",
      noticeBlocks.length + noticeUnavailable === 1,
      noticeBlocks.length === 1 ? `${(await textOf(driver, noticeBlocks[0])).length} 字符` : "未随构建提供",
    );
    // 结构化清单（INS-006）：工具链 / Rust / npm / WebView2 四组编译期内嵌自入库清单，与 licenses.txt 全文是否可用无关；
    // 计数随依赖变化，只断言四组都有条目并把计数写进详情。
    const noticeCounts = {};
    for (const node of await findAll(driver, "[data-settings-section='notices'] [data-notices-group]")) {
      noticeCounts[await attrOf(driver, node, "data-notices-group")] = Number(await attrOf(driver, node, "data-notice-count"));
    }
    check(
      "第三方许可：工具链 / Rust / npm / WebView2 四组结构化清单都有条目（INS-006）",
      Object.keys(noticeCounts).length === 4 && ["toolchain", "rust", "npm", "webview2"].every((key) => noticeCounts[key] > 0),
      JSON.stringify(noticeCounts),
    );
    // 许可全文（INS-006、阶段 2b）：点某条的「查看全文」才经 get_license_text 取编译期内嵌的文本；
    // gcc 是多文件拼接（代表文件名 COPYING.RUNTIME），全文长度足以证明不是占位；再点一次收起。
    const gccTextButton = await waitFor(
      () => find(driver, "[data-settings-section='notices'] button[data-license-text='mingw-w64-ucrt-x86_64-gcc'][data-license-group='toolchain']"),
      10_000,
      "未找到 gcc 的「查看全文」按钮",
    );
    await click(driver, gccTextButton);
    const gccTextBody = await waitFor(
      () => find(driver, "[data-settings-section='notices'] pre.license-text[data-license-text-body][data-text-id]"),
      15_000,
      "点击「查看全文」后未出现许可全文",
    );
    const gccText = await textOf(driver, gccTextBody);
    check(
      "第三方许可：按需查看 gcc 许可全文（多文件拼接、可收起）",
      (await attrOf(driver, gccTextBody, "data-file-name")) === "COPYING.RUNTIME" && gccText.includes("===== COPYING3 =====") && gccText.length > 20_000,
      `${(await attrOf(driver, gccTextBody, "data-text-id"))} · ${gccText.length} 字符`,
    );
    await click(driver, gccTextButton);
    await waitFor(async () => ((await findAll(driver, "[data-settings-section='notices'] pre.license-text[data-license-text-body]")).length === 0 ? true : null), 10_000, "再次点击后许可全文未收起");
    // 工具链区（INS-003）：启动期 (b) 级校验通过后带校验记录（时间 / 文件数）；手动重新校验经
    // Checking（按钮禁用、进度条）后仍以就绪收场。
    const toolchainSection = await waitFor(() => find(driver, '[data-settings-section="toolchain"]'), 10_000, "未找到工具链区");
    const verifiedRecord = await find(driver, '[data-settings-section="toolchain"] [data-toolchain-verified]');
    check(
      "工具链区显示就绪与校验记录（INS-003）",
      (await attrOf(driver, toolchainSection, "data-toolchain-state")) === "ready" && verifiedRecord !== null,
      verifiedRecord ? `${await attrOf(driver, verifiedRecord, "data-file-count")} 个文件 · ${await textOf(driver, verifiedRecord)}` : "无校验记录",
    );
    await click(driver, await waitFor(() => find(driver, '[data-settings-section="toolchain"] button[data-toolchain-verify]'), 10_000, "未找到重新校验按钮"));
    const verifyStart = Date.now();
    await waitFor(
      () => find(driver, '[data-settings-section="toolchain"][data-toolchain-state="checking"]'),
      15_000,
      "重新校验未进入校验中",
    );
    const verifyingState = (await findAll(driver, '[data-settings-section="toolchain"] [data-toolchain-progress]')).length > 0;
    await waitFor(async () => ((await attrOf(driver, toolchainSection, "data-toolchain-state")) === "ready" ? true : null), 60_000, "重新校验未在 60 s 内回到就绪");
    check("手动重新校验：进度可见且回到就绪（INS-003）", verifyingState, `${Date.now() - verifyStart} ms`);
    await click(driver, fontInput);
    await pressKeys(driver, [[KEY_CTRL, "a"]]);
    await sendKeys(driver, fontInput, "20");
    await sendKeys(driver, fontInput, KEY_ENTER);
    await waitFor(async () => (await propOf(driver, fontInput, "value")) === "20", 5_000, "字号输入未显示 20");
    await click(driver, await waitFor(() => find(driver, ".workspace-header a[href='#/']"), 10_000, "未找到顶栏学习路径链接"));
    await click(driver, await waitFor(() => find(driver, `${PATH} [data-problem-id="${PROBLEM}"]`), 15_000, "学习路径页未出现练习链接"));
    const fontEditor = await waitFor(() => find(driver, ".cm-content"), 15_000, "经学习路径进题时编辑器未挂载");
    const editorFont = String(await driver.executeScript("return getComputedStyle(document.querySelector('.cm-editor')).fontSize;", []));
    check("字号设置作用于编辑器", editorFont === "20px", editorFont);

    // 18. 关闭握手（TBD-22）：向主窗口投递 WM_CLOSE，前端刷完保存队列后确认关闭，进程应自行退出且日志标记 clean。
    await sendKeys(driver, fontEditor, "\n// before-close");
    const closeScript = path.join(targetDir, "smoke-close.ps1");
    // 不用 P/Invoke FindWindow：PowerShell 调用 .NET 方法时会把 `$null` 字符串参数转成空串，
    // 类名匹配空串永远找不到窗口。`Process.CloseMainWindow()` 直接向主窗口投递 WM_CLOSE，等价于点关闭按钮。
    await writeFile(
      closeScript,
      [
        "$p = Get-Process -Name clearner -ErrorAction SilentlyContinue",
        "if ($null -eq $p) { exit 2 }",
        "$h = $p.MainWindowHandle",
        "if ($h -eq [IntPtr]::Zero) { exit 2 }",
        "if (-not $p.CloseMainWindow()) { exit 3 }",
        "exit 0",
      ].join("\n"),
    );
    const postClose = () => runCommand("powershell.exe", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", closeScript]);
    const postCode = await postClose();
    check("已向主窗口发送关闭请求", postCode === 0, `WM_CLOSE post exit=${postCode}`);
    const exited = await waitExit(20_000);
    check("应用自行退出", exited, exited ? "" : "20 s 内未退出");
    if (exited) {
      await sleep(300); // 等日志刷盘
      const logText = await readLogText();
      check(
        "关闭握手：前端确认后干净退出",
        logText.includes("前端确认关闭") && logText.includes("关闭完成，退出") && logText.includes("clean=true"),
      );
      check("关闭前修改已落盘", (await readFile(mainC, "utf8")).includes("// before-close"));
      driver = null; // 进程已退出，会话随之结束，不再 deleteSession
    }

    // 19. 重启恢复（DAT-002；架构 §19(b)「自动保存 → 原子替换 → 重启后内容一致」）：
    //     同一数据目录再次拉起，应跳过建档直接进学习路径（hash 路由从根开始），已完成 / 已读 / 字号都持久化；
    //     进题后编辑器内容与关闭前一致，结果面板显示上次提交的摘要（JDG-011，逐用例详情已随会话消失）。
    const restartStart = Date.now();
    driver = await WebDriver.newSession(SESSION);
    await waitFor(() => find(driver, PATH), 30_000, "重启后学习路径页未出现");
    const restartMs = Date.now() - restartStart;
    check("重启直接进入学习路径（无需建档）", (await find(driver, "#display-name")) === null, `${restartMs} ms`);
    await waitFor(async () => (await displayName()) === "冒烟测试" || null, 15_000, "重启后顶栏未显示当前用户");
    check("重启后当前用户正确", (await displayName()) === "冒烟测试");
    await waitFor(() => find(driver, `${PATH} [data-lesson-id="variables-output"][data-tutorial-read="true"]`), 15_000, "重启后阅读进度未持久化");
    check("重启后阅读进度持久化（教程已读）", true);
    const restartedProblem = await find(driver, `${PATH} [data-problem-id="${PROBLEM}"]`);
    check("重启后练习仍标记已完成", restartedProblem !== null && (await attrOf(driver, restartedProblem, "data-completed")) === "true");
    await click(driver, await waitFor(() => find(driver, ".workspace-header a[href='#/settings']"), 10_000, "未找到顶栏设置链接"));
    const restartedFontInput = await waitFor(() => find(driver, '[data-route="settings"] #font-size'), 15_000, "重启后设置页未出现");
    await waitFor(async () => (await propOf(driver, restartedFontInput, "value")) === "20", 10_000, "重启后字号未恢复为 20");
    check("重启后字号设置持久化", true);
    await click(driver, await waitFor(() => find(driver, ".workspace-header a[href='#/']"), 10_000, "未找到顶栏学习路径链接"));
    await click(driver, await waitFor(() => find(driver, `${PATH} [data-problem-id="${PROBLEM}"]`), 15_000, "重启后学习路径页未出现练习链接"));
    const restartedEditor = await waitFor(() => find(driver, ".cm-content"), 30_000, "重启后编辑器未挂载");
    const restartedText = await textOf(driver, restartedEditor);
    check("重启后内容与关闭前一致", restartedText.includes("scanf") && restartedText.includes("// before-close"));
    check("重启后未见「未正常退出」提示", (await findAll(driver, ".notice")).length === 0);
    // 上次提交（AC）的完整报告已随会话消失，只剩摘要：题面 lastTaskId → get_judge_result。
    const summary = await waitFor(() => find(driver, 'section[data-summary="history"]'), 15_000, "重启后未显示上次提交摘要");
    // 状态挂在摘要区内的 `span.status[data-summary-status]`；没有逐用例表格（table.results）。
    const summaryStatus = await find(driver, 'section[data-summary="history"] [data-summary-status]');
    check(
      "重启后工作区显示上次提交摘要（JDG-011）",
      summaryStatus !== null && (await attrOf(driver, summaryStatus, "data-summary-status")) === "AC" && (await findAll(driver, "table.results")).length === 0,
      await textOf(driver, summary),
    );

    // 20. 清空学习进度（DAT-003/004）：设置页 → 第一次确认「取消」不改数据 → 两次确认后回到路径：
    //     练习未完成、测验未通过、小单元未开始；代码文件与内容保留；会话轮换后旧摘要不再出现。
    const openClearDialog = async () => {
      await click(driver, await waitFor(() => find(driver, ".workspace-header a[href='#/settings']"), 10_000, "未找到顶栏设置链接"));
      await click(driver, await waitFor(() => find(driver, '[data-settings-section="clear"] button[data-clear-start]'), 15_000, "未找到清空进度按钮"));
      return waitForStill(driver, ".ant-modal.confirm-clear-step-1", 10_000, "第一次确认未出现");
    };
    await openClearDialog();
    // antd confirm：取消按钮不是 primary；第一次确认的「继续」与第二次的「确认清空」是 primary。
    await click(driver, await find(driver, ".ant-modal.confirm-clear-step-1 .ant-btn:not(.ant-btn-primary)"));
    await waitFor(async () => (await findAll(driver, ".ant-modal.confirm-clear-step-1")).length === 0, 10_000, "取消后第一次确认未关闭");
    await click(driver, await waitFor(() => find(driver, ".workspace-header a[href='#/']"), 10_000, "未找到顶栏学习路径链接"));
    await waitFor(() => find(driver, `${PATH} [data-problem-id="${PROBLEM}"][data-completed="true"]`), 15_000, "取消清空后进度不应变化");
    check("清空进度：第一次确认取消后进度不变", true);
    await openClearDialog();
    await click(driver, await find(driver, ".ant-modal.confirm-clear-step-1 .ant-btn-primary"));
    await waitForStill(driver, ".ant-modal.confirm-clear-step-2", 10_000, "第二次确认未出现");
    await click(driver, await find(driver, ".ant-modal.confirm-clear-step-2 .ant-btn-primary"));
    await waitFor(() => find(driver, PATH), 15_000, "清空后未回到学习路径");
    await waitFor(() => find(driver, `${PATH} [data-quiz-id="${QUIZ}"]`), 15_000, "清空后学习路径未重载");
    check(
      "两次确认后进度清空：练习未完成、测验未通过、小单元未开始",
      (await find(driver, `${PATH} [data-problem-id="${PROBLEM}"][data-completed="true"]`)) === null &&
        (await attrOf(driver, await find(driver, `${PATH} [data-quiz-id="${QUIZ}"]`), "data-quiz-status")) === "NOT_PASSED" &&
        (await findAll(driver, `${PATH} [data-lesson-status="NOT_STARTED"]`)).length === 24,
    );
    check("清空后代码文件保留", (await readFile(mainC, "utf8")).includes("// before-close"));
    await click(driver, await find(driver, `${PATH} [data-problem-id="${PROBLEM}"]`));
    const clearedEditor = await waitFor(() => find(driver, ".cm-content"), 30_000, "清空后进题编辑器未挂载");
    check(
      "清空后进题：代码内容一致、无历史摘要",
      (await textOf(driver, clearedEditor)).includes("scanf") && (await findAll(driver, 'section[data-summary="history"]')).length === 0,
    );

    // 21. 单实例（INS-007）：运行中再启动一份 exe，第二实例应在进入 setup 前退出：退出码 0、不新增启动日志。
    const secondStart = Date.now();
    const secondCode = await runCommand(appExe, [], { CLEARNER_DATA_DIR: dataDir });
    const secondMs = Date.now() - secondStart;
    const launches = countOf(await readLogText(), "Clearner 启动");
    check(
      "第二实例立即退出且不重复初始化",
      secondCode === 0 && secondMs < 10_000 && launches === 2,
      `exit=${secondCode} · ${secondMs} ms · 启动日志 ${launches} 条（期望 2）`,
    );
    check("主实例仍在运行", await isProcessAlive("clearner.exe"));

    // 22. 重启后的关闭路径同样走握手并干净退出。
    const postAgain = await postClose();
    check("重启后再次发送关闭请求", postAgain === 0, `WM_CLOSE post exit=${postAgain}`);
    const exitedAgain = await waitExit(20_000);
    check("重启后应用自行退出", exitedAgain, exitedAgain ? "" : "20 s 内未退出");
    if (exitedAgain) {
      await sleep(300);
      check("两次关闭均标记 clean", countOf(await readLogText(), "关闭完成，退出 clean=true") === 2);
      driver = null;
    }
  } finally {
    if (driver) {
      await driver.deleteSession().catch(() => undefined);
    }
    // 等子进程真正退出再结束：Windows 上带着未关闭的句柄 process.exit 会触发 libuv 断言。
    await Promise.all([stopChild(tauriDriver), stopChild(vite)]);
  }
}

/** kill 后等待 exit 事件（最多 5 s），避免残留句柄。 */
function stopChild(child) {
  if (!child || child.exitCode !== null) {
    return Promise.resolve();
  }
  return new Promise((resolve) => {
    const timer = setTimeout(() => {
      child.kill();
      resolve();
    }, 5_000);
    child.once("exit", () => {
      clearTimeout(timer);
      resolve();
    });
    child.kill();
  });
}

try {
  await main();
} catch (error) {
  check("冒烟流程异常中断", false, error instanceof Error ? error.message : String(error));
} finally {
  await writeFile(driverLog, driverOutput).catch(() => undefined);
  console.log(`\n${results.length - failures}/${results.length} 项通过；driver 日志：${driverLog}`);
  process.exitCode = failures === 0 ? 0 : 1;
}
