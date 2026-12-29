# 阶段 1 六题学习与测验垂直切片 — 实施报告

> 状态：**1(a)/1(b) 已完成**（1a 2026-12-28，基线提交 `188df20`，分支 `fix/phase0-judge-review`；内容审核修正与首版内容扩充已提交 `bee4fe6`，分支 `feat/initial-content-pack`。1b 2026-12-29：学习路径派生 + 教程阅读进度 + 字号设置，记录见 §11）。1(c) 测验 + 用户切换 + Playwright E2E 尚未开始；未完成的章节标「待 1c」，本报告随子阶段递增。结构沿用 `phase-0b-report.md`。

## 1. 范围与产出

### 1.1 子阶段

| 子阶段 | 内容 | 状态 |
|---|---|---|
| 1a | 内容层（`crates/content`、`content/`、`schemas/`、`tools/content-lint`）+ 路由 / 多题工作区 + `submission_summaries` 落库 + `reset_code` / `get_solution` / `get_judge_result` | 完成 |
| 1b | 学习路径派生 + 教程阅读进度 + 字号设置 | 完成（§11） |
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

### 1.3 产出（1b）

| 层 | 产出 | 规模 |
|---|---|---|
| `crates/storage` | 迁移 `0003_learning_settings.sql`（`tutorial_progress` + `user_settings`，只新增表）；`tutorial_progress.rs`（`tutorial_progress_rows / row / upsert`，upsert 用 `MAX(read_state)` + `COALESCE(last_anchor)` 实现「已读只升不降、`None` 不动位置」）；`settings.rs` 增每用户白名单键 `font_size` 的 `get_user_setting / set_user_setting` | |
| `crates/application` | `learning.rs`（`derive_learning_path` 纯函数：LRN-012/013/014，推荐按单元推进；`LearningService::path` 固定 2 条查询）；`tutorials.rs`（`TutorialService::get / update_progress`，未知锚点 → `CONTENT_CORRUPT{unknown-anchor}` 且不写，关闸后拒写）；`settings.rs`（`SettingsService::get / update`，字号 12–28 后端校验，越界 → `INTERNAL_ERROR{invalid-font-size}`）；`problems.rs` 抽出 `list_item` / `progress_map` 供派生复用；`AppServices` 增 `learning / tutorials / settings` | 新增约 900 行含测试 |
| `apps/desktop` | 命令 `get_learning_path` / `get_tutorial` / `update_tutorial_progress` / `get_settings` / `set_settings`（参数平铺，只透传） | `tests/dto.rs` 14 → 17 项 |
| `frontend` | `lib/routes.ts`（路径常量，与 `router.tsx` 分开以避免循环 import）；`LearningPathPage`（推荐卡 / 大单元 / 小单元 / 测验节点，**不 import react-markdown**）；`TutorialPage`（目录 `button[data-anchor]` + `scrollIntoView`、`useReadingProgress`、`ReactMarkdown`）；`SettingsPage`（antd `InputNumber` 字号 + 只读信息）；`AppLayout` 三项 `NavLink`；`MarkdownLink`（外链只显示「文本（地址）」，不可点）；`ProblemLink`（路径页 / 列表页 / 教程页共用）；`remarkExplicitAnchors`（`{#id}` → `<hN id>`）；`readingProgress.ts` 纯逻辑；`learningStore / tutorialStore / settingsStore`；`saveStore.registerFlushHook`（异步刷盘钩子）；`CodeEditor` 字号改 Compartment 重配置 | 新增约 1600 行（含测试）；Vitest 25 → 48 项 |
| 夹具 | `tests/fixtures/markdown-headings/`（`anchors.md` + `expected.json` + 24 篇真实教程锚点快照 `repo-anchors.json`），Rust `parse_headings` 与前端 remark 插件双向比对 | 约定见 `tests/fixtures/README.md` |
| 冒烟 | 36 → 54 项：学习路径（推荐项 / 12-24-12 / 测验不可点 / 教程入口）→ 列表 → 工作区 → 路径反映完成 → 教程（锚点 / 目录高亮 / 标记已读）→ 设置（字号作用于编辑器）→ 关闭握手 → 重启（阅读进度 / 字号持久化）→ 单实例 | |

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
| 学习状态派生（LRN-010～014）、教程进度 | ✓（1b） | `learning.rs` 六个派生用例 + `learning_path_reflects_tutorial_reading_and_submit_ac`；`tutorial_progress_upsert_merges_read_and_anchor`、`migration_0003_keeps_rows_created_under_0002`；锚点双解析器：`parse_headings_matches_the_shared_fixture` / `repository_tutorial_anchors_match_the_snapshot` ↔ `remarkExplicitAnchors.test.ts` |
| 字号设置（EDT-003） | ✓（1b） | `settings_round_trip_validate_range_and_ignore_untouched_keys`、`user_settings_are_camel_case`、Vitest `settingsStore.test.ts` 五项；冒烟「字号设置作用于编辑器」「重启后字号设置持久化」 |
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

### 1b 新增契约的测试落点

| 层 | 用例（节选） |
|---|---|
| storage（+3） | 迁移数 3；`tutorial_progress_upsert_merges_read_and_anchor`（首写位置 → `None` 不覆盖 → `read=true` → 再 `false` 仍为 true）；`tutorial_progress_and_settings_are_per_user_and_cascade`；`migration_0003_keeps_rows_created_under_0002`（0002 旧库升级后旧行完整、新表可写） |
| application 单元（+6，`learning.rs`） | 空进度推荐首小单元；只读教程 → 小单元与大单元 `IN_PROGRESS`；教程已读 ∧ 全部 LESSON 题 AC → `COMPLETED`；小单元全完成 + 综合 AC 但无测验 → 大单元 `IN_PROGRESS`，推荐依次落在小单元 → 综合 → 测验且**不跨单元**，注入 `QuizOutcome{passed}` 后 `COMPLETED`；全部完成 → `recommendedItem = null ∧ allCompleted`；旧内容版本的 AC 仍计数并标 `contentUpdated` |
| application 集成（+6） | SUBMIT + AC 与教程已读反映到路径；详情带 `headings`（无行号）/ `markdown` / 本节 LESSON 题；进度往返、未知锚点 `CONTENT_CORRUPT` 不写入、教程不存在 `CONTENT_NOT_FOUND`；按用户隔离与旧 session 被拒；设置往返、越界 `INTERNAL_ERROR{invalid-font-size}`、`None` 不改；关闸后 `update_progress` 被拒 |
| 桌面 DTO（+3） | `learning_path_is_camel_case_with_tagged_recommendation`（三种 tag、`lessonId: null` / `lastAnchor: null`、`allCompleted`）；`tutorial_detail_and_progress_result_are_camel_case`（`headings[]` 无 `line`、`{#id}` 已剥离、`lastAnchor: null`）；`user_settings_are_camel_case`（`{"fontSize":15}`）。`SettingsPatch {}` 全 `None` 不改、越界 → `INTERNAL_ERROR{invalid-font-size}` 在 application 集成测试里 |
| content（+2） | `parse_headings_matches_the_shared_fixture`、`repository_tutorial_anchors_match_the_snapshot`（24 篇） |
| Vitest（+23） | `learningStore`（刷新保留旧树 / 失败保留 / 迟到丢弃）；`tutorialStore`（`markRead` 只发一次、位置相同不发、失败保留）；`settingsStore`（夹取、乐观更新、回滚、迟到不回滚）；`saveStore` 异步刷盘钩子；`readingProgress`（可见性、30 000 边界、到底容差、当前节）；`remarkExplicitAnchors`（夹具与 24 篇真实教程）；`local-gateway` 命令名与平铺参数 |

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

### 冻结决策（1b）

1. **推荐按单元推进（D3）**：取 manifest 顺序第一个未全部完成的大单元，只在该单元内依次推荐「第一个未完成小单元 → 第一道未完成综合练习 → 尚未通过的测验」，不跨单元；SRS LRN-014 与架构 §9.1 已同步改写。1(b) 没有测验成绩源，综合练习也完成后推荐项落在该单元测验（不可点），这是 1(c) 前的预期表现。
2. **测验节点现在就定 DTO、不可点（D2）**：`QuizNode{quizId,title,status,lastScore,bestScore,totalScore,passingScore}`，`status` 恒 `NOT_PASSED`、分数恒 `null`；路径页 `.quiz-node[aria-disabled]` 只显示「后续版本提供」。1(c) 只补数据源与链接。
3. **已读判定 (a) 的「累计停留 ≥ 30 s」只按本次访问计（D4）**：表不加累计列；页面可见时才累计，到底 ∧ 累计 ≥ 30 s → `markRead`。
4. **阅读位置只在 unmount / 关闭握手时写，无周期写（D6；「标记已读」发 `anchorId: null`，只升已读不动位置）**：`saveStore.registerFlushHook` 把 `useReadingProgress` 的刷盘挂进 `flushAll`；位置与上次已写值相同不发；恢复滚动不触发写。SQL 用 `MAX(read_state)` + `COALESCE(last_anchor)` 兜底并发写：已读只升不降、`anchorId = null` 不动位置。
5. **未知锚点 → `CONTENT_CORRUPT{reason: unknown-anchor, tutorialId, anchorId}` 且不写**（架构 §8 命令表）；`update_tutorial_progress` 关闸后被拒（与 `save_code` 一致）。
6. **DTO `Option` 一律序列化为 `null`**（`recommendedItem: null`、`lessonId: null`、`lastAnchor: null`），与 1(a) 的 `report: null` 一致；`OperationError.detail` 例外。
7. **设置页 = 字号（唯一可写键）+ 只读信息（D1）**：`user_settings(user_id, key, value)` 白名单键 `font_size`，范围 12–28（`FONT_SIZE_MIN/MAX/DEFAULT` 在 `application::settings`，前端 `settingsStore` 镜像）；前端夹取后即时写、乐观更新、失败回滚；编辑器 `Ctrl+=` / `Ctrl+-` 与设置页共用 `settingsStore.setFontSize`，CodeMirror 用 Compartment 重配置字号不重建编辑器。越界到后端 → `INTERNAL_ERROR{invalid-font-size}`。
8. **`/` 改为学习路径，`*` → `/`**：顶栏「学习路径 / 练习 / 设置」；`data-problem-id` 现在路径页 / 列表页 / 教程页都有，冒烟选择器一律用 `[data-route="problems"]` 限定。
9. **路径常量独立为 `lib/routes.ts`**：`router.tsx` 懒加载 `AppLayout`，`AppLayout` 又要 `ROUTES`，常量放在 `router.tsx` 会形成循环 import（`NAV_ITEMS` 在模块顶层求值时 `ROUTES` 还在 TDZ，dev 下首屏白屏）；分文件后 1(c) 的 MockGateway 别名也不受影响。
10. **antd `<App component={false}>`**：antd 6 的 `App` 默认包一层 `div.ant-app`，没有高度，让 `.app-shell { height: 100% }` 解析成 `auto`——整页随窗口滚动、面板不再内部滚动（1(a) 引入 antd 时带进来的回归，0(b) 的有界布局一直没被注意到）。`component={false}` 渲染 Fragment，高度链恢复 `html/body/#root → .app-shell → .app-body → main`。
11. **教程页目录用按钮 + `scrollIntoView`**，不用 `<a href="#id">`（hash 路由会把锚点当路由）；当前节 `aria-current="location"`；`useReadingProgress` 以 `.tutorial-body` 为滚动容器，标题 `scroll-margin-top: 4px` 小于 8 px 提前量，跳转后即成为「当前节」。
12. **外链不可点（架构 §13.3）**：`MarkdownLink` 把 `href` 渲染成「文本（地址）」的 `<span>`，不产生 `target`/`onclick`；题面与教程共用。
13. **锚点规则按代码事实修正**：一级标题禁止出现、每个标题必须带合法且教程内唯一的 `{#id}`（`crates/content/src/pack.rs`），CLAUDE.md §6 #7 原来写的「一级标题必须有锚点」是笔误；Rust `parse_headings` 与前端 `remarkExplicitAnchors` 由 `tests/fixtures/markdown-headings/` 双向比对。

## 4. TBD 逐项

| TBD | 状态 | 说明 |
|---|---|---|
| TBD-05 产品名 / 视觉 / 排版 | **已关闭（用户确认 2026-12-29）** | 产品名定为 Clearner C 语言学习助手（SRS / 架构封面去掉「暂定名」）；视觉 = antd 6 默认主题 + 手写卡片（`--bg / --panel / --border / --accent` 等少量 token）；题面排版：`## 公开样例` + 成对围栏、`### 样例 N`。用户在工作区人工确认通过 |
| TBD-06a 内容负责人 / 审核 | **已关闭（用户终审通过 2026-12-29）** | 分工：Claude 起草并复核、用户本人终审；排期随 1(a) 六题切片与首版内容扩充完成。2026-12-28 Claude 复核目录、元数据、3 教程、6 题和 1 测验，修正教程失效引用 / 术语 / 知识衔接、两组标题、`hello-again` 空格说明、`mini-calculator` 非除零分支覆盖及 q2 解析；content 15/15、content-lint 21/21、coverage ①–⑨ PASS（6/6/12）。`hello-again` 的 5 条相同隐藏用例是无输入题在现有数量规则下的必要冗余，`bmi-report` 的未舍入分类与两位小数输出说明可保留；2026-12-29 用户人工终审首版 12 大单元内容通过 |
| TBD-20 首屏体积与冷启动 | **部分关闭（1a/1b 数据）** | 1b 复测见 §5.1、§5.3、§11.4：首屏 = 入口 620 kB / 202 kB gzip + 学习路径分包 6 kB / 2 kB（路径页不 import react-markdown），比 1a 的 705 / 231 kB 更小；发布态重启到 `learning-path-ready` 0.49–0.66 s（页面起点） / 0.97–1.04 s（进程起点，热态 ×5），远低于 NFR-PERF-002 的 3 s。开机后首次冷启动仍是人工项；1c 加测验页后再复测 |
| TBD-21 IME 200 字 | **已关闭（人工 2026-12-29）** | 用户在工作区用微软拼音连续输入 200 字中文无丢字 / 错位，`closeBrackets` 保持开启（`IME_SAFE_CLOSE_BRACKETS = true`），快捷键与滚动正常；详见 `phase-0b-report.md` §4 |
| 0(b) 遗留人工项（不含已关闭的 TBD-21） | 仍开放 | 见 `phase-0b-report.md` §8 |

## 5. 实测数据

### 5.1 体积（TBD-20；`npm run build`，Vite 8.4.6；1b 数据，括号内为 1a）

| 项 | 原始 | gzip | 说明 |
|---|---:|---:|---|
| `index-*.js` | 619.58 kB（613.26） | 202.32 kB（200.38） | React + Router + antd + zustand + 应用壳 |
| `LearningPathPage-*.js` + `ProblemLink-*.js` | 6.03 + 0.66 kB | 2.24 + 0.39 kB | 首屏路由分包；路径页不 import react-markdown / ProblemPanel |
| `ProblemListPage-*.js` | 89.68 kB（91.54） | 30.42 kB（30.94） | 题目链接抽到 `ProblemLink` 后略小 |
| `TutorialPage-*.js` | 6.67 kB | 2.86 kB | 新增；Markdown 走共享分包 |
| `SettingsPage-*.js` | 43.08 kB | 12.79 kB | 新增；antd `InputNumber` 只在这里 |
| `MarkdownLink-*.js` | 162.88 kB | 48.26 kB | react-markdown + remark-gfm 共享分包（教程 / 工作区 / 题面共用） |
| `WorkspacePage-*.js` | 522.83 kB（685.57） | 170.94 kB（219.27） | CodeMirror + 工作区 |
| `PurePanel` / `rolldown-runtime` / `DownOutlined` | 1.04 / 0.77 / 1.58 kB | 0.65 / 0.44 / ≈0.9 kB | antd 分包 / 运行时 |
| `index-*.css` | 10.15 kB（6.83） | 2.60 kB（2.02） | 新增学习路径 / 教程 / 设置样式 |
| **首屏（入口 + 学习路径 + ProblemLink）** | **626.28 kB**（704.80） | **204.95 kB**（231.32） | 0(b) 单包 746.89 / 241.06 |
| 七个路由分包合计 | 831.83 kB | 267.90 kB | 进对应页面前不会下载 |
| `dist` 合计 | 1 465 488 B（1 399 521） | — | 13 个文件 |
| `clearner.exe` release（内嵌资产） | 16.45 MB（16 448 000 B；1a 16.08 MB） | — | |
| `clearner.exe` debug | 23.65 MB（23 649 792 B；1a 23.41 MB） | — | |

### 5.2 判题端到端（冒烟点击 → 状态文本出现；dev + release，1a + 1b 四次运行合并取范围）

| 场景 | 端到端 ms | `durationMs` | 说明 |
|---|---:|---:|---|
| 运行（模板未实现）→ WA | 376–403 | 292–319 | 2 个公开用例 |
| 提交（模板）→ WA | 406–443 | 248–259 | 首个失败即停 |
| 提交（正确程序）→ AC | 570–712 | 462–490 | 2 公开 + 7 隐藏全跑；比 0(b) 多 5 个用例 |

### 5.3 启动（NFR-PERF-002；热态；1b 加 `learning-path-ready` 打点后分段）

Rust 侧打点相对进程入口（`main` 的 `Instant`），前端打点相对页面 `timeOrigin`；端到端为 WebDriver 新建会话到元素可见（含 driver 启动进程的开销）。

| 段 | dev exe + vite | release exe（内嵌资产） | 说明 |
|---|---:|---:|---|
| 进程入口 → `setup` 开始 | 477–507 | 443–463（直接启动 ×5）/ 574–603（冒烟经 driver） | 「Clearner 启动」 |
| → `setup` 完成（打开 DB + 迁移 + 清扫 + 严格加载内容包） | 538–652 | 484–507 / 622–723（首次含迁移 0003） | 「setup 完成」 |
| → 首个 `get_boot_context` 返回 | 1189–1748 | 593–664 / 870–887 | 「boot_context 已返回」；dev 走 Vite 模块加载 |
| 页面 `timeOrigin` → 前端 `boot-context` | 758–1299 | 174–245 / 328–331 | |
| → `learning-path-ready`（学习路径首屏就绪） | 1122（重启）/ 1789（首次含建档） | **493–576（×5）/ 656（冒烟重启）/ 831（首次含建档）** | `detail="12 单元"`；回退到路径页再次挂载会再报一次，只取每次启动的第一条 |
| → `workspace-ready`（进题 + CM 挂载） | 2537（首次）/ 1968（重启） | 1443（首次）/ 1248（重启） | 需要先下载工作区分包 |
| **WebDriver 新建会话 → 学习路径可见** | — | 1307（重启） | 1a 到列表 1396 |
| **WebDriver 新建会话 → `.cm-content` 出现** | 3124（首次） | 2245（首次） | 1a 4328 / 2276；含建档 → 路径 → 列表 → 进题 |

发布态直接启动 ×5（`Start-Process` → 日志出现 `learning-path-ready`，50 ms 轮询）：**973–1042 ms**，窗口句柄 76–143 ms 出现，五次均 `clean=true` 退出。结论：热态重启约 1 s 到学习路径就绪、约 1.3 s 到编辑器可交互，均低于 3 s；开机后首次冷启动仍为人工项。

### 5.4 content-lint

| 命令（debug 构建） | 耗时 | 结果 |
|---|---:|---|
| `--profile coverage`（含 ⑨：6 模板 + 6 解答 + 12 示例 = 24 次编译运行） | 9.0 s | ①–⑨ PASS，退出码 0 |
| `--profile coverage --skip regression` | 138 ms | ⑨ SKIP，退出码 0 |
| `--profile release` | ≈ 同上 | ⑩ FAIL ×5（阶段 1 预期），退出码 1 |
| `--content <无 manifest 的目录>` | — | 退出码 2「内容目录没有 manifest.json」 |
| `--toolchain C:/Windows` | — | 退出码 2「工具链不可用：指定的目录不是 ucrt64 工具链（缺 bin/gcc.exe）」 |

2026-12-28 内容审核修正后复验：`cargo test --locked -p content --test content` 15/15、`cargo test --locked -p content-lint --test lint` 21/21、`cargo run --locked -p content-lint -- --profile coverage` ①–⑨ PASS（6 模板 + 6 解答 + 12 示例），三条命令退出码均为 0，未跳过真实 GCC 回归。

2026-12-29 1(b) 全量回归（内容未改）：`cargo test --workspace --locked` 243 项全部通过、无跳过（含 `real_toolchain_judges_sum_two_numbers`、lint 真实 GCC 用例与 matrix）；`judge-cli selftest` 26/26；`content-lint --profile coverage` ①–⑨ PASS（36 模板 / 36 参考解答 / 33 教程示例），退出码 0；`cargo fmt --all --check` 与 `cargo clippy --workspace --all-targets --locked -- -D warnings` 零警告。

### 5.5 冒烟清单（`frontend/scripts/smoke.mjs`，54 项；1b）

tauri-driver 2.2.0 + msedgedriver 159 + `webdriver` 9.32.0；数据目录 `target/smoke-data`。1a 的 36 项清单见 `bee4fe6` 时的本节。

| # | 断言 | dev | release |
|---|---|---|---|
| 1–2 | 窗口创建、标题 `Clearner` | ✓ | ✓ |
| 3–4 | 首次进入建档页；建档后进入学习路径页（`/` 不再直达列表） | ✓ | ✓ |
| 5–10 | 推荐项 `LESSON first-program`、`data-all-completed="false"`；12 大单元 / 24 小单元 / 12 测验；36 道练习；全部小单元 `NOT_STARTED`；测验节点无链接且 `NOT_PASSED`；教程入口 `first-c-program` 且未读 | ✓ | ✓ |
| 11–12 | 经顶栏「练习」进列表（选择器带 `[data-route="problems"]`）：36 道、首项 `hello-clearner` | ✓ | ✓ |
| 13 | 编辑器挂载（3124 / 2245 ms） | ✓ | ✓ |
| 14–19 | 题面「两数之和」、Markdown 标题、样例围栏 2 组输入 / 2 组输出、首组输入为 `1 2`、提示初始折叠、工具链就绪徽标 | ✓ | ✓ |
| 20–21 | 键入生效；`users\<id>\code\sum-two-numbers\main.c` 含键入内容 | ✓ | ✓ |
| 22–23 | 运行 → 「答案错误 · 运行」，2 行公开用例 | ✓ | ✓ |
| 24 | 提交 → 「答案错误 · 提交」 | ✓ | ✓ |
| 25–27 | 粘贴正确程序 → 「已通过 · 提交」；9 行、2 个可展开 | ✓ | ✓ |
| 28–29 | 返回列表本题 `data-completed="true"`；再进题内容一致 | ✓ | ✓ |
| 30 | 顶栏回学习路径：`first-program` 小单元标记已完成 | ✓ | ✓ |
| 31–34 | 教程 `printf-and-variables`：8 个标题都带 `id` 且与目录逐项一致；初始未读；点第三项后当前项 `aria-current="location"`；本节练习 `hello-again` | ✓ | ✓ |
| 35–36 | 「标记为已读」→ `[data-read="true"]`；返回后 `variables-output` 为 `IN_PROGRESS` 且 `data-tutorial-read="true"` | ✓ | ✓ |
| 37–38 | 设置页只读信息含当前用户与数据目录；字号改 20 → 经学习路径进题后 `.cm-editor` 为 `20px` | ✓ | ✓ |
| 39–42 | `WM_CLOSE` → 自行退出、日志含「前端确认关闭」+「clean=true」、关闭前修改已落盘 | ✓ | ✓ |
| 43–49 | 重开直接进学习路径（1307 ms）、当前用户正确、教程已读持久化、练习仍标记已完成、字号 20 持久化、内容与关闭前一致、无「未正常退出」提示 | ✓ | ✓ |
| 50–51 | 第二实例 36–43 ms 退出且启动日志仍 2 条；主实例仍在运行 | ✓ | ✓ |
| 52–54 | 再次 `WM_CLOSE` → 退出；两次关闭均 `clean=true` | ✓ | ✓ |

运行记录：dev 54/54、release 54/54（各一次，2026-12-29，均在修复 antd `App` 包裹层之后）。release 验证了从 `target/release/` 向上找到仓库 `content/`（风险 R1 的两种布局之另一侧）。四页截图人工核对过布局：工作区三栏有界、各面板内部滚动；教程页正文为滚动容器、目录高亮；路径页推荐卡 / 单元 / 测验节点；设置页字号与只读信息。

## 6. 实现要点（1a 踩到的坑）

1. **jsonschema 0.68 的 `$defs` 子模式不能直接编译**：要为每个子模式构造根文档 `{"$schema", "$ref": "#/$defs/<def>", "$defs"}` 再 `validator_for`；错误文案是「Additional properties are not allowed ('order' was unexpected）」，测试断言要抓被拒绝的字段名而不是 `additionalProperties`。
2. **clap derive 的 `value_enum` 配 `default_value`**（字符串）而不是 `default_value_t`（要求 `ToString`）；`assert_eq!` 两个枚举要补 `Debug`。
3. **lint ① 的文件清单不能漏掉 `problems/<id>/tests/`**：它不是文件是目录，要在允许列表里标成目录项，否则真实内容包一上来就报「多余文件」。
4. **`env!("CARGO_MANIFEST_DIR")/../..` 会带着 `..` 进报告路径**：用 `std::path::absolute` 归一化后再 `display_path`，否则 lint 报告里是 `C:/git/clearner/content/../..` 之类的绝对路径。
5. **`IssueKind` 要进 `BTreeMap` 就得 `Ord`**（derive 补 `PartialOrd, Ord, Hash`）；它以 camelCase 序列化给 `--json` 报告，与报告文本按检查编号排序是两件事。
6. **围栏里的 `#include` 不是标题**：`parse_headings` 必须逐行跳过 ```` ``` ```` 围栏，C 教程第一行就是 `#include <stdio.h>`；测试夹具里专门放了一个围栏内的 `#` 行。
7. **锚点规则要写死「每个标题必须带合法且同教程内唯一的 `{#id}`」**，否则 `parse_headings` 和前端 remark 插件各自「合理」地不同（1b 的双解析器测试 `tests/fixtures/markdown-headings/` 盯这一点）。勘误（1b）：本条原文「一级标题必须有锚点」写错了，`crates/content/src/pack.rs` 的真实规则是**禁止一级标题**（教程正文只用 `##`/`###`），`{#id}` 必须在标题行尾且同教程内唯一。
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
| 1b：`ROUTES` 留在 `router.tsx` | 拆出 `lib/routes.ts` | `AppLayout` 被 `router.tsx` 懒加载又需要路径常量 → 循环 import，dev 首屏白屏（`Cannot access 'ROUTES' before initialization`） |
| 1b：`SettingsPatch` / `TutorialProgressUpdate` 反序列化与未知键拒绝的 DTO 测试 | 未做 | 命令参数平铺（`font_size: Option<u32>`、`read_state` + `anchor_id`），白名单由命令签名与 `SettingsPatch` 字段决定，未知顶层键被 Tauri 忽略且不会落库；`{}` → 全 `None` 不改在 application 集成测试覆盖 |
| 1b：设置页用 antd `Form` | 只用 `InputNumber`（本地草稿，失焦 / 回车 / 步进时提交） | `Form` 会把每次键入的中间值（输入 25 时的 "2"）直接写库 |
| 1b：冒烟约 44 项 | 54 项 | 学习路径 6 项、教程 7 项、设置 2 项、重启新增 3 项 |
| 1b：只调 CSS 让 `.tutorial-body` 成为滚动容器 | 顺带修复 1a 引入的 antd `<App>` 包裹层（`component={false}`） | 包裹层没有高度，`.app-shell { height: 100% }` 解析成 `auto`，整页随窗口滚动；工作区也因此恢复 0(b) 设计的有界三栏布局 |

## 8. 遗留与人工项

| 项 | 说明 | 何时 |
|---|---|---|
| 人工走一遍 1a 流程 | 建档 → 列表筛选 → 进题 → 提示逐级 → 查看解答（二次确认）→ 重置（二次确认）→ 旧页面再保存提示重载 | 本机人工 |
| 人工走一遍 1b 流程 | 路径页推荐卡与单元树 → 进教程滚动 / 目录跳转 / 续读 → 到底停 30 s 自动已读 → 设置页字号与 `Ctrl+=` / `Ctrl+-` → 工作区三栏有界布局目视（1a 起实际是整页滚动，1b 才恢复） | 本机人工 |
| 阅读位置「重开不恢复」待用户复述 | 2026-12-29 用户人工反馈重开后位置未恢复；查真实数据目录（只读）确认握手 flush 已落库 `last_anchor=output-errors`，隔离目录按同流程复现（dev / release exe 各一遍）会话内重进与重开后进教程都恢复到该节。已查明的两个真实缺陷：① **文末死区**——滚到最底时视口顶部仍是前面的标题，离开时记成上一节、恢复时比离开位置高（本篇约 280 px），且点目录末两节高亮不跟随；② 打开教程不滚动就离开也会写一次第一个标题（无害）。修法候选：位置增加节内偏移或到底标志（需迁移）、目录点击显式设当前项。用户暂缓，待其复述具体现象再定 | 待用户复述 |
| 0(b) 遗留人工项 | 保存失败中止关闭、8 s 超时、kill 瞬间、开机后首次冷启动 ×5、超限路径 | 本机人工 |
| 测验节点数据源与链接 | `QuizNode` DTO 已定、恒 `NOT_PASSED`；`quiz_attempts`（迁移 0004）与 `quiz-core` 接入后才有分数和可点击入口 | 1c |
| `clear_progress`、许可页 | 架构 §9.1 列出的应用服务，1b 未做 | 1c |
| `get_judge_result` 前端接线 | 网关与 store 已有；「历史摘要」展示待 1c 成绩历史页一起做 | 1c |
| 安装包下的 `content/` 布局 | 与 TBD-08 一起关 | 阶段 2 |

TBD-05（视觉 / 排版）、TBD-06a（内容终审）、TBD-21（IME 200 字）三项人工项已于 2026-12-29 由用户确认通过，记录见 §4。

## 9. 下一步

1c：`quiz-core`、迁移 0004（`quiz_attempts`）、`session` / `switch` 用户切换、测验页与成绩历史（路径页测验节点接入数据源与链接）、`clear_progress`、许可页、Playwright + MockGateway E2E、CI 增量；完成后补齐本报告 §1–§9 的对应条目并更新 `CLAUDE.md`。1b 已于 2026-12-29 完成，记录见 §11。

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

## 11. 子阶段 1(b)：学习路径派生 + 教程阅读进度 + 字号设置（2026-12-29）

§1–§10 保留 1(a) 与内容扩充当时的记录；本节只记 1(b)。范围：LRN-001～015 的派生与展示、教程阅读进度、EDT-003 字号。**不做**（留 1c）：`quiz-core`、测验页、`quiz_attempts`、用户切换、Playwright E2E、`clear_progress`、许可页。决策见 §3「冻结决策（1b）」，产出见 §1.3，测试落点见 §2。

### 11.1 数据流

```text
学习路径：LearningPathPage → learningStore.load → get_learning_path → LearningService::path
  → progress_rows(user) + tutorial_progress_rows(user)（固定 2 条查询，NFR-PERF-004）→ derive_learning_path（纯函数）
  → LearningPath{units[], recommendedItem | null, allCompleted}；测验节点恒 NOT_PASSED、不可点
教程页：TutorialPage → tutorialStore.load → get_tutorial → TutorialService::get（index.md 只在此读盘）
  → useReadingProgress 以 .tutorial-body 为滚动容器：当前节 / 到底 ∧ 可见累计 ≥ 30 s → markRead
  → update_tutorial_progress{readState, anchorId}；位置只在 unmount / 关闭握手（saveStore.registerFlushHook）时写，相同不发；markRead 发 anchorId: null 不动位置
  → 正文就绪后按 detail.lastAnchor scrollIntoView（锚点已不存在则停在页首；恢复本身不触发写）
字号：SettingsPage InputNumber 或 CodeEditor Ctrl+= / Ctrl+- → settingsStore.setFontSize（夹取 12–28，乐观更新，失败回滚）
  → set_settings → SettingsService::update → user_settings(user_id, "font_size")；Root 随当前用户 load
```

### 11.2 实现要点（1b 踩到的坑）

1. **循环 import**：`router.tsx` 懒加载 `AppLayout`，`AppLayout` 顶层 `NAV_ITEMS` 又要 `ROUTES` → dev 首屏白屏（`Cannot access 'ROUTES' before initialization`）。路径常量独立为 `lib/routes.ts`，被 `router.tsx` 静态 import 的模块都不得反过来 import `router.tsx`。
2. **antd `<App>` 包裹层**：默认渲染 `div.ant-app`，没有高度，`.app-shell { height: 100% }` 解析成 `auto`，整页随窗口滚动、面板不再内部滚动。这是 1(a) 引入 antd 时带进来的回归（0(b) 没有 antd），直到教程页依赖正文为滚动容器才暴露；`component={false}` 修复，工作区同时恢复 0(b) 设计的有界三栏布局。排查方法：沿 `.tutorial-body` 向上打印每层 `getComputedStyle().height/display/flex`，找到第一个 `auto` 的祖先。
3. **`exactOptionalPropertyTypes`**：不能给可选属性传 `undefined`；`aria-current` / antd `status` 用条件展开，`NavLink end` 用 `=== true`。
4. **`useReadingProgress` 的滚动监听要等正文渲染**：effect 依赖 `[scrollParentRef, status]`，否则首次 effect 时 `ref` 还是 `null`，监听永远挂不上。
5. **有界布局链缺一不可**：`html/body/#root 100%` → `.app-shell{height:100%}` → `.app-body{flex:1;min-height:0}` → `main{flex:1;min-height:0}` → `.tutorial-grid{flex:1;min-height:0;grid-template-rows:minmax(0,1fr)}` → `.tutorial-body{overflow:auto}`。标题 `scroll-margin-top: 4px` 小于 8 px 提前量，目录跳转后即成为「当前节」。
6. **antd `InputNumber` 用本地草稿**：失焦 / 回车 / 步进才提交，避免把输入 25 时的中间值 "2" 写库。
7. **CodeMirror 字号用 Compartment 重配置**：`fontSize` 变化只 dispatch `reconfigure`，不重建编辑器、不丢光标。
8. **hash 路由下目录不能用 `<a href="#id">`**：按钮 + `scrollIntoView`；标题 `id` 来自 remark 插件写入的 `node.data.id`，与 Rust `parse_headings` 由 `tests/fixtures/markdown-headings/` 双向比对（改任何一篇教程的标题，两侧测试同时失败并提示重新生成快照）。
9. **WebDriver 断言**：`data-problem-id` 现在路径页 / 列表页 / 教程页都有，列表选择器加 `[data-route="problems"]`；回车键用 `String.fromCharCode(0xe007)` 生成（源码里写 ``\uE007`` 会被某些编辑工具解码成空串）。
10. **PowerShell 5.1 读无 BOM 的 UTF-8 `.ps1` 按 GBK 解码**：中文注释的尾字节可能吞掉换行，使 `param(` 进了注释而报「Unexpected token」；临时脚本含中文时要存成带 BOM 的 UTF-8。仓库内文件仍一律无 BOM。

### 11.3 实测（2026-12-29）

| 验证 | 结果 |
|---|---|
| `cargo test --workspace --locked` | **243 项通过**，无跳过（storage 19、application 15 + 27、content 9 + 17、content-lint 22 + 3、dto 17、judge-core 37 + 9 + 23、judge-windows 7 + 12 + 7、judge-cli、fetch-toolchain 14；含 `real_toolchain_judges_sum_two_numbers` 与 matrix 真实 GCC 用例） |
| `judge-cli selftest` / `content-lint --profile coverage` | 26/26；①–⑨ PASS（36 模板 / 36 参考解答 / 33 教程示例），退出码 0 |
| `cargo fmt --all --check` / `cargo clippy … -D warnings` | 通过、零警告 |
| 前端 typecheck / Vitest / build | 通过、**48/48**、构建通过（§5.1） |
| dev exe + Vite 冒烟 | **54/54**（§5.5） |
| release exe（内嵌资产）冒烟 | **54/54**；从 `target/release/` 向上找到仓库 `content/` |
| 发布态热态启动 ×5（直接 `Start-Process`） | 进程 → `learning-path-ready` **973–1042 ms**，窗口句柄 76–143 ms；页面 → 首屏 493–576 ms；五次均 `clean=true` |

### 11.4 TBD-20 复测

首屏 = 入口 619.58 kB / 202.32 kB gzip + 学习路径分包（`LearningPathPage` 6.03 + `ProblemLink` 0.66 kB）= **626.28 kB / 204.95 kB**（1a 704.80 / 231.32；0(b) 单包 746.89 / 241.06）。`react-markdown` 抽成共享分包 `MarkdownLink-*.js` 162.88 kB / 48.26 kB，教程页 / 工作区 / 题面共用，工作区分包从 685.57 降到 522.83 kB；新增设置页 43.08 kB（antd `InputNumber` 只在这里）与教程页 6.67 kB，都是进对应页面前不下载的路由分包。开机后首次冷启动仍为人工项；1(c) 加测验页后再复测。

### 11.5 1(b) 遗留

见 §8：1b 人工走查（推荐卡 → 教程续读 → 自动已读 → 字号 → 三栏布局）、开机后冷启动 ×5、阅读位置「重开不恢复」待用户复述（含文末死区缺陷）；`quiz_attempts` 与测验节点数据源 / 链接、`clear_progress`、许可页、用户切换留 1c。

阅读位置的现状说明：位置粒度是标题锚点（LRN-010「离开时第一个可见标题」），恢复发生在**进入教程页**时而不是应用启动时（重开落在学习路径，LRN-004「至少能恢复到教程条目」）；位置只在 unmount 与关闭握手时写，同值不写。
