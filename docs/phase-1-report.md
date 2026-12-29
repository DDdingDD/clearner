# 阶段 1 六题学习与测验垂直切片 — 实施报告

> 状态：**1(a) 已完成**（2026-12-28，基线提交 `188df20`，分支 `fix/phase0-judge-review`；内容审核修正与首版内容扩充已提交 `bee4fe6`，分支 `feat/initial-content-pack`）。1(b) 学习路径 + 教程阅读 + 设置、1(c) 测验 + 用户切换 + Playwright E2E 尚未开始；未完成的章节标「待 1b / 待 1c」，本报告随子阶段递增。结构沿用 `phase-0b-report.md`。

## 1. 范围与产出

### 1.1 子阶段

| 子阶段 | 内容 | 状态 |
|---|---|---|
| 1a | 内容层（`crates/content`、`content/`、`schemas/`、`tools/content-lint`）+ 路由 / 多题工作区 + `submission_summaries` 落库 + `reset_code` / `get_solution` / `get_judge_result` | 完成 |
| 1b | 学习路径派生 + 教程阅读进度 + 字号设置 | 待开始 |
| 1c | `quiz-core` + 测验页 / 成绩历史 + 用户切换 + Playwright + MockGateway E2E + CI 增量 | 待开始 |

### 1.2 产出（1a）

| 层 | 产出 | 规模 |
|---|---|---|
| 内容包 `content/` | 大单元 `intro-c`「C 入门：变量、输入输出与分支」；小单元 `variables-output` / `input-arithmetic` / `branching`；教程 `printf-and-variables`（8 min，2 个可运行示例）/ `scanf-and-arithmetic`（8 min，5 个）/ `branches`（10 min，5 个）；练习 `hello-again`、`sum-two-numbers`、`pass-or-fail`（LESSON）+ `arithmetic-expression`、`bmi-report`、`mini-calculator`（UNIT_COMPREHENSIVE）；测验 `intro-c-quiz`（单选 5 / 多选 3 / 判断 2，10 题 × 10 分，通过 60） | 60 文件；Markdown 1231 行；C 源 212 行；`contentVersion = 2026.12` |
| `schemas/` | `manifest` / `unit` / `lesson` / `tutorial` / `problem`（含 `$defs.hints`、`$defs.caseSet`）/ `quiz` 六个 JSON Schema 2020-12，`additionalProperties: false` | 只给 `content-lint` |
| `crates/content` | `ContentPack` 只读索引 + 按需读盘；ID 语法与 Windows 保留名；`{#anchor}` 标题解析（跳过围栏）；`c runnable` 示例提取；语义校验（ID / 关联 / 归属 / 锚点 / 用例 / 测验 / 编码）一次报告全部问题；`ContentError → OperationError`（`CONTENT_NOT_FOUND` / `CONTENT_CORRUPT`） | 2112 行含测试；零内部依赖（只依赖 `judge-core` 的 `OperationError`） |
| `tools/content-lint` | `--profile coverage`（架构 §13.2 ①–⑨）与 `release`（⑩ 绝对数量 12/24/24/12/12）；`--skip regression`；`--json`；退出码 0 通过 / 1 内容问题 / 2 操作错误或工具链不可用 | 2095 行含测试 |
| `crates/storage` | 迁移 `0002_submissions.sql`（`submission_summaries` + `problem_progress.completed_at / completed_content_version / last_task_id`）；`record_submission`（单事务：摘要 + 完成事实 + 修剪至 20 条）、`get_submission`、`list_submissions`、`reset_code`（generation 守卫） | |
| `crates/application` | `content_source`（目录定位、`ProblemTemplates`、用例映射）、`problems.rs`（`ProblemService::list / get / solution`）、`judge.rs`（两个终态收口写摘要并置 `persisted`、`result()`、`is_idle()`）、`code.rs`（`reset`、`load` 只返回代码三元组）、`boot.rs`（`AppServices.content`，`BootContext.contentVersion`）；删除 `builtin_problem.rs`（`hello-sum` 退场） | 新增 730 行（含 storage） |
| `apps/desktop` | 命令 `list_problems` / `get_problem` / `get_solution` / `reset_code` / `get_judge_result`；`CodeSnapshot` 改为 `{problemId, source, generation, revision}`；`BootContext` 去 `problemIds` | `tests/dto.rs` 14 项 |
| `frontend` | React Router 8（hash 路由、按路由懒加载分包）；antd 6（`ConfigProvider locale={zhCN}`、Modal、message、Select、Tag、Tooltip、Empty）；`gateways/index.ts` 唯一装配点；`AppLayout`；`ProfilePage`；`ProblemListPage`（筛选 + 按大单元 / 小单元分组）；`WorkspacePage`（路由参数、离开前 `flush`、`useBlocker`）；`ProblemPanel`（react-markdown + remark-gfm，样例围栏）；`HintsPanel`（逐级）；`SolutionModal`（二次确认）；`problemStore` | 新增 1083 行；Vitest 25 项 |
| 冒烟 | `frontend/scripts/smoke.mjs`：建档 → 练习列表（6 题、路径顺序）→ 进题 → … → 返回列表「已完成」→ 再进题 → 关闭握手 … | 27 → 36 项 |

## 2. 验收标准对照

### SRS 14.2 / 架构 §19 阶段 1 条目（1a 覆盖部分）

| 条目 | 状态 | 证据 |
|---|---|---|
| 1 大单元、3 小单元、6 道练习、1 份测验 | ✓ | `loads_repository_content_pack`：`unit_ids == ["intro-c"]`、3 课 / 3 教程 / 6 题 / 1 测验；`ordered_problem_ids` 按 LRN-006 顺序 |
| 内容构建工具最小版（Schema 校验 + 覆盖检查 + 参考解答自动回归） | ✓ | `content-lint --profile coverage` ①–⑨ 全 PASS，回归段 6 / 6 / 12；`release` 的数量逻辑已实现并单测（阶段 1 内容只能失败，⑩ 报 5 处） |
| 最小桌面 UI、编辑器、自动保存 | ✓ | 多题工作区：每用户每题一份 `main.c`，离开路由前 `flush`（架构 7.3 第 10 条） |
| 公开运行、正式提交、取消、结果展示 | ✓ | 冒烟 9–14 项；`ResultPanel` 不变 |
| 本地进度 | ✓ | `completed_at` 只由 SUBMIT + AC 写入；列表 / 详情 / 完成标记均由此派生；`content_updated` 只提示不撤销 |
| 两个本地用户档案、数据隔离 | 部分 | 建档 ✓；同名隔离由 storage 外键与 `(userId, problemId)` 临界区保证；**切换待 1c** |
| 学习状态派生（LRN-010～014）、教程进度 | 待 1b | |
| `quiz-core`、测验评分、成绩历史 | 待 1c | 结构与分值校验（QUIZ-005）已在 lint ⑦ 落地 |
| 最近摘要（SRS 12.2 / RST-009） | ✓ | `submission_summaries`；`get_judge_result` 内存 Full / 重启 Summary / 他人 `null` |
| 核心异常夹具 | ✓（0(a)） | `judge-cli selftest` 26/26 |
| 同名用户隔离、测验幂等、Playwright + MockGateway E2E | 待 1c | |

### 1a 新增契约的测试落点

| 层 | 用例（节选） |
|---|---|
| content（15） | 真实包与最小夹具加载；非法 ID（大写 / 下划线 / 中文 / `aux` / 65 字符）/ 目录名不一致 → Id；缺文件 → Link 且严格加载 Corrupt 指向该路径；非 UTF-8 → Encoding；JSON BOM → Corrupt，Markdown BOM 运行期容忍；断链 / 类型错 → Link；锚点缺 / 重复 / 一级标题各一条；多类问题同时报告；根缺失 / 未知 Markdown → NotFound |
| content-lint（21 + 3） | 真实包 coverage（⑨ Skipped）与全回归（6/6/≥6）；最小夹具全过（2/2/3）；①–⑩ 各自的失败用例；25 个 Schema 反向夹具全部被拒绝、夹具内全部 JSON 通过；坏工具链目录 / 缺内容目录 → 退出码 2 |
| storage（+4） | 0001 → 0002 保留旧行；摘要往返 + 第 21 条修剪到 20；完成事实每个内容版本只写一次；`reset_code` generation +1、revision 回 1、不动 `completed_at` |
| application（+7） | `reset_code` 还原模板并保留完成标记；摘要落库且只有 SUBMIT + AC 写完成事实；`get_judge_result` 最新 Full / 较早 Summary / 他人 None；活动任务 → 空；落库失败 → 报告照常且 `persisted=false`；列表按小单元 / 类型 / 完成筛选；详情序列化无 `hiddenCases` / `solution`；内容目录损坏 → 不启动；`real_toolchain_judges_sum_two_numbers` 真实 GCC 判题 |
| 桌面 DTO（+8） | `code_snapshot_is_the_code_triple_without_problem_summary`、`boot_context_no_longer_carries_problem_ids`、筛选平铺 camelCase、列表 / 详情 / 解答 / 重置 / 摘要 / 结果 JSON 形状；摘要无用例 I/O |
| Vitest（+8） | `problemStore`：筛选透传、失败保留 IpcError、提示逐级、解答需 request→confirm、重置需确认、快速切题只采纳最后一次；`problemGroups` 分组保持后端顺序 |

## 3. 冻结决策（1a）

1. **内容包是只读磁盘目录，不内嵌**。定位顺序 `CLEARNER_CONTENT_DIR`（须绝对路径且含 `manifest.json`，否则 `CONTENT_NOT_FOUND{reason: env-not-absolute | env-not-found}`）→ `<exe_dir>/content` → 从 `current_exe()` 逐级向上找 `content/manifest.json`（dev 下 `target/debug` → 仓库根，`repo_content_is_found_by_walking_up_from_the_exe` 固定）。不做 `include_dir`：内嵌会让 `CONTENT_CORRUPT` / `CONTENT_NOT_FOUND` 在生产形态下不可达且形成两条代码路径。安装包布局随 TBD-08 在阶段 2 加入候选列表即可。
2. **运行期不做 JSON Schema 校验**。运行期 = serde 结构（`deny_unknown_fields`）+ ID 语法 / 唯一 / 关联完整性 + 锚点 + 用例 + 测验一致性；Schema 只给 `content-lint`（架构 13.2 第 10/11 条）。`crates/content` 不依赖平台或 Tauri。
3. **严格加载**：`ContentPack::load` 在任一问题上是 `CONTENT_CORRUPT`，桌面 `setup` 不带半套内容启动（`content_directory_must_be_intact_to_boot`）；`load_with_report` 一次返回全部问题供 lint 与测试归类（`IssueKind`：Schema / Id / Link / Ownership / Anchor / Case / Quiz / Encoding / Regression / Release）。
4. **BOM 的两套规则是有意的**：运行期 Markdown 剥 BOM（`read_text`），JSON 带 BOM 视为 Corrupt；`content-lint` ⑧ 对任何文件都拒绝 BOM 与 CRLF。磁盘上未被清单引用的孤儿目录加载器看不见，由 lint ② `check_directories` 报告。
5. **公开样例只有一个来源**：`statement.md` 的 ```` ```sample-input ```` / ```` ```sample-expected ```` 成对围栏，lint ⑥ 保证与 `tests/public.json` 逐条一致；前端 `ProblemPanel` 只渲染围栏（`pre[data-sample="input|expected"]`，CSS 伪元素画「输入：」「输出：」标签），不再另列 `publicCases`。无输入题的输入围栏为空，前端显示「（本题没有输入）」。
6. **题面与代码分离**：`load_code` 只返回 `CodeSnapshot{problemId, source, generation, revision}`，题面走 `get_problem`；`BootContext` 删 `problemIds`，练习列表由 `list_problems` 提供（`BootContext` 增 `contentVersion`）。
7. **`get_judge_result` 返回 `JudgeResult | null`**：活动或最近任务带完整 `JudgeReport`；重启后只有摘要的任务返回 `summary`；不存在或非本人 → `null`，不借用错误码。
8. **`reset_code` 走 generation 守卫**（`WHERE generation = old`，SAV-005）：成功后 `generation + 1`、`revision = 1`、文件 = 模板，`completed_at` 不动；重置前已入队的旧 generation 保存得到 `STALE_GENERATION`。
9. **摘要落库失败只影响 `persisted`**（架构 8.3）：结果照常下发，日志记 `判题摘要写入失败（persisted=false）`；`finish` 与 `force_finish` 两个终态收口都写摘要。
10. **完成事实只由 SUBMIT + AC 写入**（JDG-009），`completed_content_version` 与当前版本不同 → `contentUpdated=true`，只提示「内容有更新」不撤销完成。
11. **筛选在后端**：`ProblemService::list` 接受 `unitId / lessonId / problemType / difficulty / status`，前端原样透传不做二次筛选（PRB-002）；列表页在前端按连续的 `(unitId, lessonId)` 分组，学习路径页在 1b 接管。
12. **hash 路由 + 按路由懒加载**：Tauri 从自定义协议加载单页，不依赖服务器回退；`/`、`/tutorials/*`、`/quizzes/*`、`/settings` 在 1b / 1c 加入，目前 `*` → `/problems`。
13. **antd 只用于表单 / 对话框 / 反馈类**（Modal、message、Select、Tag、Tooltip、Empty），布局、列表与面板继续手写 CSS；不加载远程字体。二次确认统一用 `Modal.confirm`（RST-008 / SAV-005）。
14. **content-lint 的检查编号固定对应架构 §13.2**：① Schema + 文件清单 ② ID / 目录 ③ 关联 + 最少数量 ④ 教程唯一归属 ⑤ 锚点 ⑥ 用例与样例 ⑦ 测验 ⑧ 编码 ⑨ 回归 ⑩ release 数量；`--skip regression` 让 ⑨ 显示 `SKIP`，报告末尾写「跳过不等于验证通过」。

## 4. TBD 逐项

| TBD | 状态 | 说明 |
|---|---|---|
| TBD-05 产品名 / 视觉 / 排版 | **已关闭（用户确认 2026-12-29）** | 产品名定为 Clearner C 语言学习助手（SRS / 架构封面去掉「暂定名」）；视觉 = antd 6 默认主题 + 手写卡片（`--bg / --panel / --border / --accent` 等少量 token）；题面排版：`## 公开样例` + 成对围栏、`### 样例 N`。用户在工作区人工确认通过 |
| TBD-06a 内容负责人 / 审核 | **已关闭（用户终审通过 2026-12-29）** | 分工：Claude 起草并复核、用户本人终审；排期随 1(a) 六题切片与首版内容扩充完成。2026-12-28 Claude 复核目录、元数据、3 教程、6 题和 1 测验，修正教程失效引用 / 术语 / 知识衔接、两组标题、`hello-again` 空格说明、`mini-calculator` 非除零分支覆盖及 q2 解析；content 15/15、content-lint 21/21、coverage ①–⑨ PASS（6/6/12）。`hello-again` 的 5 条相同隐藏用例是无输入题在现有数量规则下的必要冗余，`bmi-report` 的未舍入分类与两位小数输出说明可保留；2026-12-29 用户人工终审首版 12 大单元内容通过 |
| TBD-20 首屏体积与冷启动 | **部分关闭（1a 数据）** | 见 §5.1：首屏 = 入口 613 kB / 200 kB gzip + 列表分包 92 kB / 31 kB；工作区分包 686 kB / 219 kB（CodeMirror + Markdown 只在这里）。首屏比 0(b) 单包 747 kB / 241 kB 小；1b 加学习路径、1c 加测验后再复测 |
| TBD-21 IME 200 字 | **已关闭（人工 2026-12-29）** | 用户在工作区用微软拼音连续输入 200 字中文无丢字 / 错位，`closeBrackets` 保持开启（`IME_SAFE_CLOSE_BRACKETS = true`），快捷键与滚动正常；详见 `phase-0b-report.md` §4 |
| 0(b) 遗留人工项（不含已关闭的 TBD-21） | 仍开放 | 见 `phase-0b-report.md` §8 |

## 5. 实测数据

### 5.1 体积（TBD-20；`npm run build`，Vite 8.4.6）

| 项 | 原始 | gzip | 说明 |
|---|---:|---:|---|
| `index-*.js` | 613.26 kB | 200.38 kB | React + Router + antd + zustand + 应用壳 |
| `ProblemListPage-*.js` | 91.54 kB | 30.94 kB | 路由分包 |
| `WorkspacePage-*.js` | 685.57 kB | 219.27 kB | CodeMirror + react-markdown/remark-gfm + 工作区 |
| `PurePanel-*.js` / `rolldown-runtime-*.js` | 1.04 / 0.77 kB | 0.65 / 0.44 kB | antd 分包 / 运行时 |
| `index-*.css` | 6.83 kB | 2.02 kB | antd 样式按需注入 |
| **首屏（入口 + 列表）** | **704.80 kB** | **231.32 kB** | 0(b) 单包 746.89 / 241.06 |
| 三个分包合计 | 1390.37 kB | 450.59 kB | 进工作区前不会全部下载 |
| `dist` 合计 | 1 399 521 B | — | 0(b) 751 259 B |
| `clearner.exe` release（内嵌资产） | 16.08 MB | — | 0(b) 14.52 MB |
| `clearner.exe` debug | 23.41 MB | — | 0(b) 21.44 MB |

### 5.2 判题端到端（冒烟点击 → 状态文本出现；dev + release 合并取范围）

| 场景 | 端到端 ms | `durationMs` | 说明 |
|---|---:|---:|---|
| 运行（模板未实现）→ WA | 392–403 | 292–308 | 2 个公开用例 |
| 提交（模板）→ WA | 414–443 | 248–258 | 首个失败即停 |
| 提交（正确程序）→ AC | 596–712 | 474–490 | 2 公开 + 7 隐藏全跑；比 0(b) 多 5 个用例 |

### 5.3 启动（冒烟里「新建会话 → `.cm-content` 出现」，含 WebView2 初始化、建档与列表跳转）

| 构建 | 首次 | 重启（直接进列表） |
|---|---:|---:|
| dev exe + vite | 4328 ms | 1843 ms（到列表） |
| release exe（内嵌资产） | 2276 ms | 1396 ms（到列表） |

比 0(b) 多了一次列表页加载与路由跳转；1b 加 `learning-path-ready` 打点后分段复测。

### 5.4 content-lint

| 命令（debug 构建） | 耗时 | 结果 |
|---|---:|---|
| `--profile coverage`（含 ⑨：6 模板 + 6 解答 + 12 示例 = 24 次编译运行） | 9.0 s | ①–⑨ PASS，退出码 0 |
| `--profile coverage --skip regression` | 138 ms | ⑨ SKIP，退出码 0 |
| `--profile release` | ≈ 同上 | ⑩ FAIL ×5（阶段 1 预期），退出码 1 |
| `--content <无 manifest 的目录>` | — | 退出码 2「内容目录没有 manifest.json」 |
| `--toolchain C:/Windows` | — | 退出码 2「工具链不可用：指定的目录不是 ucrt64 工具链（缺 bin/gcc.exe）」 |

2026-12-28 内容审核修正后复验：`cargo test --locked -p content --test content` 15/15、`cargo test --locked -p content-lint --test lint` 21/21、`cargo run --locked -p content-lint -- --profile coverage` ①–⑨ PASS（6 模板 + 6 解答 + 12 示例），三条命令退出码均为 0，未跳过真实 GCC 回归。

### 5.5 冒烟清单（`frontend/scripts/smoke.mjs`，36 项）

tauri-driver 2.2.0 + msedgedriver 159 + `webdriver` 9.32.0；数据目录 `target/smoke-data`。

| # | 断言 | dev | release |
|---|---|---|---|
| 1–3 | 窗口创建、标题 `Clearner`、首次进入建档页 | ✓ | ✓ |
| 4–5 | 练习列表 6 道且首项 `hello-again`（学习路径顺序） | ✓ | ✓ |
| 6 | 编辑器挂载（4328 / 2276 ms） | ✓ | ✓ |
| 7–10 | 题面「两数之和」、Markdown 标题、样例围栏 2 组输入 / 2 组输出、首组输入为 `1 2` | ✓ | ✓ |
| 11–12 | 提示初始折叠、工具链就绪徽标 | ✓ | ✓ |
| 13–14 | 键入生效；徽标「已保存」且 `users\<id>\code\sum-two-numbers\main.c` 含键入内容 | ✓ | ✓ |
| 15–16 | 运行 → 「答案错误 · 运行」，2 行公开用例 | ✓ | ✓ |
| 17 | 提交 → 「答案错误 · 提交」 | ✓ | ✓ |
| 18–20 | 粘贴正确程序 → 「已通过 · 提交」；9 行、2 个可展开 | ✓ | ✓ |
| 21–22 | 返回列表本题 `data-completed="true"`；再进题内容一致 | ✓ | ✓ |
| 23–27 | `WM_CLOSE` → 自行退出、日志含「前端确认关闭」+「clean=true」、关闭前修改已落盘 | ✓ | ✓ |
| 28–32 | 重开直接进列表（无建档页）、当前用户正确、仍标记已完成、内容一致、无「未正常退出」提示 | ✓ | ✓ |
| 33–34 | 第二实例 43–47 ms 退出且启动日志仍 2 条；主实例仍在运行 | ✓ | ✓ |
| 35–36 | 再次 `WM_CLOSE` → 退出；两次关闭均 `clean=true` | ✓ | ✓ |

运行记录：dev 36/36，release 36/36（各一次，2026-12-28）。release 验证了从 `target/release/` 向上找到仓库 `content/`（风险 R1 的两种布局之另一侧）。

## 6. 实现要点（1a 踩到的坑）

1. **jsonschema 0.68 的 `$defs` 子模式不能直接编译**：要为每个子模式构造根文档 `{"$schema", "$ref": "#/$defs/<def>", "$defs"}` 再 `validator_for`；错误文案是「Additional properties are not allowed ('order' was unexpected）」，测试断言要抓被拒绝的字段名而不是 `additionalProperties`。
2. **clap derive 的 `value_enum` 配 `default_value`**（字符串）而不是 `default_value_t`（要求 `ToString`）；`assert_eq!` 两个枚举要补 `Debug`。
3. **lint ① 的文件清单不能漏掉 `problems/<id>/tests/`**：它不是文件是目录，要在允许列表里标成目录项，否则真实内容包一上来就报「多余文件」。
4. **`env!("CARGO_MANIFEST_DIR")/../..` 会带着 `..` 进报告路径**：用 `std::path::absolute` 归一化后再 `display_path`，否则 lint 报告里是 `C:/git/clearner/content/../..` 之类的绝对路径。
5. **`IssueKind` 要进 `BTreeMap` 就得 `Ord`**（derive 补 `PartialOrd, Ord, Hash`）；它以 camelCase 序列化给 `--json` 报告，与报告文本按检查编号排序是两件事。
6. **围栏里的 `#include` 不是标题**：`parse_headings` 必须逐行跳过 ```` ``` ```` 围栏，C 教程第一行就是 `#include <stdio.h>`；测试夹具里专门放了一个围栏内的 `#` 行。
7. **锚点规则要写死「一级标题必须有锚点、其余 `##`/`###` 也必须有、同教程内唯一」**，否则 `parse_headings` 和前端 remark 插件各自「合理」地不同（1b 的双解析器测试会盯这一点）。
8. **react-markdown 的 `components.pre` 拿到的是 `<code className="language-…">` 子节点**：判断 info string 要拆 `className` 的 token（`language-sample-input`），取文本时去掉末尾换行；`children` 可能是单个元素也可能是数组，先 `React.Children.toArray` 再判断「唯一子节点且是 `code`」。`getText()` 在 WebDriver 里会带上 `::before` 伪元素的文字，冒烟比对前要先剥掉「输入：」。
9. **`reset_code` 不能复用 `save_code` 的 `revision > old` 守卫**：重置后 `revision = 1`，旧页面再保存会被「必须更大」拒绝而不是 `STALE_REVISION`；改用 generation 守卫，旧 generation 直接 `STALE_GENERATION`，前端按 `needsReload` 走。
10. **`useBlocker` 与 `flush`**：离开工作区路由前 `flush(problemId)`，失败则阻止跳转（架构 7.3 第 10 条）；`flush` 抛出的 `OperationError` 原样进 `saveStore.error`，UI 显示原因，不再自动重试（`STALE_*` → `needsReload`）。

## 7. 与计划的偏差

| 计划 | 实际 | 原因 |
|---|---|---|
| 夹具 `tests/fixtures/content/{valid-minimal, invalid/*}` | 只有 `valid-minimal`；**非法包不单独入库**，每个用例复制后只改一处 | 期望与变形放在一起，避免夹具与断言各说各话 |
| Schema 反向测试放在 lint 测试里手写 | `tests/fixtures/schema-negative/` 25 个文件 + README 约定；测试遍历目录 | 每个文件只破坏一条规则，文件名即失败原因 |
| lint 九项编号 ①–⑨ | 按架构 §13.2 重排为 ①Schema ②ID ③关联 ④归属 ⑤锚点 ⑥用例 ⑦测验 ⑧编码 ⑨回归（计划里的 ⑦⑧⑨ 顺序不同） | 与架构文档一致，报告与 CLAUDE.md 用同一套编号 |
| content-lint 退出码「2 工具链不可用」 | 2 = 操作错误或工具链不可用（含缺内容目录、Schema 编译失败） | 二者都不是「内容有问题」，CLI 调用方只需区分 0/1/2 |
| 新 DTO 写在 `apps/desktop/src-tauri/src/dto.rs` | 新 DTO 定义在 `application`（`problems.rs` / `judge.rs` / `code.rs`），桌面命令直接透传 | 与 0(b) 的 `BootContext`/`CodeSnapshot` 同样来自 application；`dto.rs` 只有桌面私有载荷（`CloseRequestedPayload`、`StartupMetrics`） |
| 列表页按学习路径分组展示 | 按 `(unitId, lessonId)` 连续分组；真正的学习路径页（推荐项、完成态）留 1b | 1a 还没有进度派生 |
| `get_judge_result` 命令 | 一致；较旧任务只返回摘要 | — |
| 冒烟「建档后从练习列表点进第一题」 | 点进 `sum-two-numbers`（第一题 `hello-again` 无输入，不适合验证 WA→AC） | 冒烟需要运行/提交两次都能观察输出 |
| 测试夹具 `hello-sum` 退场 | `builtin_problem.rs` 删除；`tests/fixtures/pass_sum` 等 0(a) 判题夹具保留 | 判题夹具与内容包无关 |

## 8. 遗留与人工项

| 项 | 说明 | 何时 |
|---|---|---|
| 人工走一遍 1a 流程 | 建档 → 列表筛选 → 进题 → 提示逐级 → 查看解答（二次确认）→ 重置（二次确认）→ 旧页面再保存提示重载 | 本机人工 |
| 0(b) 遗留人工项 | 保存失败中止关闭、8 s 超时、kill 瞬间、冷启动 ×5、超限路径 | 本机人工 |
| `get_judge_result` 前端接线 | 网关与 store 已有；「历史摘要」展示待 1c 成绩历史页一起做 | 1c |
| 安装包下的 `content/` 布局 | 与 TBD-08 一起关 | 阶段 2 |

TBD-05（视觉 / 排版）、TBD-06a（内容终审）、TBD-21（IME 200 字）三项人工项已于 2026-12-29 由用户确认通过，记录见 §4。

## 9. 下一步

1b：迁移 0003（`tutorial_progress` + `user_settings`）、`learning.rs` 派生纯函数、`tutorials.rs`、`settings.rs`、`lib/readingProgress.ts` + remark 锚点插件（双解析器测试）、学习路径页 / 教程页 / 设置页、`learning-path-ready` 打点、冒烟加「进教程 → 标记已读 → 返回路径」。1c：`quiz-core`、迁移 0004、`session`/`switch`、测验页与成绩历史、Playwright + MockGateway、CI 增量；完成后补齐本报告 §1–§9 的对应条目并更新 `CLAUDE.md`。

## 10. 首版内容扩充复验（2026-12-28，已提交 `bee4fe6`）

§1–§9 保留 1(a) 六题切片当时的实现与实测。本次只扩充内容、同步相关断言和文档，没有改判题核心、Schema、数据库迁移或桌面 UI。

- 内容版本升级为 `2026.12.1`，达到 **12 大单元 / 24 小单元 / 24 教程 / 36 编程练习（24 LESSON + 12 UNIT_COMPREHENSIVE）/ 12 测验**。最终顺序和边界设计见 `docs/content-outline.md`；learn-c.org 仅作主题与练习形式参考，原创边界及 Apache-2.0 核查见 `docs/content-sources.md`。SRS TBD-06b 已确定；TBD-06a 用户终审已于 2026-12-29 通过（§4）。
- 六个旧 problemId 全部保留；`mini-calculator` 改为 `switch-branch` 的 LESSON，`bmi-report` 移至分支单元综合题，`arithmetic-expression` 移至运算符单元综合题。新增 `content_reorganization_preserves_old_code_and_completion`：用存储层公开接口构造 `2026.12` 的六题代码和 `mini-calculator` 旧 AC，重启后代码逐字保留、完成事实不撤销，只有该项显示 `contentUpdated=true`。
- 独立复核第 10–12 单元后，补齐 `debug-loop-and-array` 隐藏用例的 `n=1` / `n=2`，并修正两道结构体题对模板分工的描述。自动检查与 Claude 复核不代替用户内容终审（用户已于 2026-12-29 终审通过）。

| 验证 | 结果 |
|---|---|
| `cargo test --locked -p content --test content` | 15/15 通过 |
| `cargo test --locked -p content-lint --test lint` | 22/22 通过；真实包 release 通过，最小夹具 release 负向测试保留 |
| `content-lint --profile coverage` | ①–⑨ PASS；真实 GCC 回归 **36 模板 / 36 参考解答 / 33 教程示例**，无 SKIP |
| `content-lint --profile release` | ①–⑩ PASS；绝对数量 12 / 24 / 24 / 12 / 12 |
| fmt / clippy / `cargo test --workspace --locked` | 格式通过、零警告、223 项测试通过（含真实工具链用例，无跳过） |
| `judge-cli selftest` / 桌面 debug 构建 | 26/26 通过；`clearner-desktop` 构建通过 |
| 前端 typecheck / Vitest / build | 类型检查通过、25/25 通过、Vite 构建通过 |
| dev exe + Vite 桌面冒烟 | **36/36 通过**；列表恰好 36 题、首项 `hello-clearner`，`sum-two-numbers` 自动保存、WA→AC、2 公开 + 7 隐藏、完成状态、关闭握手、重启恢复和单实例均通过；数据目录 `target/smoke-data` |

本次桌面冒烟只跑 dev 形态，没有重复旧记录的 release exe 冒烟；已随 `bee4fe6` 提交到 `feat/initial-content-pack`。
