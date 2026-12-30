# 阶段 1 六题学习与测验垂直切片 — 实施报告

> 状态：**阶段 1 三个子阶段均已完成**（1a 2026-12-28，基线提交 `188df20`，分支 `fix/phase0-judge-review`；内容审核修正与首版内容扩充已提交 `bee4fe6`，分支 `feat/initial-content-pack`。1b 2026-12-29：学习路径派生 + 教程阅读进度 + 字号设置，记录见 §11。1c 2026-12-29：`quiz-core` + 测验页 / 成绩历史 + 用户切换 + 清空进度 + 第三方许可 + Playwright E2E，记录见 §12；已提交 `58f349d` / `e907c95` / `84bd2bf` / `6b1cc18` / `52dc03a` / `8ce72d0` / `b2819b7`，分支 `main`）。结构沿用 `phase-0b-report.md`。

## 1. 范围与产出

### 1.1 子阶段

| 子阶段 | 内容 | 状态 |
|---|---|---|
| 1a | 内容层（`crates/content`、`content/`、`schemas/`、`tools/content-lint`）+ 路由 / 多题工作区 + `submission_summaries` 落库 + `reset_code` / `get_solution` / `get_judge_result` | 完成 |
| 1b | 学习路径派生 + 教程阅读进度 + 字号设置 | 完成（§11） |
| 1c | `quiz-core` + 测验页 / 成绩历史 + 用户切换 + `clear_progress` + 第三方许可 + Playwright + MockGateway E2E + CI 增量 | 完成（§12） |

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

### 1.4 产出（1c）

| 层 | 产出 | 规模 |
|---|---|---|
| `crates/quiz-core` | 纯评分：`QuestionKind`（`SINGLE_CHOICE` / `MULTIPLE_CHOICE` / `TRUE_FALSE`）、`QuestionKey` / `QuizKey` / `Answers` / `ScoreResult` / `QuestionOutcome`，`score()`（QUIZ-004）与 `canonical_answers()`（幂等指纹）；`QuizCoreError::{ContentInvalid, AnswerInvalid}`，对内容与答案都做防御性再查（QUIZ-005）；只依赖 serde / serde_json / thiserror | 580 行含 22 个测试 |
| `crates/storage` | 迁移 `0004_quiz.sql`（`quiz_attempts`：`attempt_id` PK + `UNIQUE(user_id, client_attempt_id)` + CHECK 约束；`quiz_drafts`：`PK(user_id, quiz_id)`）；`quiz.rs`：`insert_quiz_attempt`（单事务 `INSERT OR IGNORE` → 0 行则同事务回读，且只在真正插入时删草稿）、`quiz_attempt` / `quiz_attempt_rows`（`submitted_at DESC`）/ `quiz_outcome_rows`（单条 GROUP BY，Rust 折叠 passed / last / best）、`upsert_quiz_draft` / `quiz_draft`、`clear_user_progress`（单事务：`problem_progress` 版本号 +1 并清完成事实、删摘要 / 教程进度 / 成绩 / 草稿，保留代码文件、`user_settings` 与其它用户） | 1006 行含 15 个测试 |
| `crates/application` | `session.rs`（`SessionRing`：`std` RwLock，`get` 克隆后立刻放锁）；`account.rs`（`switch_user` / `clear_progress` 自由函数：`gate` → `coordination.write()` → `check_session` → `judges.is_idle()` 否则 `USER_SWITCH_BLOCKED` → 落库 → `session.rotate` → 完整 `BootContext`）；`quiz.rs`（`QuizService::{get, submit, history, result, save_draft}`，`QuizKey::try_from_meta`，`quiz_storage` 错误映射，`client_attempt_id` 校验）；`notices.rs`（`toolchain::locate()` → `parent()/licenses.txt`，缺失 / 读失败一律 `available=false` 不报错）；`AppServices` 增 `session` / `coordination` / `quizzes`，所有写路径在 `coordination.read()` 内，`JudgeManager::start` 的读锁在 spawn 前释放；`learning.rs` 接 `quiz_outcome_rows`（固定 3 条查询）；`ProblemDetail.last_task_id` | 745 行 + 2 334 行集成测试 |
| `apps/desktop` | 命令 20 → 29：`get_quiz` / `submit_quiz` / `get_quiz_history` / `get_quiz_result` / `save_quiz_draft` / `list_users` / `switch_user` / `clear_progress` / `get_third_party_notices`（参数平铺，只透传）；`dto.rs` 增 `QuizAnswers = BTreeMap<String, Vec<String>>` | `tests/dto.rs` 17 → 22 项 |
| `frontend` | `types.ts`（`QuizOption` / `QuizQuestion` / `QuizDraft` / `QuizView` / `QuizAttemptSummary` / `QuizQuestionOutcome` / `QuizAttemptDetail` / `ThirdPartyNotices`，`ProblemDetail.lastTaskId`）；`local-gateway`（`UserGateway.list / switch`、`QuizGateway`、`ProgressGateway.clearLearningProgress / getThirdPartyNotices`）；`bootStore`（`switchUser / clearProgress / applyBootContext / refresh`）；`stores/reset.ts`（`resetUserScopedStores`）；`lib/session.ts`（`notifySessionExpired` → `bootStore.refresh`）；`lib/quiz-view.ts`（`toggleOption` / `sanitizeAnswers` / `canSubmit`）；`stores/quizStore.ts`（去抖草稿 + 刷盘钩子 + 幂等键 + 结果态）；`pages/QuizPage.tsx`（作答 / 结果 / 历史三态）；`components/user/UserMenu.tsx`（Dropdown：切换 / 新建 / 清空入口，判题中禁用）；`LearningPathPage` 测验节点变链接；`SettingsPage` 许可区 + 清空区（双重确认）；`ResultPanel` 历史摘要 + `WorkspacePage` 重启后 `restoreSummary`；`Root` 按 `sessionId` 重置 store；`judgeStore.cancel` 竞态修复；`vite.config.ts` e2e 别名 | 新增约 1 400 行；Vitest 48 → 70 项 |
| E2E 与 CI | `frontend/e2e/`（5 个 spec 19 项 + MockGateway：`invoke` 按命令名分派、`judge` 脚本化事件、`scoring` 复用一份最小评分、`content` 内置一个单元的内容、`state` 内存模型与工具链开关、`scenario()` 切换 `judge-active` / `switch-blocked` / `quiz-conflict` / `quiz-storage-fail` / `notices-unavailable` 场景）；`playwright.config.ts`（Chromium，`vite --mode e2e` 于 127.0.0.1:1421）；`scripts/check-offline-assets.mjs`（dist 无远程资源、无 mock 哨兵）；`ci.yml` 新增 `e2e` job，Windows 加 `check:offline`，Linux 测试 / clippy 集合加 `quiz-core`、`content-lint` 并跑 `--skip regression` | 约 2 600 行 |
| 冒烟 | 54 → 70 项：测验节点可点 → 测验页提交前无答案 → 全选提交满分 → 再测一次 → 路径 `PASSED` → 用户菜单（唯一档案 → 新建并切换 → 切回恢复）→ 许可区 → 清空进度（取消 / 两次确认）→ 重启后历史摘要 | §5.5 |
| 文档 | 架构 V1.3（§6 / §7.4 / §8.1 / §9.3 / §12.2 / §18 / §22.2）、SRS V1.4（§7.9 两行、TBD-20、§17）、本报告 §1–§9 增量 + §12、`CLAUDE.md` | |

## 2. 验收标准对照

### SRS 14.2 / 架构 §19 阶段 1 条目（1a–1c 全部条目）

| 条目 | 状态 | 证据 |
|---|---|---|
| 1 大单元、3 小单元、6 道练习、1 份测验 | ✓ | `loads_repository_content_pack`：`unit_ids == ["intro-c"]`、3 课 / 3 教程 / 6 题 / 1 测验；`ordered_problem_ids` 按 LRN-006 顺序（首版内容扩充后为 12 / 24 / 36 / 12，§10） |
| 内容构建工具最小版（Schema 校验 + 覆盖检查 + 参考解答自动回归） | ✓ | `content-lint --profile coverage` ①–⑨ 全 PASS，回归段 6 / 6 / 12；`release` 的数量逻辑已实现并单测（阶段 1 内容只能失败，⑩ 报 5 处）——首版内容扩充后 `release` ①–⑩ PASS（§10） |
| 最小桌面 UI、编辑器、自动保存 | ✓ | 多题工作区：每用户每题一份 `main.c`，离开路由前 `flush`（架构 7.3 第 10 条） |
| 公开运行、正式提交、取消、结果展示 | ✓ | 冒烟 22–27 项；`ResultPanel` 不变；取消：`cancel_during_case_yields_cancelled`、E2E「取消进行中的任务得到 CANCELLED」 |
| 本地进度 | ✓ | `completed_at` 只由 SUBMIT + AC 写入；列表 / 详情 / 完成标记均由此派生；`content_updated` 只提示不撤销 |
| 两个本地用户档案、数据隔离 | ✓（1c） | 建档 ✓；同名隔离由 storage 外键与 `(userId, problemId)` 临界区保证；切换：`switch_user_rotates_session_and_rejects_old_context_without_writing`、`switch_user_returns_full_boot_context_for_new_user`、`switch_user_blocked_while_judge_active` / `_while_cancelling`；草稿 / 成绩按用户隔离：`drafts_are_isolated_per_user`、`clear_progress_does_not_touch_other_users`；E2E「切换用户：会话轮换、进度与草稿按用户隔离、切回后草稿恢复」；冒烟 42–45 |
| 学习状态派生（LRN-010～014）、教程进度 | ✓（1b） | `learning.rs` 六个派生用例 + `learning_path_reflects_tutorial_reading_and_submit_ac`；`tutorial_progress_upsert_merges_read_and_anchor`、`migration_0003_keeps_rows_created_under_0002`；锚点双解析器：`parse_headings_matches_the_shared_fixture` / `repository_tutorial_anchors_match_the_snapshot` ↔ `remarkExplicitAnchors.test.ts`；1c 接入测验成绩：`learning_path_marks_quiz_passed_from_attempts`、`learning_path_best_score_only_within_current_version`、E2E「通过后学习路径的测验节点为已通过并带最近 / 最好分数」 |
| 字号设置（EDT-003） | ✓（1b） | `settings_round_trip_validate_range_and_ignore_untouched_keys`、`user_settings_are_camel_case`、Vitest `settingsStore.test.ts` 五项；冒烟「字号设置作用于编辑器」「重启后字号设置持久化」 |
| `quiz-core`、测验评分、成绩历史 | ✓（1c） | quiz-core 22 项（三种题型、多选精确集合、未答 0 分、通过边界、内容与答案非法输入）；`submit_scores_and_persists_attempt`、`submit_is_idempotent_for_same_key_and_answers`、`submit_conflicts_for_same_key_different_answers` / `_different_quiz`、`history_lists_all_versions_newest_first`、`result_json_corruption_is_a_storage_failure_not_a_score`；E2E 7 项；冒烟 37–41 |
| 最近摘要（SRS 12.2 / RST-009） | ✓ | `submission_summaries`；`get_judge_result` 内存 Full / 重启 Summary / 他人 `null`；1c 前端接线：E2E「重启后工作区显示上次提交摘要，没有逐用例详情」、冒烟 61 |
| 核心异常夹具 | ✓（0(a)） | `judge-cli selftest` 26/26 |
| 同名用户隔离、测验幂等、Playwright + MockGateway E2E | ✓（1c） | `attempts_and_drafts_cascade_on_user_delete`、`insert_is_idempotent_on_client_attempt_id`、`same_key_different_digest_returns_existing_row_for_caller_to_decide`；E2E 19/19（`npm run test:e2e`，Chromium），CI `e2e` job |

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

### 1c 新增契约的测试落点

| 层 | 用例（节选） |
|---|---|
| quiz-core（22） | 单选 / 判断 / 多选满分；多选精确集合且顺序无关；漏选 / 多选 0 分；未答 0 分；总分 = Σ 分值；等于通过分即通过；拒绝通过分 0 / 高于总分 / 总分不符 / 题号重复 / 单选两个正确项 / 多选只有一个正确项 / 正确项不在选项中 / 选项重复 / 0 分；拒绝未知题号 / 未知选项 / 重复选项 / 单选多选；`canonical_digest_is_stable_across_order`、`canonical_digest_drops_empty_answers` |
| storage（+15） | 迁移数 4；`insert_is_idempotent_on_client_attempt_id`（同键同摘要回读原行）；`same_key_different_digest_returns_existing_row_for_caller_to_decide`；`insert_consumes_draft_only_when_inserted`；`insert_violating_constraints_leaves_table_empty`；历史新→旧且跨版本；`outcome_rows_are_per_user_and_best_only_in_current_version`（+ 2 个 `fold_*` 单元）；草稿 upsert 替换且按用户隔离；`clear_progress_bumps_versions_keeps_code_and_settings_and_removes_rest`；`clear_progress_keeps_dedup_baseline`（旧 `(generation, revision)` 再存 → `StaleGeneration`）；`clear_progress_does_not_touch_other_users`；`attempts_and_drafts_cascade_on_user_delete`；`migration_0004_keeps_rows_created_under_0003` |
| application `tests/account.rs`（8） | 切换：返回完整 `BootContext`；未知用户 `CONTENT_NOT_FOUND`；会话轮换后旧 ctx `save_code` → `SESSION_EXPIRED` 且文件 / 行不变；判题活动 / 取消中 → `USER_SWITCH_BLOCKED` 且旧 ctx 仍可用。清空：完成态清空、代码保留、版本号 +1、会话轮换；判题活动时拒绝 |
| application `tests/quiz.rs`（17） | `get_quiz` 序列化无 `correct` / `explanation`（QUIZ-003）；提交评分并落库（004/005/007）；同键同答幂等（009）；同键不同答 / 不同测验 → `QUIZ_ATTEMPT_CONFLICT`；非法作答不建任何记录（010）；`quiz_key_from_meta_rejects_inconsistent_meta`；`quiz_storage_error_mapping`（010，`Connect/Migration/Corrupt` 保持原码）；历史全版本新→旧（008）；草稿按用户隔离（011）；旧版本草稿不回传；提交消费草稿；成绩让路径测验节点 `PASSED`；`bestScore` 仅当前版本；清空删成绩与草稿；关闸后拒写；`result_json` 损坏是存储失败不是 0 分 |
| application 单元（+4） | `session::rotate_invalidates_previous_id_only`；`notices::*` 四项（工具链缺失 / 文件缺失 / 读到 GCC 包清单 / 从 `ucrt64` 的兄弟目录读） |
| 桌面 DTO（+5） | `quiz_view_has_no_correct_or_explanation`、`quiz_attempt_detail_exposes_answers_and_explanations`、`quiz_attempt_summary_shape`、`quiz_answers_deserialize_from_object`、`user_summary_and_third_party_notices_shape`；`problem_detail_carries_public_cases_but_no_hidden_cases_or_solution` 同时固定 `lastTaskId` |
| Vitest（+22） | `quiz-view`（单选替换、多选切换无重复、`sanitizeAnswers` 丢弃未知题 / 选项、`canSubmit` 边界）；`quizStore`（提交成功进结果态并消费草稿、冲突保留作答、`SESSION_EXPIRED` 触发 `refresh`、加载时用草稿初始化、重试复用幂等键、题面未就绪不写草稿）；`bootStore`（`switch_user` 替换上下文、`USER_SWITCH_BLOCKED` 保留旧上下文）；`judgeStore`（取消竞态：`JudgeFinished` 先到不再标回「取消中」）；`local-gateway` 新命令名与平铺参数 |
| Playwright（19） | `quiz.spec` 7：提交前无答案 / 解析 / 提交禁用 / 无历史；草稿刷新恢复；满分通过 + 逐题解析 + 历史 1 条 + 草稿消费 + 再测一次；答错无部分分 + 从历史打开旧成绩；冲突与存储失败可见且保留作答；后端契约（幂等 / 冲突 / 非法不建记录 / 旧会话被拒）；路径节点 `PASSED` 与分数。`user-switch.spec` 4：会话轮换 + 隔离 + 切回恢复；切换前按旧会话写回阅读位置；后端阻止保持原上下文；判题中禁用菜单且后端拒绝切换 / 清空。`clear-progress.spec` 3：取消不改数据；两次确认后清空且代码 / 字号保留、旧会话失效；综合练习与教程进度也在范围内。`judge-flow.spec` 4：WA → AC → 路径反映 + 隐藏用例无 I/O；CE 诊断；取消 → `CANCELLED` + 工具链缺失禁用；关闭握手先刷盘。`summary.spec` 1：重启后历史摘要 |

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

### 冻结决策（1c）

计划阶段的决策 D1–D15 与实施结果一致，只有 D13 补了一项（见 §7）。编号沿用计划文件。

1. **会话可轮换（D1）**：`SessionRing(Arc<std::sync::RwLock<String>>)`，`get()` 克隆后立刻放锁、锁内不 await；各 service 不再各持一份 `session_id`，统一经 `users.check_session(ctx)` 比对。`switch_user` / `clear_progress` 成功后 `rotate(uuid)`，旧上下文的任何写入得到 `SESSION_EXPIRED`（DAT-003）。
2. **应用级协调区（D2）**：`AppServices.coordination: Arc<tokio::sync::RwLock<()>>`。所有写命令（`save_code` / `reset_code` / `start_judge` / `submit_quiz` / `save_quiz_draft` / `update_tutorial_progress` / `set_settings` / `create_user`）在 `gate.check()` 之后取 `read()`；`switch_user` / `clear_progress` 取 `write()` 并要求 `judges.is_idle()`，否则 `USER_SWITCH_BLOCKED`（不写任何数据、旧上下文照常可用）。锁顺序固定 `gate → coordination → session → 各自内部锁`；`start_judge` 的读锁在 `drop(state)` 后、spawn 前释放，不跨任务。所有写互斥即等价满足架构 §9.3「切换与启动判题 / 测验提交须在同一串行协调区」，不必外扩 `CodeService::lock_for`。
3. **`switch_user` / `clear_progress` 返回完整 `BootContext`（D3）**：前端与 `SESSION_EXPIRED` 重引导共用 `applyBootContext` 一条路；`Root` 以 `sessionId` 为依赖的 `useLayoutEffect` 调 `resetUserScopedStores()` 并回学习路径。
4. **`quiz-core` 独立（D4）**：只依赖 serde / serde_json / thiserror；输入类型自定义（`QuestionKey` / `QuizKey` / `Answers`），application 负责 `content::QuizMeta → QuizKey` 与错误码映射，与 `judge-core`「调用方注入」同一思路。对内容与答案都做防御性再查（QUIZ-005）。
5. **草稿持久化（D5，QUIZ-011）**：`quiz_drafts(user_id, quiz_id, answers_json, content_version, updated_at)`；`get_quiz` 只在 `content_version` 相同时回传；`submit` 在同一事务消费草稿；`clear_progress` 也删草稿；`save_quiz_draft` 校验答案引用（未知题 / 未知选项 / 单选多选 → `QUIZ_CONTENT_INVALID{stage: "answers"}`）。前端 800 ms 去抖 + `saveStore.registerFlushHook` + unmount flush，提交中 / 结果态跳过。
6. **幂等指纹（D6）**：`quiz_core::canonical_answers`（题号排序、每题选项排序去重的紧凑 JSON）存 `answer_digest`；`UNIQUE(user_id, client_attempt_id)` + 单事务 `INSERT OR IGNORE` → 0 行则同事务回读：quiz_id 或摘要不同 → `QUIZ_ATTEMPT_CONFLICT`，相同 → 原样返回已存 `result_json`。前端一次提交动作一个 `clientAttemptId`：改答案或被后端拒绝（非存储类）即换新 id，存储 / 传输类失败重试复用。
7. **`clear_progress` 不删 `problem_progress` 行（D7）**：同事务 `generation + 1, revision + 1`，清 `completed_at / completed_content_version / last_task_id`；删该用户的 `submission_summaries` / `tutorial_progress` / `quiz_attempts` / `quiz_drafts`；代码文件、`user_settings`、其它用户不动。版本号单调 + 旧会话失效 + 写互斥三重保证 DAT-003 的两条「不得」。
8. **许可（D8，INS-006）**：`get_third_party_notices() → ThirdPartyNotices{available, text, app_version, content_version}`；`toolchain::locate()` 成功则读 `ucrt64` 的兄弟文件 `licenses.txt`（19 个 MSYS2 包的 SPDX + 上游地址）；缺失 / 读失败一律 `available = false`，不返回错误。设置页「第三方许可」区按需加载；Rust / npm 依赖全量清单随安装包（阶段 2，TBD-08）。
9. **E2E 用 `vite --mode e2e`（D9）**：`resolve.alias` 正则 `/^(?:\.\.?\/)+gateways$/` → `e2e/mock/index.ts`（只匹配目录入口，不劫持 `gateways/types` / `gateways/ipc`），`server.port 1421`、host `127.0.0.1`；mock 与用例都在 `src/` 之外。Playwright 配置 `webServer` 自起 vite；用例通过**真实点击**驱动页面。
10. **测验页单路由（D10）**：`/quizzes/:quizId`，`answering` / `result` 两态 + 常驻历史侧栏；`get_quiz` 与 `get_quiz_history` 并行；题干 / 解析走共享的 react-markdown 分包（路由懒加载，不影响首屏）；至少答 1 题才能提交。
11. **成绩语义（D11）**：`QuizNode.passed` = 任一版本有过 passed；`lastScore` = 最新一条（任意版本）；`bestScore` = 仅当前 `content_version` 内最高（无则 `null`）；历史返回全部版本、`submitted_at DESC`；`get_quiz_result` 不存在 / 非本人 → `null`。
12. **`LearningService::path` 固定 3 条查询（D12）**：`progress_rows` + `tutorial_progress_rows` + `quiz_outcome_rows`（单条 GROUP BY），不按小单元逐个查询（NFR-PERF-004）。
13. **前端切换 / 清空流程（D13）**：`flushAll()`（先等刷盘钩子：编辑器去抖、教程位置、测验草稿；再等保存队列）失败 → 中止并提示；成功 → 命令 → `applyBootContext` → `resetUserScopedStores()`（`stores/reset.ts`，避免 bootStore 与其它 store 循环 import）→ `navigate(ROUTES.home)`。`USER_SWITCH_BLOCKED` → 保持原上下文 + 对话框内提示。`SESSION_EXPIRED` 集中处理：`lib/session.ts` `notifySessionExpired(e)` → `bootStore.refresh()`。
14. **`quiz_attempts` 键与错误映射（D14）**：`attempt_id`（后端 uuid，PK）+ `UNIQUE(user_id, client_attempt_id)`；`client_attempt_id` 空 / >64 字符 → `INTERNAL_ERROR{reason: invalid-client-attempt-id}`；答案引用非法 → `QUIZ_CONTENT_INVALID{stage: "answers", field, reason}` 且不建记录；存储错误 → `QUIZ_STORAGE_FAILED`（`Connect/Migration/Corrupt` 保持原码），绝不映射成判题 `SYSTEM_ERROR`；`result_json` 只存提交后可展示的快照，不含 user_id / sessionId。
15. **append-only 靠 API 面保证（D15）**：存储层只有 insert / select，唯一的 `DELETE FROM quiz_attempts` 在 `clear_user_progress` 事务内。

## 4. TBD 逐项

| TBD | 状态 | 说明 |
|---|---|---|
| TBD-05 产品名 / 视觉 / 排版 | **已关闭（用户确认 2026-12-29）** | 产品名定为 Clearner C 语言学习助手（SRS / 架构封面去掉「暂定名」）；视觉 = antd 6 默认主题 + 手写卡片（`--bg / --panel / --border / --accent` 等少量 token）；题面排版：`## 公开样例` + 成对围栏、`### 样例 N`。用户在工作区人工确认通过 |
| TBD-06a 内容负责人 / 审核 | **已关闭（用户终审通过 2026-12-29）** | 分工：Claude 起草并复核、用户本人终审；排期随 1(a) 六题切片与首版内容扩充完成。2026-12-28 Claude 复核目录、元数据、3 教程、6 题和 1 测验，修正教程失效引用 / 术语 / 知识衔接、两组标题、`hello-again` 空格说明、`mini-calculator` 非除零分支覆盖及 q2 解析；content 15/15、content-lint 21/21、coverage ①–⑨ PASS（6/6/12）。`hello-again` 的 5 条相同隐藏用例是无输入题在现有数量规则下的必要冗余，`bmi-report` 的未舍入分类与两位小数输出说明可保留；2026-12-29 用户人工终审首版 12 大单元内容通过 |
| TBD-20 首屏体积与冷启动 | **部分关闭（1a/1b/1c 三次数据）** | 1c 复测见 §5.1、§5.3、§12.4：首屏 = 入口 628.74 kB / 205.28 kB gzip + 学习路径分包 5.81 + 0.66 kB（路径页不 import react-markdown），合计 **635.21 kB / 207.83 kB**（1b 626.28 / 204.95；1a 704.80 / 231.32）；测验页 8.87 kB 与用户菜单 81.77 kB（含 antd Dropdown / Modal）都是进对应页面前不下载的懒加载分包。发布态热态 ×5：进程 → `learning-path-ready` **1056–1131 ms**（20 ms 轮询墙钟），页面 → 首屏 **493–563 ms**，均低于 NFR-PERF-002 的 3 s。开机后首次冷启动仍是人工项；不打包中文字体 |
| TBD-21 IME 200 字 | **已关闭（人工 2026-12-29）** | 用户在工作区用微软拼音连续输入 200 字中文无丢字 / 错位，`closeBrackets` 保持开启（`IME_SAFE_CLOSE_BRACKETS = true`），快捷键与滚动正常；详见 `phase-0b-report.md` §4 |
| 0(b) 遗留人工项（不含已关闭的 TBD-21） | 仍开放 | 见 `phase-0b-report.md` §8 |

## 5. 实测数据

### 5.1 体积（TBD-20；`npm run build`，Vite 8.4.6；1c 数据，括号内为 1b）

| 项 | 原始 | gzip | 说明 |
|---|---:|---:|---|
| `index-*.js` | 628.74 kB（619.58） | 205.28 kB（202.32） | React + Router + antd + zustand + 应用壳；1c 增量 = `lib/session` / `stores/reset` / 新类型与网关方法 |
| `LearningPathPage-*.js` + `ProblemLink-*.js` | 5.81 + 0.66 kB（6.03 + 0.66） | 2.16 + 0.39 kB（2.24 + 0.39） | 首屏路由分包；路径页不 import react-markdown / ProblemPanel；测验节点改为 `<Link>` |
| `QuizPage-*.js` | 8.87 kB | 3.21 kB | 1c 新增；题干 / 解析走共享 Markdown 分包 |
| `UserMenu-*.js` | 81.77 kB | 25.05 kB | 1c 新增（`AppLayout` 内懒加载，不在首屏）；antd Dropdown / Modal 在这里 |
| `ProblemListPage-*.js` | 79.10 kB（89.68） | 27.32 kB（30.42） | antd 弹层挪到 `UserMenu` / `modal` 分包后更小 |
| `SettingsPage-*.js` | 44.08 kB（43.08） | 13.65 kB（12.79） | antd `InputNumber` + 1c 许可 / 清空区 |
| `TutorialPage-*.js` | 6.68 kB（6.67） | 2.87 kB（2.86） | Markdown 走共享分包 |
| `MarkdownLink-*.js` | 162.88 kB（162.88） | 48.26 kB（48.26） | react-markdown + remark-gfm 共享分包（教程 / 工作区 / 题面 / 测验共用） |
| `WorkspacePage-*.js` | 521.16 kB（522.83） | 170.24 kB（170.94） | CodeMirror + 工作区 |
| `es-*.js` / `Addon` / `DownOutlined` / `modal` / `PurePanel` / `format` / `rolldown-runtime` / `statusUtils` | 10.90 / 2.38 / 1.34 / 1.32 / 1.04 / 0.91 / 0.77 / 0.28 kB | 3.94 / 0.98 / 0.76 / 0.74 / 0.65 / 0.57 / 0.44 / 0.18 kB | antd 分包（`es` 为 rc 组件的 `es` 构建）/ 日期格式化 / 运行时 |
| `index-*.css` | 13.94 kB（10.15） | 3.28 kB（2.60） | 1c 增测验页 / 用户菜单 / 许可 / 清空区样式 |
| **首屏（入口 + 学习路径 + ProblemLink）** | **635.21 kB**（626.28） | **207.83 kB**（204.95） | 1a 704.80 / 231.32；0(b) 单包 746.89 / 241.06 |
| 九个路由分包合计 | 911.01 kB（1b 七个 831.83） | 293.15 kB（267.90） | 进对应页面前不会下载；1c 新增 `QuizPage` + `UserMenu` |
| `dist` 合计 | 1 573 203 B（1 465 488） | — | 20 个文件（13） |
| `clearner.exe` release（内嵌资产） | 17.13 MB（17 131 008 B；1b 16.45 MB） | — | 1c 的 Rust 增量（quiz-core、storage / application 测试外的逻辑、命令） |
| `clearner.exe` debug | 24.43 MB（24 427 008 B；1b 23.65 MB） | — | |

### 5.2 判题端到端（冒烟点击 → 状态文本出现；dev + release，1a + 1b 四次运行合并取范围）

| 场景 | 端到端 ms | `durationMs` | 说明 |
|---|---:|---:|---|
| 运行（模板未实现）→ WA | 376–403 | 292–319 | 2 个公开用例 |
| 提交（模板）→ WA | 406–443 | 248–259 | 首个失败即停 |
| 提交（正确程序）→ AC | 570–712 | 462–490 | 2 公开 + 7 隐藏全跑；比 0(b) 多 5 个用例 |

### 5.3 启动（NFR-PERF-002；热态；1b 加 `learning-path-ready` 打点后分段，1c 复测）

Rust 侧打点相对进程入口（`main` 的 `Instant`），前端打点相对页面 `timeOrigin`；端到端为 WebDriver 新建会话到元素可见（含 driver 启动进程的开销）。

| 段 | dev exe + vite（1b） | release exe（内嵌资产；1b） | release exe（1c 复测） | 说明 |
|---|---:|---:|---:|---|
| 进程入口 → `setup` 开始 | 477–507 | 443–463（直接启动 ×5）/ 574–603（冒烟经 driver） | — | 「Clearner 启动」 |
| → `setup` 完成（打开 DB + 迁移 + 清扫 + 严格加载内容包） | 538–652 | 484–507 / 622–723（首次含迁移 0003） | 522–655（×5，含迁移 0004 的一次在内）/ 652（冒烟首次） | 「setup 完成」 |
| → 首个 `get_boot_context` 返回 | 1189–1748 | 593–664 / 870–887 | — | 「boot_context 已返回」；dev 走 Vite 模块加载 |
| 页面 `timeOrigin` → 前端 `boot-context` | 758–1299 | 174–245 / 328–331 | — | |
| → `learning-path-ready`（学习路径首屏就绪） | 1122（重启）/ 1789（首次含建档） | **493–576（×5）/ 656（冒烟重启）/ 831（首次含建档）** | **493–563（×5）/ 562（冒烟重启）/ 753（冒烟首次含建档）** | `detail="12 单元"`；回退到路径页再次挂载会再报一次，只取每次启动的第一条 |
| → `quiz-ready`（测验页挂载） | — | — | 209（相对前一次路径页挂载；冒烟第 15 步） | 需要先下载 `QuizPage` 分包（8.87 kB）与共享 Markdown 分包 |
| → `workspace-ready`（进题 + CM 挂载） | 2537（首次）/ 1968（重启） | 1443（首次）/ 1248（重启） | — | 需要先下载工作区分包 |
| **WebDriver 新建会话 → 学习路径可见** | — | 1307（重启） | — | 1a 到列表 1396 |
| **WebDriver 新建会话 → `.cm-content` 出现** | 3124（首次） | 2245（首次） | — | 1a 4328 / 2276；含建档 → 路径 → 列表 → 进题 |
| **进程入口 → `learning-path-ready`（直接 `Start-Process` ×5，20 ms 轮询墙钟）** | — | 973–1042（50 ms 轮询） | **1056–1131**；窗口句柄 54–106 ms | 1c 把冒烟数据目录的 `clearner.db` + `-wal` / `-shm` + `users` 复制到隔离目录做热态；五次均 `clean=true` |

结论：1c 的发布态热态启动约 1.1 s 到学习路径就绪（页面侧 0.5 s 与 1b 持平；进程侧比 1b 高约 100 ms，入口分包只增加了 9 kB，差异在运行间波动范围内），约 1.3 s 到编辑器可交互，均低于 3 s；开机后首次冷启动仍为人工项。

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

2026-12-29 1(c) 全量回归（内容未改）：`cargo test --workspace --locked` **314 项**全部通过、无跳过（含 `real_toolchain_judges_sum_two_numbers`、lint `*_with_toolchain` 用例与 matrix 的真实 GCC）；`judge-cli selftest` 26/26；`content-lint --profile coverage` ①–⑨ PASS（36 / 36 / 33），退出码 0；fmt / clippy 零警告；`cargo check --locked -p quiz-core -p judge-core --target x86_64-unknown-linux-gnu` 与 `cargo check --workspace --exclude clearner-desktop --locked` 通过。

### 5.5 冒烟清单（`frontend/scripts/smoke.mjs`，70 项；1c）

tauri-driver 2.2.0 + msedgedriver 159 + `webdriver` 9.32.0；数据目录 `target/smoke-data`（每次运行重建）。1a 的 36 项清单见 `bee4fe6` 时的本节，1b 的 54 项见 `626eb55` 时的本节。

| # | 断言 | dev | release |
|---|---|---|---|
| 1–2 | 窗口创建、标题 `Clearner` | ✓ | ✓ |
| 3–4 | 首次进入建档页；建档后进入学习路径页 | ✓ | ✓ |
| 5–10 | 推荐项 `LESSON first-program`、`data-all-completed="false"`；12 大单元 / 24 小单元 / 12 测验；36 道练习；全部小单元 `NOT_STARTED`；**测验节点是指向 `#/quizzes/intro-c-quiz` 的链接且 `NOT_PASSED`**（1b 的「不可点」已翻转）；教程入口 `first-c-program` 且未读 | ✓ | ✓ |
| 11–12 | 经顶栏「练习」进列表（选择器带 `[data-route="problems"]`）：36 道、首项 `hello-clearner` | ✓ | ✓ |
| 13 | 编辑器挂载 | ✓ | ✓ |
| 14–19 | 题面「两数之和」、Markdown 标题、样例围栏 2 组输入 / 2 组输出、首组输入为 `1 2`、提示初始折叠、工具链就绪徽标 | ✓ | ✓ |
| 20–21 | 键入生效；`users\<id>\code\sum-two-numbers\main.c` 含键入内容 | ✓ | ✓ |
| 22–23 | 运行 → 「答案错误 · 运行」，2 行公开用例 | ✓ | ✓ |
| 24 | 提交 → 「答案错误 · 提交」 | ✓ | ✓ |
| 25–27 | 粘贴正确程序 → 「已通过 · 提交」；9 行、2 个可展开 | ✓ | ✓ |
| 28–29 | 返回列表本题 `data-completed="true"`；再进题内容一致 | ✓ | ✓ |
| 30 | 顶栏回学习路径：`first-program` 小单元标记已完成 | ✓ | ✓ |
| 31–36 | 教程 `printf-and-variables`：8 个标题都带 `id` 且与目录逐项一致；初始未读；点第三项后当前项 `aria-current="location"`；本节练习 `hello-again`；「标记为已读」→ `[data-read="true"]`；返回后 `variables-output` 为 `IN_PROGRESS` 且 `data-tutorial-read="true"` | ✓ | ✓ |
| 37–41 | **测验页**：10 题、提交前无 `[data-correct]` / 解析、提交按钮禁用、历史 0 条 → 全选正确项后「10 / 10」且可提交 → 提交 100/100 通过、10 题正确、10 条解析、历史 1 条 → 「再测一次」回到作答态且无选中项 → 返回路径 `data-quiz-status="PASSED"`。正确答案从 `content/quizzes/<id>/quiz.json` 读（本机脚本允许读内容包） | ✓ | ✓ |
| 42–45 | **用户切换**：头部 `button[data-user-name]` → 菜单「切换用户」→ 对话框列出唯一档案并标为当前 → 新建「第二档案」并切换：顶栏显示新用户名、24 小单元 `NOT_STARTED`、练习未完成、测验 `NOT_PASSED` → 对话框列出 2 个档案 → 切回原档案：练习已完成、测验已通过、教程已读 | ✓ | ✓ |
| 46–49 | 设置页只读信息含当前用户与数据目录；清空进度区显示当前用户；**第三方许可**：清单可用（5904 字符）或明确提示不可用；字号改 20 → 经学习路径进题后 `.cm-editor` 为 `20px` | ✓ | ✓ |
| 50–53 | `WM_CLOSE` → 自行退出、日志含「前端确认关闭」+「clean=true」、关闭前修改已落盘 | ✓ | ✓ |
| 54–61 | 重开直接进学习路径、当前用户正确、教程已读持久化、练习仍标记已完成、字号 20 持久化、内容与关闭前一致、无「未正常退出」提示、**进题后 `section[data-summary="history"]` 显示上次提交 `AC` 且无 `table.results`** | ✓ | ✓ |
| 62–65 | **清空学习进度**：第一次确认选「取消」→ 回路径进度不变 → 两次确认后：练习未完成、测验 `NOT_PASSED`、24 小单元 `NOT_STARTED`；代码文件保留 `// before-close`；进题后代码一致且不再有历史摘要 | ✓ | ✓ |
| 66–67 | 第二实例立即退出且启动日志仍 2 条；主实例仍在运行 | ✓ | ✓ |
| 68–70 | 再次 `WM_CLOSE` → 退出；两次关闭均 `clean=true` | ✓ | ✓ |

运行记录（2026-12-29）：dev 70/70、release 70/70（内嵌资产；加入切换 / 清空前 `flushAll` 后各再跑一遍，仍 70/70）。release 验证了从 `target/release/` 向上找到仓库 `content/`。1c 新增的对话框内点击（切换 / 清空两次确认）都先等元素矩形稳定（`waitForStill`：连续两次 `getElementRect` 相同且间隔 ≥ 150 ms）再点，原因见 §12.2。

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
| 1c D13：切换 / 清空前 `flushAll()` 失败则中止 | 首次实现漏掉了 `flushAll`（只靠后端协调区互斥），E2E 阶段发现后补上：`UserMenu.switchTo` 与设置页 `confirmFinal.onOk` 都先 `await useSaveStore.getState().flushAll()`，冒烟与 E2E 随之重跑通过 | 会话一旦轮换，去抖中的修改 / 阅读位置 / 草稿按旧上下文写只会得到 `SESSION_EXPIRED`，不能只靠后端兜底；E2E「切换前先按旧会话刷盘」固定了写回顺序（`update_tutorial_progress` 在 `switch_user` 之前） |
| 1c：冒烟约 66 项 | 70 项 | 测验 5 项、切换 4 项、许可 1 项、清空区 1 项、历史摘要 1 项、清空 4 项 |
| 1c：Playwright 用 `page.goto("/#/…")` 导航 | 一律用真实点击导航；`page.goto` 只用于刷新 | hash 路由下直接改 `location.hash` 不会触发路由重渲染；刷新用例（草稿恢复）才用 `goto` |
| 1c：`vite.config.ts` 不用改 | 加 `mode === "e2e"` 分支（别名 + 端口 + host `127.0.0.1`）；`tsconfig.node.json` 不变 | 单配置文件、无环境变量分支；Playwright 的 `baseURL` 用 `127.0.0.1` 而不是 `localhost`（本机 Vite 的 `localhost` 只听 `::1`，Chromium 解析到 `127.0.0.1` 时连接被拒） |
| 1c：`get_third_party_notices` 用 `locate_with` 的 pub(crate) 版本做单测 | 一致：`notices_unavailable_when_toolchain_missing` 用 `locate_with(None, 空临时目录, None)`；「从工具链目录读清单」拆成 `read_licenses(dir)`，单测喂假工具链目录；`notices_text_lists_gcc_package` 需要真实工具链，缺失时打印跳过原因（跳过不等于通过） | 不必为了测试放宽 `toolchain` 的可见性 |
| 1c：`quiz-core` 只校验「单选 / 判断恰有一个正确项」 | 多选也要求至少 2 个正确项（`rejects_multiple_choice_with_single_correct`），与 `content::validate` 的 ⑦ 规则一致 | 多选只有一个正确项等价于单选，题面会误导学生；评分核心不该依赖上游已校验 |

## 8. 遗留与人工项

| 项 | 说明 | 何时 |
|---|---|---|
| 人工走一遍 1a 流程 | 建档 → 列表筛选 → 进题 → 提示逐级 → 查看解答（二次确认）→ 重置（二次确认）→ 旧页面再保存提示重载 | 本机人工 |
| 人工走一遍 1b 流程 | 路径页推荐卡与单元树 → 进教程滚动 / 目录跳转 / 续读 → 到底停 30 s 自动已读 → 设置页字号与 `Ctrl+=` / `Ctrl+-` → 工作区三栏有界布局目视（1a 起实际是整页滚动，1b 才恢复） | 本机人工 |
| 人工走一遍 1c 流程 | 测验：作答（单选 / 多选 / 判断）→ 中途离开再进来草稿恢复 → 提交 → 逐题解析 → 历史点入 → 再测一次；用户菜单：新建第二个档案并切换 → 切回；判题进行中菜单项禁用；设置页：第三方许可区 → 清空进度两次确认（看清文案里的用户名 / 范围 / 代码保留）；重启后进题看历史摘要 | 本机人工 |
| 阅读位置「重开不恢复」待用户复述 | 2026-12-29 用户人工反馈重开后位置未恢复；查真实数据目录（只读）确认握手 flush 已落库 `last_anchor=output-errors`，隔离目录按同流程复现（dev / release exe 各一遍）会话内重进与重开后进教程都恢复到该节。已查明的两个真实缺陷：① **文末死区**——滚到最底时视口顶部仍是前面的标题，离开时记成上一节、恢复时比离开位置高（本篇约 280 px），且点目录末两节高亮不跟随；② 打开教程不滚动就离开也会写一次第一个标题（无害）。修法候选：位置增加节内偏移或到底标志（需迁移）、目录点击显式设当前项。用户暂缓，待其复述具体现象再定 | 待用户复述 |
| 0(b) 遗留人工项 | 保存失败中止关闭、8 s 超时、kill 瞬间、开机后首次冷启动 ×5、超限路径 | 本机人工 |
| USR-006 重命名 / 删除档案（P1） | 1c 只做创建 / 列出 / 切换；删除需二次确认、只允许非当前用户、至少保留一个、判题中拒绝（`USER_DELETE_BLOCKED` 已在错误码闭集里） | 阶段 2 |
| Rust / npm 依赖的全量许可清单 | 1c 只展示内置 GCC 工具链的 `licenses.txt`（19 个包）；`cargo about` / `license-checker` 一类的生成与随安装包分发 | 阶段 2（与 TBD-08 一起） |
| 测验限时 / 防作弊 / 部分分 | 明确不做（QUIZ-010 / QUIZ-004）；记录以免后续误补 | 不做 |
| 安装包下的 `content/` 布局 | 与 TBD-08 一起关 | 阶段 2 |

TBD-05（视觉 / 排版）、TBD-06a（内容终审）、TBD-21（IME 200 字）三项人工项已于 2026-12-29 由用户确认通过，记录见 §4。1b 的三项 1c 待办（测验节点数据源与链接、`clear_progress` / 许可页、`get_judge_result` 前端接线）已在 1c 完成（§12）。

## 9. 下一步

阶段 1 已完成（1c 已提交，见页头）。阶段 2（MVP 完整化）分三个子阶段：**2(a) 应用层**——USR-006 重命名 / 删除档案、工具链三段自检（INS-003）、Rust / npm 全量许可清单（INS-006）、日志总大小上限，记录见 `phase-2-report.md`；**2(b) 打包**——安装器与 WebView2 分发方案落地（TBD-08）、`content/` 在安装布局下的定位候选、代码签名（TBD-19）；**2(c) 验证**——稳定性测试（≥ 100 次混合提交）、标准账户 / 干净 VM 实测。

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

首屏 = 入口 619.58 kB / 202.32 kB gzip + 学习路径分包（`LearningPathPage` 6.03 + `ProblemLink` 0.66 kB）= **626.28 kB / 204.95 kB**（1a 704.80 / 231.32；0(b) 单包 746.89 / 241.06）。`react-markdown` 抽成共享分包 `MarkdownLink-*.js` 162.88 kB / 48.26 kB，教程页 / 工作区 / 题面共用，工作区分包从 685.57 降到 522.83 kB；新增设置页 43.08 kB（antd `InputNumber` 只在这里）与教程页 6.67 kB，都是进对应页面前不下载的路由分包。开机后首次冷启动仍为人工项；1(c) 加测验页后已复测，见 §12.4。

### 11.5 1(b) 遗留

见 §8：1b 人工走查（推荐卡 → 教程续读 → 自动已读 → 字号 → 三栏布局）、开机后冷启动 ×5、阅读位置「重开不恢复」待用户复述（含文末死区缺陷）；`quiz_attempts` 与测验节点数据源 / 链接、`clear_progress`、许可页、用户切换留 1c。

阅读位置的现状说明：位置粒度是标题锚点（LRN-010「离开时第一个可见标题」），恢复发生在**进入教程页**时而不是应用启动时（重开落在学习路径，LRN-004「至少能恢复到教程条目」）；位置只在 unmount 与关闭握手时写，同值不写。

## 12. 子阶段 1(c)：测验闭环 + 用户切换 + 清空进度 + 许可 + Playwright E2E（2026-12-29）

§1–§11 保留 1(a) / 1(b) 当时的记录；本节只记 1(c)。范围：QUIZ-001～011、USR-002/005、DAT-003/004、INS-006、`get_judge_result` 前端接线、Playwright + MockGateway E2E 与 CI 增量。**不做**：USR-006 重命名 / 删除档案（P1）、安装包、Rust / npm 全量许可清单、测验限时 / 防作弊 / 部分分。决策见 §3「冻结决策（1c）」，产出见 §1.4，测试落点见 §2。代码已提交（`58f349d` … `b2819b7`，共 7 个提交，分支 `main`）。

### 12.1 数据流

```text
测验：LearningPathPage .quiz-node(<Link to=/quizzes/:id>) → QuizPage → quizStore.load（并行 get_quiz + get_quiz_history）
  → 作答 setAnswers（单选 / 判断替换、多选切换；去抖 800 ms → save_quiz_draft；提交中 / 结果态忽略）
  → submit：QuizService::submit = gate → coordination.read() → check_session → 校验 clientAttemptId
      → QuizKey::try_from_meta（content::QuizMeta → quiz_core::QuizKey）→ quiz_core::score（AnswerInvalid → QUIZ_CONTENT_INVALID{stage:"answers"}）
      → storage.insert_quiz_attempt 单事务（INSERT OR IGNORE → 命中则同事务回读 → 真正插入才删草稿）
      → Inserted：返回 QuizAttemptDetail（提交后才带 correct / explanation）；Duplicate：比 quiz_id + answer_digest → 幂等 / QUIZ_ATTEMPT_CONFLICT
  → 结果态（历史插到最前）/ 历史项点入 get_quiz_result / 「再测一次」retake
  → 返回路径：LearningService::path 第 3 条查询 quiz_outcome_rows → QuizNode{passed, lastScore, bestScore}（语义 D11）
用户切换：UserMenu.switchTo → flushAll → switch_user（account::switch_user：gate → coordination.write() → check_session
  → !judges.is_idle() → USER_SWITCH_BLOCKED → users.set_current → session.rotate(uuid) → BootContext）
  → applyBootContext → Root[sessionId] useLayoutEffect → resetUserScopedStores() → navigate(ROUTES.home)
清空进度：SettingsPage 两次确认 → flushAll → clear_progress（同上；storage.clear_user_progress 单事务 → rotate → BootContext）
许可：SettingsPage「加载」→ get_third_party_notices（toolchain::locate() → parent()/licenses.txt；任何失败 available=false）
历史摘要：WorkspacePage 进题 → load_code ∥ get_problem → lastReport === null ∧ lastTaskId !== null → get_judge_result → restoreSummary → ResultPanel section[data-summary="history"]
```

### 12.2 实现要点（1c 踩到的坑）

1. **E2E 抓出的两个前端缺陷**（单元测试没覆盖到的时序）：
   - `judgeStore.cancel`：事件与命令走两条通道，`JudgeFinished` 可能先于 `cancel` 的返回到达，原实现无条件把 `phase` 标回 `cancelling`，任务已经结束却一直显示「取消中」。修复：只在 `taskId` 未变且 `phase !== null` 时才标（Vitest `JudgeFinished 先于 cancel 的返回到达时…`）。
   - `quizStore` 草稿：进测验页立刻离开（或关闭握手 `flushAll`）时题面还没返回，`writeDraft` 拿本地空作答 `{}` 覆盖了已存草稿。修复：`view === null` 时不写、按「无需写」成功返回（Vitest `题面尚未就绪时的 flush 不写…`）。
2. **WebDriver 的 `elementClick` 会被 antd Modal 入场动画吃掉**：WebDriver 在 hit-test 时取元素中心坐标、再按坐标派发；Modal 约 0.3 s 的 zoom-in 期间按钮每帧都在移动，点击「成功」返回却没触发 React `onClick`——表现为对话框不关闭 / 切换不发生，应用日志里没有对应的 IPC 调用。修复：对话框内点击前 `waitForStill`（连续两次 `getElementRect` 读数相同且间隔 ≥ 150 ms）。Playwright 自带 actionability 检查（等元素稳定），E2E 不受影响。排查依据：应用日志里 `list_users` 之后没有 `switch_user`，排除了后端。
3. **vite 别名正则必须锚定**：`/^(?:\.\.?\/)+gateways$/` 只匹配目录入口；不锚定会把 `gateways/types` / `gateways/ipc` 也指向 mock，表现为 `toIpcError` 变 `undefined`。`@tauri-apps/api/core` 模块顶层不碰 `window`，`ipc.ts` 留在生产包里无害；`check:offline` 扫 dist 里的 mock 哨兵确认生产包不含 mock。
4. **Vite e2e 模式的 host 必须是 `127.0.0.1`**：本机 `localhost` 只听 `::1`，Chromium 把 `localhost` 解析到 `127.0.0.1` 时连接被拒；`server.host` 与 Playwright `baseURL` 都写 `127.0.0.1:1421`。
5. **hash 路由下 Playwright 不能靠 `page.goto("/#/…")` 导航**：同一文档内只改 hash 不会触发路由重渲染；用例一律真实点击（`openQuiz` / `openProblem` / `openTutorial` helpers），`goto` 只用于「刷新后草稿恢复」。
6. **`coordination` 读锁不跨任务**：`start_judge` 在 `drop(state)` 后、spawn 前释放读锁；否则 `switch_user` 的 `write()` 要等到判题结束才返回 `USER_SWITCH_BLOCKED`，切换按钮会卡住整个判题时长。`SessionRing` 用 `std` 锁、`get()` 克隆后立刻放锁（clippy `await_holding_lock`）。
7. **antd 6 Dropdown**：浮层类名走 `classNames.root`（等价于已弃用的 `overlayClassName`），菜单项 `data-menu-id` 形如 `<uuid>-switch`（rc-menu 用「-」连接 key），冒烟用 `.user-menu [role='menuitem'][data-menu-id$='-switch']`；浮层挂在 `body` 下。
8. **DTO `Option` 一律 `T | null`**（`draft: QuizDraft | null`、`bestScore: number | null`、`lastTaskId: string | null`），不给可选属性传 `undefined`（`exactOptionalPropertyTypes`）；`QuizAnswers` 是 `BTreeMap<String, Vec<String>>`，前端 `Record<string, string[]>`。
9. **TBD-20 复测脚本的三个坑**：复制 SQLite 做种子必须连同 `-wal` / `-shm`（只复制 `.db` 快照里没有用户 → 落到建档页，永远等不到 `learning-path-ready`）；首次启动 `logs/` 目录尚不存在，日志文件路径要在轮询循环内解析；PowerShell `Process.MainWindowHandle` 有缓存，`CloseMainWindow()` 前要 `Refresh()`，否则关不掉旧进程。
10. **PowerShell 5.1 把原生命令的 `2>&1` 包成 ErrorRecord**：`cargo test 2>&1 | Out-File` 的日志里会出现「cargo :    Compiling … At line:1 char:… NativeCommandError」噪音（即使退出码为 0）；`$LASTEXITCODE` 仍是 exe 的退出码，判断成败只看它。
11. **Playwright 浏览器下载**：本机访问默认 CDN 会卡住，用 `PLAYWRIGHT_DOWNLOAD_HOST=https://registry.npmmirror.com/-/binary/playwright`；CI 用 `npx playwright install --with-deps chromium`。

### 12.3 实测（2026-12-29）

| 验证 | 结果 |
|---|---|
| `cargo test --workspace --locked` | **314 项通过**，无跳过（application 20 + 8 + 27 + 17、桌面 DTO 22、content 9 + 17、content-lint 3 + 22、fetch-toolchain 14、judge-cli 3、judge-core 37 + 9 + 23、judge-windows 7 + 12 + 7、quiz-core 22、storage 4 + 11 + 20；含 `real_toolchain_judges_sum_two_numbers`、lint `*_with_toolchain` 与 matrix 的真实 GCC 用例）；1b 基线 243 |
| `judge-cli selftest` / `content-lint --profile coverage` | 26/26；①–⑨ PASS（36 模板 / 36 参考解答 / 33 教程示例），退出码 0 |
| `cargo fmt --all --check` / `cargo clippy … -D warnings` | 通过、零警告 |
| Linux 预演 | `cargo check --locked -p quiz-core -p judge-core --target x86_64-unknown-linux-gnu` 与 `cargo check --workspace --exclude clearner-desktop --locked` 通过 |
| 前端 typecheck / Vitest / build / `check:offline` | 通过（含 `e2e/tsconfig.json`）、**70/70**、构建通过（§5.1）、dist 无远程资源与 mock 哨兵 |
| Playwright E2E（`npm run test:e2e`） | **19/19**（Chromium，16 s）：quiz 7、user-switch 4、clear-progress 3、judge-flow 4、summary 1 |
| dev exe + Vite 冒烟 | **70/70**（§5.5；修复 `waitForStill` 后两次） |
| release exe（内嵌资产）冒烟 | **70/70**；从 `target/release/` 向上找到仓库 `content/` |
| 发布态热态启动 ×5（`Start-Process`，20 ms 轮询） | 进程 → `learning-path-ready` **1056–1131 ms**，窗口句柄 54–106 ms；页面 → 首屏 493–563 ms；`setup` 完成 522–655 ms；五次均 `clean=true` |

### 12.4 TBD-20 复测

首屏 = 入口 628.74 kB / 205.28 kB gzip + `LearningPathPage` 5.81 / 2.16 + `ProblemLink` 0.66 / 0.39 = **635.21 kB / 207.83 kB**（1b 626.28 / 204.95，+9 kB：`lib/session`、`stores/reset`、新类型与网关方法）。1c 新增的分包都是进对应页面前不下载的：`QuizPage` 8.87 / 3.21 kB（题干 / 解析复用 162.88 kB 的共享 Markdown 分包）、`UserMenu` 81.77 / 25.05 kB（antd Dropdown / Modal，在 `AppLayout` 内懒加载）；`ProblemListPage` 因 antd 弹层挪到 `UserMenu` / `modal` 分包而从 89.68 降到 79.10 kB。`dist` 合计 1 573 203 B / 20 个文件；release exe 17.13 MB（内嵌资产）；不打包中文字体。启动：发布态热态进程 → 首屏 1056–1131 ms、页面 → 首屏 493–563 ms（与 1b 持平），冒烟里进测验页（`quiz-ready`）距前一次路径页挂载 209 ms；均低于 NFR-PERF-002 的 3 s。开机后首次冷启动仍为人工项。

### 12.5 1(c) 遗留

见 §8：人工走一遍 1c 流程；USR-006、全量许可清单、安装包下的 `content/` 布局留阶段 2；测验限时 / 防作弊 / 部分分不做。阅读位置「重开不恢复」仍待用户复述。
