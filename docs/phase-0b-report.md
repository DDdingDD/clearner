# 阶段 0(b) 桌面最小骨架 — 实施报告

> 日期：2026-12-28　范围：SRS 14.1(b) / 架构 §19 的样机 (b)。样机 (a)（判题命令行）见 [`phase-0-report.md`](phase-0-report.md)。
> `judge-core` 与 `judge-windows` **未改动一行**，桌面层只是把 `JudgeService` 接进 `application` 层。

## 1. 范围与产出

Tauri 2 + React 19 + CodeMirror 6 + 单实例插件 + SQLite 迁移的最小骨架：建档 → 题面/编辑器/结果三栏 → 自动保存（原子替换）→ 运行/提交/取消 → 关闭握手（保存队列落盘后退出）→ 重启恢复。
内置一道占位题 `hello-sum`（2 公开 + 2 隐藏用例）；不含学习路径、测验、内容包、设置页、用户切换、安装包。

用户已定的范围：① 包含最小 tauri-driver 冒烟（脚本化、本机手动跑，不进 CI）；② 只做 dev 构建，不出安装包（TBD-08 的实测部分延后到阶段 2）；③ 前端用最小手写 CSS，不引入组件库与路由。

| 产出 | 作用 | 规模 |
|---|---|---|
| `crates/storage` | 唯一写 SQL 的地方：SQLite 打开（WAL / `synchronous=NORMAL` / `foreign_keys` / `busy_timeout=5s`）、迁移 `0001_init.sql`（users / app_settings / problem_progress / pending_cleanup，§12.2）、代码文件「写 tmp → fsync → rename → 事务推进 revision」（§12.3）、崩溃恢复三规则与启动期清扫（§9.2）、`StorageError → OperationError` 映射（不新增错误码） | 914 行 + 465 行测试（14 个） |
| `crates/application` | 用例编排：`bootstrap`（启动期清扫 + 工具链 (a) 级自检）、`UserService`、`CodeService`（每 `(userId, problemId)` 一把临界区，sessionId/generation/revision 校验）、`JudgeManager`（Idle / Active / Cancelling 状态机，全局单任务，取消宽限 5 s，超时合成 `CLEANUP_TIMEOUT` 并登记 `pending_cleanup`）、工具链定位（从 `judge-cli` 移植）、内置题、关闭闸门 | 1 607 行 + 1 008 行测试（19 个，含 1 个真实工具链） |
| `apps/desktop/src-tauri` | 桌面壳 `clearner-desktop`：单实例插件第一个注册、`setup` 里初始化日志与 `application::bootstrap`、10 个 IPC 命令、事件转发、关闭握手（Rust 唯一决策）、启动分段打点 | 509 行 + 200 行 DTO 测试（6 个） |
| `frontend/` | Vite 8 root：网关（`gateways/`）、zustand store（boot / save / judge）、纯逻辑 `AutosaveController`、工作区页 + 建档页、CodeMirror 6 封装、结果面板（公开用例可展开、隐藏用例只有状态）、最小 CSS | 2 887 行（含 507 行 Vitest，17 个） |
| `frontend/scripts/smoke.mjs` | tauri-driver 冒烟：建档 → 键入 → 自动保存 → 运行 WA → 提交 WA → 粘贴正确程序提交 AC → WM_CLOSE 关闭握手 → 重开恢复 → 第二实例退出 → 再关闭，27 项断言 | 487 行 |
| `.github/workflows/ci.yml` | Windows 加 Node 24 与前端检查；Linux 排除桌面 crate，测 `judge-core` + `storage` | — |

验证结果（本机，Windows 11 Pro 26300，Rust 1.94.1 stable，Node 24.12.0）：

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings` 通过（workspace 仍 `unsafe_code = "forbid"`，tauri 宏不触发，风险 R1 未发生）。
- `cargo test --workspace --locked`：151 个测试通过（fetch-toolchain 14、judge-core 69、judge-windows 26、judge-cli 3（含 26 次判题的夹具矩阵）、storage 14、application 19、桌面 DTO 6）。`judge-cli selftest` 26/26。
- `cargo check --workspace --exclude clearner-desktop --locked` 通过（Linux job 的本地预演；真正的 Linux 运行待 CI）。
- 前端：`npm run typecheck`、`npm run test`（17/17）、`npm run build` 通过。
- 发布态：`cargo build --release --locked --features tauri/custom-protocol -p clearner-desktop` 通过（全量 2 min 53 s，增量 44 s），**不起 vite** 直接运行 release exe，冒烟 27/27 —— 证明资产已内嵌、CSP 下能跑。
- 冒烟（dev exe + vite dev）：27/27，连续 3 次。

```powershell
cd frontend; npm ci; npm run desktop:dev        # 端到端开发态（beforeDevCommand 起 vite）
cargo build --locked -p clearner-desktop         # 冒烟前置：产出 target/debug/clearner.exe
cd frontend; npm run smoke                       # 需 cargo install tauri-driver 与同版本 msedgedriver（§5.5）
cargo build --release --locked --features tauri/custom-protocol -p clearner-desktop   # 发布态 exe
```

## 2. 验收标准对照

### SRS 14.1(b) 六个验证点

| 验证点 | 结果 | 证据 |
|---|---|---|
| 本地 IPC 一次往返、CodeMirror 挂载与编辑 | 通过（自动） | 冒烟：`get_boot_context` → 建档 → `.cm-content` 挂载 1.27–1.55 s；键入、粘贴、`Ctrl+End` 都生效；运行/提交经 IPC 往返并收到事件 |
| CodeMirror 在 WebView2 中的中文输入法组合输入（200 字）、括号补全、撤销重做、滚动 | **通过**：括号补全 / 历史 / 查找 / 折叠已开启；组合态守卫有单测；连续 200 字 IME 输入由用户人工验证通过（2026-12-29，微软拼音，TBD-21 已关闭，见 §4） | `CodeEditor.tsx` 手工组合扩展；`autosave.test.ts` 组合态不入队、`compositionend` 重新计时。WebDriver 不能驱动 IME 组合输入，冒烟里用剪贴板粘贴绕开了 `closeBrackets` |
| 单实例插件注册后第二个实例的行为 | 通过（自动） | 运行中再启动一份 exe：**42–65 ms 退出，退出码 0**，日志不新增「Clearner 启动」（第二实例在插件初始化阶段退出，不进 `setup`、不打开数据库）；主实例仍在运行。「聚焦主窗口」为人工目视项 |
| 关闭事件与自动保存队列的协作 | 通过（自动） | `WM_CLOSE` → `close-requested` → 前端 `flushAll` → `confirm_close` → `clean=true` 退出；**关闭前最后一次键入已落盘**；请求关闭到前端确认 2.5–17.5 ms；重开后再关闭同样干净（§5.4） |
| WebView2 三种分发方案的权限/离线/体积矩阵 | **未做**（用户决定只做 dev 构建） | TBD-08 保持开放，约束推导（NFR-PKG-009 → Fixed Version）不变；本机已有 WebView2 159.0.4402.78，dev 态依赖系统运行时 |
| 首屏体积与冷启动初步实测 | 通过 | §5.1、§5.3：重启到编辑器 0.97–1.35 s，首次（含建档）1.27–1.55 s，均远低于 NFR-PERF-002 的 3 s；dist 751 kB（gzip 约 243 kB），release exe 14.5 MB |

### 架构 §19 样机 (b) 通过标准

| 标准 | 结果 | 证据 |
|---|---|---|
| 冷启动 ≤ 3 s（实测） | 通过（热态） | §5.1；开机后首次冷启动为人工项 |
| 单实例生效 | 通过 | 上表 |
| 编辑器可编辑中文（IME 正常） | 通过（人工） | 挂载/编辑/粘贴自动通过；IME 200 字人工通过（2026-12-29，微软拼音，TBD-21 已关闭） |
| 自动保存 → 原子替换 → 重启后内容一致 | 通过 | 冒烟：停手约 800 ms 后 `main.c` 含键入内容；重开同一数据目录直接进工作区，编辑器内容 = 关闭前内容（`scanf` 正确程序 + `// before-close`）；`storage` 测试覆盖 tmp → rename → 事务、无残留 `*.tmp`、三条恢复规则 |
| `tauri-driver` 冒烟跑通 | 通过 | §5.5 |

## 3. 冻结决策

| 项 | 决策 | 依据 |
|---|---|---|
| 桌面 crate 位置 | `apps/desktop/src-tauri/`（`tauri.conf.json`、`capabilities/`、`icons/` 都在此），crate 名 `clearner-desktop`，bin `clearner` | Tauri CLI 的目录发现规则；对架构 §6 的偏差 |
| 版本（全部进 lock） | `tauri 2.13.1`（**不写裸 `"2"`**，crates.io 已有 3.0.0-alpha）、`tauri-build 2.8.1`、`tauri-plugin-single-instance 2.5.5`、`wry 0.58.2` / `tao 0.38.0`、`sqlx 0.8.6`（bundled SQLite，`libsqlite3-sys 0.30.1`）、`tokio 1.55`；npm：`react 19.3.1`、`zustand 5.1.1`、`@tauri-apps/api 2.13.0`、`@codemirror/view 6.44.5`、`typescript ~5.9.3`、`vite 8.4.6`、`vitest 5.1.2`、`@tauri-apps/cli 2.13.1`（与 crate 同 major.minor）、`webdriver 9.32.0`（**精确锁定**：纯协议 API 在 major 间不兼容） | 风险 R2/R4 |
| IPC 形状 | 命令参数**平铺**（Tauri 把 invoke 载荷的每个顶层键映射到一个参数，§8.3 的扁平形状），`start_judge` 用 `#[allow(clippy::too_many_arguments)]`；`judge-core` 类型（`JudgeReport`、`JudgeEvent`、`OperationError`）原样透传不复制；事件名 `judge-event` / `close-requested` / `toolchain-status` | §8.3、§8.4 |
| **revision 契约（If-Match 语义）** | 前端在 `save_code` / `start_judge` 里携带**它看到的** `generation` / `revision`；后端与当前行比较（无行视为 generation=1、revision=0），不一致 → `STALE_GENERATION` / `STALE_REVISION`，一致 → 落盘 `revision + 1` 并在 `CodeRow` 返回；前端用返回值推进本地版本 | 冒烟发现的集成缺陷（§6 第 1 条）；`code.rs`、`types.ts`、SRS §12.3 |
| 关闭方案（TBD-22） | 决定权唯一在 Rust：`CloseRequested` → `prevent_close` → `close-requested{attemptId}` → 前端 `flushAll` → 全部成功 `confirm_close`（关闸 → 取消任务 ≤5 s → 写 clean 标记 → 刷日志 → `app.exit(0)`）/ 任一失败 `cancel_close(reason)`（窗口保留、不关闸）；前端 8 s 未响应 → WARN、按**非 clean** 退出；前端不再接 `onCloseRequested` | §9.2、SRS 5.3 |
| 单实例 | `tauri_plugin_single_instance` 必须是 `Builder` 上**第一个**插件（互斥量在 `initialize_plugins` 获取，早于 `setup`）；第二实例 `cleanup_before_exit(); exit(0)`，不碰数据库；首实例回调里 `unminimize + show + set_focus` | §5、INS-007 |
| SQLite | `journal_mode=WAL`、`synchronous=NORMAL`、`foreign_keys=ON`、`busy_timeout=5s`；表全部 `STRICT`；迁移由 `sqlx::migrate!` 承载，失败**保留原库**并报 `DB_MIGRATION_FAILED` / `DB_CORRUPT`，不删库；全部 `sqlx::query()` + 手写 `FromRow`，不用 `query!` 宏 | §12.2 |
| 数据目录与隔离 | `CLEARNER_DATA_DIR` 覆盖 → 否则 `dirs::data_local_dir()/Clearner`（`%LOCALAPPDATA%\Clearner`）；布局 `<root>\clearner.db`、`users\<userId>\code\<problemId>\main.c`、`tmp\<userId>\judge-<taskId>`、`logs\clearner.log.<date>`；测试与冒烟一律用环境变量隔离 | §12.1 |
| 日志 | `tracing-appender` 按天轮转、保留 7 份；`WorkerGuard` 放进 `AppState` 并在退出前显式 flush（drop 会截断）；debug 构建或设置 `CLEARNER_TRACE` 时同时输出 stderr；启动 / 建档 / 判题受理 / 判题阶段 / 判题完成 / 关闭握手都有带 ID 与耗时的 INFO 行；**不记任何用例内容** | §11.3 |
| 启动度量 | Rust 侧 `main` 入口 `Instant` → 「Clearner 启动」（到 `setup`）→ 「setup 完成」（含迁移与清扫）→ 「boot_context 已返回」；前端 `performance.mark` → `report_startup` 命令回传 `boot-context` 与 `workspace-ready`（相对页面 `timeOrigin`） | NFR-PERF-002 |
| 判题链路 | `start_judge`：`check_session` → 单任务临界区 → `Idle→Active` → 临界区内校验版本并用请求 `source` 保存推进 revision → 用**请求字节**构造 `JudgeRequest`（`memory_limit_bytes = 256 MiB` 由桌面层注入）→ `tauri::async_runtime::spawn`；`lastReport` 仅存内存，不落 `submission_summaries`（阶段 1） | §8.2、JDG-016、SAV-004、ADR-017 |
| 工具链 | `application::toolchain` 从 `judge-cli` 移植 `base_env / plain_path / looks_like_toolchain / build_service`；定位顺序显式 → `CLEARNER_TOOLCHAIN_DIR` → 从 `current_exe()` 向上找 `.toolchain/ucrt64` → 从 cwd 向上；只认绝对路径；(a) 级自检（`bin/gcc.exe` 存在）在 `tokio::spawn` 里做，不阻塞首屏 | INS-003、ADR-017 |
| CodeMirror | 不用 `basicSetup`，手工组合扩展便于按 TBD-21 结论单独关 `closeBrackets`（TBD-21 人工验证后保持开，`IME_SAFE_CLOSE_BRACKETS = true`）；`EditorView.lineWrapping` 是静态属性；compositionstart/end 手工接到 `AutosaveController`；`Ctrl+S` 与失焦立即保存；字号 `Ctrl+=/-` 仅内存（EDT-003 持久化留阶段 1） | §7.3 第 11 条、EDT-001~004 |
| Vite 8 | `minify: "oxc"`（`esbuild` 需另装包）、`chunkSizeWarningLimit: 900`（桌面从本地磁盘加载，0(b) 不做代码分割）、`build.target = chrome105`、`envPrefix` 含 `TAURI_ENV_*`、`watch.ignored` 排除 `src-tauri` | 首屏体积单文件可接受 |
| `beforeDevCommand.cwd` 基准 | **相对 `src-tauri`**（`../../../frontend`），实测 `tauri dev` 日志「Running BeforeDevCommand (`npm run dev`)」后 Vite 在 1420 就绪 | 风险 R5 |
| 冒烟测试钩子 | `button[data-judge=RUN|SUBMIT]`、`.workspace-header .display-name`、`.save-state-*`、`.toolchain-*`、`#display-name`；`CLEARNER_SMOKE_EXE` 指定被测 exe，`CLEARNER_SMOKE_EMBEDDED=1` 跳过 vite | 稳定选择器，不依赖文案 |

## 4. TBD 逐项

### TBD-21 CodeMirror 6 中文输入法 — 已关闭（2026-12-29 人工）

- 已验证（自动）：WebView2 159 上 CodeMirror 6.44.5 挂载、键入、`Ctrl+End`、全选粘贴、历史与查找快捷键；组合态期间 `onChange` 不入保存队列、`compositionend` 重新去抖（Vitest）。
- **人工验证（2026-12-29，用户）**：WebView2 159 + 微软拼音连续输入 200 字中文无丢字 / 错位，快捷键与滚动正常；`closeBrackets` 保持开启（`IME_SAFE_CLOSE_BRACKETS = true`），风险 R8 的第一档回退不需要。WebDriver 无法驱动 IME 组合输入，此项不在自动化里；若后续输入法 / 运行时版本出现组合态丢字，`CodeEditor.tsx` 里 `IME_SAFE_CLOSE_BRACKETS = false` 即关掉括号补全。
- 附带发现：冒烟里逐字键入含括号的 C 代码会被 `closeBrackets` 补全干扰（这是预期行为，不是缺陷），因此 AC 场景改用剪贴板整体替换。CodeMirror 6.44 没有 `dom.cmView`，无法从页面外脚本替换文档，只能走剪贴板或 `view.dispatch`。

### TBD-22 关闭事件与自动保存队列 — 已关闭

- 方案见 §3「关闭方案」。证据：冒烟 `WM_CLOSE` 路径两次（首次、重开后）均 `前端确认关闭` → `关闭完成，退出 clean=true`，关闭前最后一次键入已落盘；请求到确认 2.5–17.5 ms。
- 保存失败中止关闭的路径：前端 `flushAll` 任一失败 → `cancel_close(attemptId, "save-failed")`，提示「已取消关闭」、窗口与内容保留。该路径**没有自动化**（需要制造只读目录），列为人工项（§8）。
- 8 s 超时路径（前端无响应 → 非 clean 退出）同样只有代码与单测层面的保证，未做端到端触发。
- 关闸时机：只在 `confirm_close` 里关闸（随即退出），`cancel_close` 不需要重新放行；`abort_shutdown` 保留给阶段 1 可能的「先关闸再确认」流程，由 `shutdown_gate_rejects_requests_until_aborted` 覆盖。

### TBD-08 WebView2 分发方案 — 保持开放（延后阶段 2）

用户决定 0(b) 只做 dev 构建，因此「三种分发方案在标准账户下安装」的权限/离线/体积矩阵没有做。约束推导不变：完全离线 + 免管理员 + 安装不联网 → 只能 Fixed Version 运行时（+100–250 MB），见 NFR-PKG-009。0(b) 新增的事实：本机 WebView2 159.0.4402.78 上 Tauri 2.13.1 / wry 0.58 可正常运行，CSP（`default-src 'self'; connect-src ipc: http://ipc.localhost; style-src 'self' 'unsafe-inline'`）下 CodeMirror 的运行时注入样式与 IPC 都不受阻；`devCsp` 额外放行 `ws://localhost:1420` 供 HMR。

## 5. 实测数据

### 5.1 启动（NFR-PERF-002；单位 ms；均为热态：系统缓存已热、当天非首次运行）

| 段 | dev exe + vite（debug） | release exe（内嵌资产） | 说明 |
|---|---:|---:|---|
| 进程入口 → `setup` 开始（Tauri 运行时与插件初始化） | 508–651 | 534–601 | 「Clearner 启动」打点 |
| → `setup` 完成（打开 DB + 迁移 + 清扫） | 605–726 | 541（重启）/ 693（首次，含迁移） | 「setup 完成」 |
| → 首个 IPC `get_boot_context` 返回 | 1139–1222 | 876–920 | 「boot_context 已返回」 |
| 页面 `timeOrigin` → 前端 `boot-context` 打点 | 621–754 | 365–380 | dev 走 Vite 模块加载，release 走内嵌单文件 |
| → 前端 `workspace-ready`（`load_code` 完成 + CM 挂载） | 811–1000（首次，含建档） | 449（重启）/ 573（首次） | |
| **WebDriver 新建会话 → `.cm-content` 出现** | 1407–1545（首次）/ 1122–1349（重启） | 1274–1326（首次）/ 965–1063（重启） | 端到端，含 driver 启动进程的开销 |

结论：重启到编辑器可交互约 1.0–1.4 s，首次（建档）约 1.3–1.6 s，均低于 3 s。开机后首次冷启动未测（人工项）。

### 5.2 判题端到端（NFR-PERF-003；点击按钮 → 状态文本出现；dev 与 release 合并取范围）

| 场景 | 端到端 ms | `JudgeReport.durationMs` | 说明 |
|---|---:|---:|---|
| 运行（模板未实现 A+B）→ WA | 382–399 | 273–292 | 2 个公开用例 |
| 提交（同一模板）→ WA | 380–398 | 244–271 | 首个失败即停 |
| 提交（正确程序）→ AC | 542–574 | 333–395 | 4 个用例全跑 |

含判题前保存（临界区内校验 + 原子写）与一次 IPC 往返；编译约 170–200 ms（阶段 0(a) 的热编译数据）。结果面板：运行 2 行、提交 4 行且仅 2 个公开用例可展开。

### 5.3 体积

| 项 | 原始 | gzip |
|---|---:|---:|
| `dist/assets/index-*.js`（React + zustand + CodeMirror + 应用） | 746.89 kB | 241.06 kB |
| `dist/assets/index-*.css` | 3.98 kB | 1.37 kB |
| `dist/index.html` | 0.39 kB | 0.27 kB |
| `dist` 合计 | 751 259 B | — |
| `clearner.exe`（release，`tauri/custom-protocol`，含内嵌资产与图标） | 14.52 MB | — |
| `clearner.exe`（debug，不内嵌资产） | 21.44 MB | — |

WebView2 运行时与 GCC 工具链（171 MB，见 (a) 报告）不计入 exe。

### 5.4 关闭握手与单实例

| 事件 | 耗时 |
|---|---:|
| `WM_CLOSE` → 前端 `confirm_close`（含最后一次保存的原子写） | 2.5–17.5 ms |
| `confirm_close` → 写 clean 标记 → 退出 | < 1 ms |
| 第二实例启动 → 退出（退出码 0，无日志） | 42–65 ms |

### 5.5 冒烟清单（`frontend/scripts/smoke.mjs`，27 项）

tauri-driver 2.2.0 + msedgedriver 159.0.4402.78（= 本机 WebView2 运行时）+ `webdriver` 9.32.0 纯协议客户端；Windows PowerShell 投递 `WM_CLOSE`。

| # | 断言 | dev | release |
|---|---|---|---|
| 1–3 | 窗口创建（会话）、标题 `Clearner`、首次进入建档页 | ✓ | ✓ |
| 4–6 | 编辑器挂载、题面「A + B 问题」、工具链就绪徽标 | ✓ | ✓ |
| 7–8 | 键入生效；约 800 ms 后徽标「已保存」且磁盘 `main.c` 含键入内容 | ✓ | ✓ |
| 9–10 | 运行 → 「答案错误」且 2 行公开用例 | ✓ | ✓ |
| 11 | 提交 → 「答案错误 · 提交」 | ✓ | ✓ |
| 12–14 | 剪贴板粘贴正确程序 → 提交「已通过」；4 行、2 个可展开 | ✓ | ✓ |
| 15–18 | `WM_CLOSE` 发送成功、应用自行退出、日志含「前端确认关闭」+「关闭完成，退出 clean=true」、关闭前修改已落盘 | ✓ | ✓ |
| 19–23 | 重开直接进工作区（无建档页）、当前用户「冒烟测试」、内容一致、无「未正常退出」提示 | ✓ | ✓ |
| 24–25 | 第二实例退出码 0、耗时 < 10 s、启动日志仍 2 条；主实例仍在运行 | ✓ | ✓ |
| 26–27 | 再次 `WM_CLOSE` → 自行退出；两次关闭均 `clean=true` | ✓ | ✓ |

运行记录：dev exe 最终脚本 27/27 × 3；release exe 27/27（一次 26/27 是因为 exe 内嵌的是旧 dist——前端改动后必须先 `npm run build` 再重建 release，见 §6 第 9 条）。另有一次在 release 全量编译并行期间运行的冒烟出现 1 项失败，当时输出被截断未能定位；空闲状态下未再复现。

## 6. 实现要点（阶段 0(b) 踩到的坑）

1. **revision 契约两端各自「正确」却集成失败**：最初前端单测假设「传当前 revision、后端返回 +1」，后端单测假设「传要写入的 revision」，两边都绿，冒烟里自动保存却一直 `STALE_REVISION`。改为 If-Match 语义（传看到的版本、后端校验并推进）后，契约在 `code.rs`、`types.ts` 和测试里只有一种解释。教训：跨边界契约必须有一个端到端用例。
2. **PowerShell 调 .NET 方法时 `$null` 字符串参数会变成空串**：`FindWindow($null, "Clearner")` 永远找不到窗口（类名匹配 `""`），要用 `[NullString]::Value`；冒烟改用 `Process.CloseMainWindow()` 直接投递 `WM_CLOSE`，不再 P/Invoke。
3. **tauri-driver 对失败的查找返回 HTTP 200 + 错误体**，`webdriver` 9 客户端不会 reject，必须自己识别 `{ error: "no such element" }`。
4. **`webdriver` 9 是纯 W3C 协议客户端**：没有 `$`/`waitUntil`/`keys`/`Key`，要自己封装 `findElement`/`performActions`/`getElementText`，元素引用形如 `{ "element-6066-…": "<id>" }`，键码用 W3C 的 PUA 字符（Ctrl 是 U+E009、End 是 U+E010，源码里写成反斜杠 u 转义）；`elementSendKeys` 只接受字符串。用 Write 工具直接写这类转义会被 JSON 解码成字面字符，要用 `String.fromCharCode(92)` 生成反斜杠。
5. **Vite `host:false` 在 Windows 上可能只监听 `::1`**：端口探针要连 `localhost` 并开 `autoSelectFamily`，用 `127.0.0.1` 会一直失败。
6. **Node 带着未关闭的子进程句柄 `process.exit()` 会触发 libuv 断言**：先 `kill` 并等 `exit` 事件，再用 `process.exitCode`。
7. **CodeMirror 6.44 没有 `dom.cmView`**，页面外脚本无法替换文档；测试里用 `Set-Clipboard` + Ctrl+A/Ctrl+V。
8. **React 19 StrictMode 在 dev 下双调 effect**，`get_boot_context`/`report_startup` 各打点两次（日志里成对出现）；只是 dev 噪音，未处理。
9. **release exe 内嵌的是构建当时的 `frontend/dist`**：改前端后必须 `npm run build` 再 `cargo build --release --features tauri/custom-protocol`，否则冒烟在旧资产上失败（冒烟用 `data-*` 钩子，旧资产没有新钩子）。
10. **`WorkerGuard` 必须活下去**：放进 `AppState`，退出前 `flush_logs()`，否则最后几行日志被截断。
11. **`beforeDevCommand.cwd` 相对 `src-tauri`**，不是 CLI 工作目录。
12. **Vite 8 的 `minify: "esbuild"` 需要单独安装 esbuild**，用内置的 `"oxc"`。

## 7. 与计划的偏差

| 计划 | 实际 | 原因 |
|---|---|---|
| `apps/desktop/` 下放 `tauri.conf.json` | `apps/desktop/src-tauri/` | Tauri CLI 目录发现规则（已在计划中标注为 §6 偏差） |
| `webdriver` 不锁版本 | 精确锁定 `9.32.0` | 纯协议 API 在 major 间不兼容 |
| 冒烟断言「窗口出现 → 建档 → `.cm-content`」 | 扩展到判题 AC/WA、关闭握手、重启恢复、单实例、release exe | 这几项是 §19(b) 的通过标准，脚本化成本低于人工 |
| CI Windows 只跑 `typecheck` + `test` | 加 `npm run build` | 顺带验证生产构建，约 1 s |
| CI Linux：`check --workspace` + `test -p judge-core -p storage` | `check --workspace --exclude clearner-desktop` + `test -p judge-core -p storage` + 两者 clippy | Linux 不构建桌面壳（§18.2） |
| 桌面 `Cargo.toml` 声明 `custom-protocol` feature | 直接用 `--features tauri/custom-protocol` | Tauri 2 的 `tauri-build` 以 `tauri` crate 的该 feature 决定是否嵌入资产，应用 crate 不必再声明 |
| `start_judge` 返回 `{ taskId, mode, code }` | 一致；`code.revision` 是推进后的版本，前端据此 `adopt` | — |
| 计划的 `basicSetup` | 手工组合扩展 | 便于按 TBD-21 单独关 `closeBrackets` |
| 关闭方案第 5 步「`cancel_close` 清 `shutting_down`」 | 关闸只在 `confirm_close` 里发生，`cancel_close` 无需清 | 同一时刻只有一个 attempt，`take_close` 保证幂等 |
| 风险 R8 第一档「关 `closeBrackets`」 | 保持开启（`IME_SAFE_CLOSE_BRACKETS = true`） | 自冒烟未发现组合态问题；2026-12-29 人工 IME 200 字验证通过 |
| 日志只记启动分段 | 增加「判题任务已受理 / 判题阶段（debug）/ 判题完成（status、durationMs）」 | 人工项「日志含任务 ID / 阶段 / 耗时」需要 |

## 8. 遗留与人工项

| 项 | 说明 | 何时 |
|---|---|---|
| 单实例聚焦主窗口 | 已验证第二实例 42–65 ms 退出且不写日志；「主窗口被拉到前台」需目视 | 本机人工 |
| 保存失败中止关闭 | 把 `users\<id>\code` 设只读 → 关窗应被中止并显示「已取消关闭」 | 本机人工 |
| 8 s 关闭超时 | 前端无响应（如 DevTools 断点）→ 非 clean 退出 → 下次启动提示「上次未正常退出」 | 本机人工 |
| 保存瞬间 kill 进程 | 原子写与三规则由 `storage` 测试覆盖；真实 kill 后重启内容一致需人工 | 本机人工 |
| 开机后首次冷启动 ×5 | §5.1 只有热态数据 | 本机人工 |
| 超限路径（>64 KiB 判题、>2 MiB 保存） | 后端由单测覆盖（`SOURCE_JUDGE_LIMIT` / `SOURCE_TOO_LARGE`）；界面上编辑器内容保留需人工 | 本机人工 |
| TBD-08 WebView2 分发矩阵、标准账户、干净 VM | 需要安装包 | 阶段 2 |
| CI 首次运行 | Windows runner 编译 tauri 的耗时；Linux 的 bundled SQLite 编译；`windows-latest` 的 WebView2 版本 | 推送后 |
| `lastReport` 仅内存、`submission_summaries` 落库、字号持久化、用户切换、`reset_code` | 0(b) 范围外 | 阶段 1 |
| 冒烟依赖 `cargo install tauri-driver` 与同版本 msedgedriver | 版本不匹配时 tauri-driver 起不来；msedgedriver 放 `target/msedgedriver/`（不入库），版本随 WebView2 升级而变 | 持续 |

## 9. 下一步

阶段 1：六题学习与测验垂直切片 —— `crates/content` 替换内置题、学习路径与进度派生、`quiz-core`、用户切换、`submission_summaries` 落库、`tools/content-lint` 最小版、Playwright + MockGateway E2E（冒烟脚本保留为桌面层的手动回归）。
