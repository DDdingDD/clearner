# 阶段 2(a) 应用层补全 + 阶段 2(b) 打包 — 实施报告

> 状态：**阶段 2(a) 已提交并 push（`65a5337..103dce9` 七个提交 + `075f955` CI 修复，HEAD == `origin/main`，2026-12-30）；阶段 2(b) 开发完成、尚未提交（§10）。**2(a) 范围：USR-006 重命名 / 删除档案、INS-003 工具链三段自检、INS-006 Rust / npm 全量许可清单、日志总大小上限、文档漂移修正。2(a) **不在范围**：安装包 / WebView2 / `content/` 安装布局（TBD-08）、代码签名（TBD-19）、许可全文（TBD-23）——三项由 2(b) 处理（§10）；稳定性 ≥ 100 次与标准账户 / 干净 VM 实测留 2(c)。结构沿用 `phase-1-report.md`，决策编号接 1(c) 的 D15（2(a) D16–D22，2(b) D23–D31）。

## 1. 范围与产出

| 层 | 产出 | 规模 |
|---|---|---|
| `apps/desktop` 日志 | `logging.rs`：`MAX_LOG_FILES = 7`、`MAX_LOG_TOTAL_BYTES = 32 MiB`，启动期 `sweep_logs`（只认 `clearner.log.YYYY-MM-DD` 普通文件，从最旧删到「份数 ∧ 总量」都达标；在建 appender 之前跑，之后当天文件已被占用）；失败只 `warn` 不阻止启动，真的删了文件才记「日志清扫」 | 4 个单元测试 |
| `tools/fetch-toolchain` | 新 `files.rs`：`FileManifest{schema: 1, profile, generatedAt, lockSha256, root, fileCount, totalBytes, files: BTreeMap<相对路径, {bytes, sha256}>}`、`build` / `load` / `fingerprint`（SHA-256 of 按 key 字节序拼接的 `"{path}\0{sha256}\n"`，与时间、机器无关）/ `verify` → `VerifyReport{checked, missing, unreadable, sizeMismatch, hashMismatch, extra}`；`fetch` 在 `write_licenses` 旁写 `.toolchain/files.json`；新子命令 `verify`（任一不符退出码 1） | 5 个单元测试；夹具 `tests/fixtures/toolchain-files/minimal/`（`files.json` + 4 个字节向量文件，application 侧同读，约定见 `tests/fixtures/README.md`） |
| `tools/gen-notices`（新 crate） | 从 `cargo metadata --locked --filter-platform x86_64-pc-windows-msvc`（`source` 非空的包）、`frontend/package-lock.json`（跳过根 `""` 与 `link:`）、`packaging/toolchain.lock.json` 生成 `{schema: 1, generatedFrom: {cargoLockSha256, npmLockSha256, toolchainLockSha256}, toolchain[], rust[], npm[]}`，每条 `{name, version, license, source[, licenseFile, repository]}`；`--check` 重新生成后与入库文件逐字节比对，任一 `license: null` 退出码 1；例外只能走 `packaging/license-overrides.json`（初始为空；每条必须带 `reason`，指向不存在 / 重复的条目报错） | 7 个测试；夹具 `tests/fixtures/notices/`；`packaging/third-party-notices.json` 159 764 B，工具链 19 / Rust 385 / npm 411 条，无 `license: null` |
| `crates/storage` | `rename_user(user_id, display_name)`；`delete_user(user_id) → DeleteUserReport{progressRemoved, summariesRemoved, tutorialsRemoved, settingsRemoved, attemptsRemoved, draftsRemoved, codeDirRemoved, tmpDirRemoved}`（单事务逐表删并计数，提交后删 `<root>/users/<uid>` 与 `<root>/tmp/<uid>`，`NotFound` 视为已删）；`quiz.rs` 的 `removed()` 提升为 `sqlite.rs` 的 `pub(crate)`；`SETTING_TOOLCHAIN_INTEGRITY` + `toolchain_integrity()` / `set_toolchain_integrity()`（KV 表，无迁移） | +4 测试（`tests/quiz.rs` 3、`tests/storage.rs` 1）；`foreign_key_cascades_on_user_delete` 改经 `delete_user` 删 |
| `crates/application` | `user::validate_display_name` + `UserService::rename`；`account::{rename_user, delete_user}` 自由函数；`toolchain.rs`：`ToolchainFiles` / `ToolchainFileEntry` / `IntegrityRecord` / `FileSizeMismatch` / `ToolchainIntegrityDetail{stage, reason, missing, unreadable, sizeMismatch, hashMismatch, truncated}`（每表截 50 条）、`ToolchainFiles::read`（缺 → `stage: manifest, reason: missing`；坏 → `invalid`；根目录名不符 → `root-mismatch`）、`key_files`（清单里 `bin/` 下与 `cc1.exe`，不枚举磁盘）、`check_key_files`（存在 + 大小）、`fingerprint`、`verify_full`（同步、按字节回调、每 256 文件查关闸）、`precheck`（重读清单算指纹与 lock 哈希，与缓存比对，不符 → `manifest-changed`）；`judge.rs`：`ToolchainState::Corrupt`、`ToolchainStatus{state, summary, dir, progress, verified, detail}`、`verify_lock` 互斥、`set_toolchain_{ready, pending, corrupt, progress, missing}`、`ensure_toolchain_ready` 四态分支；`boot.rs`：`check_toolchain(_with)` 改 async、`verify_toolchain(_with)`、`PROGRESS_INTERVAL = 100 ms`；`notices.rs`：`include_str!` 内嵌清单 + `OnceLock` 解析一次，`ThirdPartyNotices` 加 `toolchain / rust / npm` 三组；`Cargo.toml` 加 `sha2` / `hex` | `tests/toolchain.rs` 8、`tests/account.rs` +6、单元 +5（toolchain 2、notices 3）；crate 共 95 |
| `apps/desktop` 命令 | 29 → 32：`rename_user` / `delete_user` / `verify_toolchain`（参数平铺，只透传）；`setup` 后台任务改为 `check_toolchain → emit → 仍在 Checking 则 verify_toolchain → emit`（两次都经 `toolchain-status` 事件） | `tests/dto.rs` 22 → 26 |
| `frontend` | `types.ts`：`ToolchainState` 加 `"corrupt"`，新 `ToolchainProgress` / `IntegrityRecord` / `FileSizeMismatch` / `ToolchainIntegrityDetail`、`NoticeEntry` / `NoticeGroup`、`ThirdPartyNotices` 三数组；网关 `UserGateway.rename / delete`、`BootGateway.verifyToolchain`；`bootStore.renameUser / deleteUser`（`renameUser` 只在目标是当前用户时替换 `displayName`，`sessionId` 不变、不触发 `Root` 重置）；`DisplayNameField`（建档 / 重命名共用）；`UserMenu` 行内重命名表单 + 两步删除确认；`SettingsPage`：`ToolchainSection`（状态 / 目录 / 进度条 / 校验记录 / 重新校验 / 失败明细前 20 条 / 修复指引）、`NoticeGroupList`（每组 50 条折叠 + 「显示全部」）、关于区加 `data-settings-section="about"`；`ResultPanel` 损坏态提示「修复方法见设置 → 工具链」 | Vitest 70 → 71 |
| E2E / 冒烟 / CI | E2E 19 → 24（`user-switch.spec` +2、新 `toolchain.spec` 2、新 `notices.spec` 1；mock 加 `rename_user` / `delete_user` / `verify_toolchain`、`NOTICES_ENTRIES`、场景 `toolchain-corrupt`）；冒烟 70 → 76；CI Windows job 加 `fetch-toolchain verify` 与 `gen-notices --check` | §5 |
| 文档 | SRS 7.9 两行 + TBD-23、架构 §11.4 / §14.3 / §16.1 / §22.1、`CLAUDE.md`、本报告；`phase-1-report.md` 三处「尚未提交」改为提交号 | |

## 2. 验收标准对照

| 条目 | 状态 | 证据 |
|---|---|---|
| USR-006 重命名 / 删除档案（P1） | ✓ | 重命名：`rename_user_keeps_id_session_and_order`、`rename_user_rejects_invalid_name_without_writing`、`rename_user_unknown_user_is_content_not_found`、storage `rename_user_updates_name_keeps_id_created_at_and_order`；E2E「重命名档案：当前用户头部即更新、非当前档案列表更新、会话不变；非法名由后端拒绝」；冒烟「重命名非当前档案：列表显示新名字、顶栏不变」。删除：`delete_user_removes_everything_and_keeps_current_session`、`delete_user_blocked_for_current_or_last_profile_without_writing`、`delete_user_blocked_while_judge_active`、storage `delete_user_removes_everything_and_cleans_dirs` / `delete_user_without_dirs_reports_true` / `foreign_key_cascades_on_user_delete`；DTO `user_delete_blocked_detail_shape`；E2E「删除档案：一步取消不改、两次确认后列表减少且会话不变；当前 / 最后一个 / 判题中不可删」；冒烟 2 项 |
| INS-003 安装自检三段 | ✓ | (a)：`first_start_checks_then_verifies_ready_and_reopen_hits_cache`、`key_file_damage_is_corrupt_at_startup`、`missing_or_invalid_manifest_is_corrupt_with_stage_manifest`、单元 `fixture_manifest_parses_with_pinned_fingerprint_and_key_files` / `key_files_check_passes_then_catches_missing_and_size`；(b)：`same_size_tamper_is_caught_by_full_verify_and_blocks_judging`、`shutdown_gate_aborts_full_verify_without_writing_cache`、fetch-toolchain `verify_passes_on_intact_tree_and_reports_every_kind_of_damage`；(c)：`manifest_change_after_ready_is_detected_before_judging`、`ready_toolchain_passes_precheck_and_starts_judging`；`boot_context_carries_current_toolchain_snapshot`；DTO `toolchain_status_shapes_for_progress_verified_and_corrupt` / `toolchain_integrity_detail_full_shape`；E2E `toolchain.spec` 2；冒烟 2；真实工具链副本篡改一字节见 §5.3 |
| INS-006 / NFR-PKG-003 全量许可清单 | ✓ | gen-notices 7 项（`rust_entries_skip_workspace_members_dedupe_and_point_to_crates_io`、`npm_entries_skip_root_and_links_and_keep_aliased_real_names`、`toolchain_entries_keep_lock_license_verbatim`、`build_is_deterministic_and_reports_missing_licenses`、`overrides_fill_missing_licenses_and_reject_stale_entries`、`sha256_known_vector`、`missing_licenses_lists_every_group`）；application `embedded_notices_parse`、`embedded_entries_have_license`、`notice_entry_defaults_omitted_optional_fields`、`notices_text_lists_gcc_package`（真实工具链）；DTO `notice_entry_shape`；`cargo run -p gen-notices -- --check` 退出码 0；E2E `notices.spec`；冒烟 2 项 |
| 日志总大小上限（架构 §14.3） | ✓ | `sweep_keeps_newest_files_up_to_max`、`sweep_enforces_total_cap_oldest_first`、`sweep_ignores_foreign_files_and_dirs`、`sweep_on_missing_dir_is_error` |
| 错误码闭集不变（SRS 7.9） | ✓ | 仍是 21 码：`USER_DELETE_BLOCKED{reason: current-user \| last-profile}`、`USER_SWITCH_BLOCKED{reason: judge-active}`（删除复用）、`TOOLCHAIN_UNAVAILABLE{state: missing \| verifying}`、`TOOLCHAIN_INTEGRITY_FAILED{detail}`、`CONTENT_NOT_FOUND{userId}`、`INTERNAL_ERROR{reason: invalid-display-name}` |

### 测试落点

| 层 | 用例（节选） |
|---|---|
| application `tests/toolchain.rs`（8） | 首启：`Checking` → `verify_toolchain` → `Ready` 带校验记录，重开直接命中缓存；同大小篡改只被 (b) 抓到（(a) 级仍过）且 `start_judge` → `TOOLCHAIN_INTEGRITY_FAILED{stage: full}`；关键文件损坏启动即 `Corrupt{stage: key-files}`；清单缺失 / 损坏 → `Corrupt{stage: manifest, reason: missing \| invalid}`；`Ready` 后改清单 → 判题前 `precheck` 报 `manifest-changed` 并把状态置 `Corrupt`；关闸中止不写缓存；`Ready` 过 `precheck` 正常判题；`BootContext.toolchain` 带当前快照 |
| application `tests/account.rs`（+6） | 重命名：保 id / 会话 / 列表顺序，`created_at` 不变；非法名 `INTERNAL_ERROR{invalid-display-name}` 不写；未知 `CONTENT_NOT_FOUND{userId}`。删除：带进度与代码的档案连同目录消失、当前会话仍可用；当前 / 最后一个 → `USER_DELETE_BLOCKED{reason}` 且数据不动；判题中 → `USER_SWITCH_BLOCKED{judge-active}` |
| storage（+4） | `rename_user_updates_name_keeps_id_created_at_and_order`、`delete_user_removes_everything_and_cleans_dirs`、`delete_user_without_dirs_reports_true`、`toolchain_integrity_round_trip` |
| fetch-toolchain（+5） | `builds_the_same_manifest_as_the_fixture`、`fixture_fingerprint_is_pinned`、`verify_passes_on_intact_tree_and_reports_every_kind_of_damage`、`load_rejects_inconsistent_manifest`、`verify_treats_non_file_as_unreadable` |
| gen-notices（7） | 见上；夹具 `tests/fixtures/notices/`（精简的 metadata / `package-lock.json` / `toolchain.lock.json` 样例 + 覆盖示例，约定见 `tests/fixtures/README.md`） |
| 桌面 DTO（+4）/ logging（4） | `notice_entry_shape`（`license / licenseFile / repository` 为 `None` → `null`）、`user_delete_blocked_detail_shape`、`toolchain_status_shapes_for_progress_verified_and_corrupt`（`progress / verified / detail` 为 `None` → `null`，corrupt 带 `detail`）、`toolchain_integrity_detail_full_shape` |
| Vitest（+1） | `local-gateway.test.ts` 的 `get_third_party_notices` 夹具补三组；其余是类型层面的改动 |
| Playwright（+5） | `user-switch.spec` 2：重命名（当前用户头部即更新、非当前列表更新、会话不变、非法名后端拒绝）；删除（一步取消不改、两次确认后列表减少且会话不变、当前 / 最后一个 / 判题中不可删）。`toolchain.spec` 2：损坏态禁用运行 / 提交并指向设置页、明细四类 + 修复指引、未修复时重新校验仍损坏；手动校验进度条随事件推进、校验中后端拒绝判题、通过后显示校验记录并恢复判题。`notices.spec` 1：三组计数、50 条折叠、来源不是链接、许可全文不可用时三组仍在 |

## 3. 冻结决策（D16–D22）

1. **删除是物理删除（D16）**：单事务逐表显式删并计数（不只依赖 `ON DELETE CASCADE`），提交后删代码与临时目录，尽力而为、失败只 `warn`。不轮换会话：当前用户与 `sessionId` 都不变。只允许删**非当前**档案、至少保留一个（`USER_DELETE_BLOCKED{reason: current-user | last-profile}`，不可重试）；「判题进行中」复用 `USER_SWITCH_BLOCKED{reason: judge-active}`（取消后可重试）。重命名允许改任意档案（USR-007 没有权限概念），只改 `display_name` / `updated_at`。
2. **`delete_user` 取协调区写锁（D17）**：与 `switch_user` 的 `exists → set_current` 互斥，且 `ensure_judge_idle` 与 `start_judge` 的读锁原子；`rename_user` 只取读锁（不触碰判题与当前用户）。锁顺序仍是 `gate → coordination → session → 各服务内部锁`。
3. **`files.json` 放 `.toolchain/`，指纹只与内容有关（D18）**：与 `report.json` / `licenses.txt` 同层，`ucrt64/` 自身不含清单，校验对象与清单互不干扰；`files` 用 `BTreeMap`，指纹 = SHA-256(按 key 字节序拼接的 `"{path}\0{sha256}\n"`)，同一份 lock 裁出的工具链在任何机器上指纹相同，`generatedAt` 不进指纹。fetch-toolchain 与 application 两侧同形结构，靠共用夹具 `tests/fixtures/toolchain-files/minimal/` 固定；清单外多出的文件只提示数量不报错。
4. **严格模式 + 缓存（D19）**：(b) 级未通过前不 `Ready`，`start_judge` 返回 `TOOLCHAIN_UNAVAILABLE{state: verifying}`；校验在后台 `spawn_blocking` 跑，不阻塞首屏。缓存键三元组 = 应用版本 + `lock_sha256` + 清单指纹，存 `app_settings` 一条 KV；命中直接 `Ready`（实测 4–33 ms），未命中自动跑 (b)。每次判题前 (c) `precheck` 重读清单算指纹比对，不符 → `Corrupt{stage: manifest-changed}` 并拒绝本次判题。
5. **`Corrupt` 保留目录、手动校验可恢复（D20）**：四态 `Checking / Ready / Missing / Corrupt`；`Corrupt` 仍带 `dir`，设置页「重新校验完整性」跑同一套 (a)+(b)（`verify_lock` 互斥；期间回到 `Checking` 带字节进度，≥ 100 ms 节流；关闸中止不写缓存）；失败明细四表各截 50 条 + `truncated`。清单缺失 / 损坏 / 根目录名不符也是 `Corrupt{stage: manifest}`，不是 `Missing`（`Missing` 只表示没找到目录）。
6. **日志总量靠启动期清扫（D21）**：`tracing-appender` 0.2 没有按大小轮转；`sweep_logs` 在建 appender 之前跑（appender 会立刻打开当天文件），只认 `clearner.log.YYYY-MM-DD` 普通文件，从最旧删到「份数 ≤ 7 ∧ 总量 ≤ 32 MiB」；删除失败即停并 `warn`，不阻止启动。一次长会话内超过上限不会被清（下次启动才清），记录为已知边界。
7. **许可清单是结构化 JSON、编译期内嵌（D22）**：`cargo run -p gen-notices -- --check` 在 CI 拦漂移；`generatedFrom` 用三个 lock 的 SHA-256 代替时间戳，输出确定性；同一包不同版本是两条；`license` 缺失且无 `license_file` → `null`，`--check` 失败。`include_str!` 内嵌进 exe（+160 kB 原文），安装包不用另带文件；解析失败只 `error!` + 空组，不 panic、不返回错误（与 `licenses.txt` 同一原则）。许可**全文**不在 INS-006 字面内 → TBD-23。

## 4. TBD 逐项

| TBD | 状态 | 说明 |
|---|---|---|
| TBD-08 安装包 / WebView2 / `content/` 布局 | 仍开放 | 2(b)；`files.json` 随安装包分发时的位置届时复核（现在与 `licenses.txt` 同层） |
| TBD-19 代码签名 | 仍开放 | 用户 2026-12-30 决定：到打包子阶段（2(b)）再定 |
| TBD-23 Rust / npm 许可全文（新） | 开放 | 2(a) 只内嵌包级 SPDX / 来源清单（NFR-PKG-003 的「清单」）；全文随安装包分发，留 2(b) |
| TBD-20 首屏体积与冷启动 | 部分关闭 | 2(a) 复测见 §5.1、§5.2：首屏 ≈ 636.12 kB / ≈ 208.1 kB gzip（+1 kB），热态 ×5 1048–1205 ms（一次 3191 ms 离群）；(b) 级校验在后台约 1.5 s 完成，不进首屏路径 |
| 0(b) 遗留人工项 | 仍开放 | 见 `phase-0b-report.md` §8 |

## 5. 实测数据

### 5.1 体积（TBD-20；`npm run build`，括号内为 1c）

| 项 | 原始 | gzip | 说明 |
|---|---:|---:|---|
| `index-*.js` | 629.64 kB（628.74） | 205.57 kB（205.28） | 新类型与网关方法 |
| `LearningPathPage-*.js` + `ProblemLink-*.js` | 5.82 + 0.66 kB | ≈ 2.16 + 0.39 kB | 不变 |
| `SettingsPage-*.js` | 49.34 kB（44.08） | — | 工具链区 + 许可分组 |
| `UserMenu-*.js` | 84.83 kB（81.77） | 26.23 kB（25.05） | 行内重命名 / 删除确认 |
| `WorkspacePage-*.js` | 521.36 kB（521.16） | 170.31 kB（170.24） | |
| `index-*.css` | 14.92 kB（13.94） | — | |
| **首屏（入口 + 学习路径 + ProblemLink）** | **≈ 636.12 kB**（635.21） | **≈ 208.1 kB**（207.83） | |
| `dist` 合计 | 1 583 600 B（1 573 203） | — | 20 个文件 |
| `clearner.exe` release（内嵌资产） | 17.71 MB（17 710 592 B；1c 17.13 MB） | — | 增量 = 内嵌许可清单 159 764 B + 自检 / 档案逻辑 |
| `clearner.exe` debug | 24.99 MB（24 996 864 B；1c 24.43 MB） | — | |

### 5.2 工具链自检耗时（INS-003；隔离数据目录 `target/perf-tc-<profile>`，`Start-Process` 直接启动）

(a) 级 = 「setup 完成」→「GCC 工具链已定位 / 校验缓存命中」的日志时间差；(b) 级 = 「完整性校验通过」行自带的 `elapsed_ms`（1910 个文件、171 018 102 B ≈ 163.1 MiB）。

| 构建 | 启动 | `setup` 完成 | (a) 级 | (b) 级全量 SHA-256 | 进程启动 → 校验通过 |
|---|---|---:|---:|---:|---:|
| release | 首启（无缓存） | 629 ms | 4 ms | **1504 ms** | 1576 ms |
| release | 二次启动（缓存命中） | 585 ms | 6 ms | — | — |
| debug | 首启（无缓存） | 1571 ms | 16 ms | 10 696 ms | 11 805 ms |
| debug | 二次启动（缓存命中） | 556 ms | 33 ms | — | — |

debug 构建的 `sha2` 没有优化，(b) 级慢 7 倍，只影响开发态（dev 冒烟里等「工具链就绪徽标」最久约 3.8 s）；release 约 108 MB/s。设置页「重新校验完整性」在冒烟里实测 release 1460 ms、dev 10 755 ms（进度条可见、期间 `Checking`）。热态启动 ×5（release，种子库含校验缓存，5 次都命中）：进程 → `learning-path-ready` **1048 / 1127 / 1102 / 1205 / 3191 ms**，页面 → 首屏 **544 / 524 / 522 / 558 / 1701 ms**，`setup` 482–645 ms（第 5 次 1498 ms 为离群值），窗口句柄 51–115 ms，五次均 `exit 0`、`clean=true`。与 1c（1056–1131 / 493–563）持平：(b) 级校验不在首屏路径上，校验通过时首屏早已就绪。

### 5.3 真实工具链副本篡改（人工，2026-12-30）

把 `.toolchain/` 的 `ucrt64/` + `files.json` / `licenses.txt` / `report.json` 复制到 `target/tamper-toolchain/`，对 `ucrt64/include/stdio.h` 中间一个字节取反（60 460 B，大小不变），`CLEARNER_TOOLCHAIN_DIR` 指向副本，release exe + 全新数据目录：(a) 级通过（关键文件正常）→ **1473 ms** 后 `GCC 工具链完整性校验未通过 … stage=full problems=1 truncated=false`，状态 `Corrupt`；`WM_CLOSE` 后关闭握手 `clean=true`。UI 侧（运行 / 提交禁用、四类明细、修复指引、重新校验仍损坏）由 E2E `toolchain.spec` 固定，application 集成测试 `same_size_tamper_is_caught_by_full_verify_and_blocks_judging` 用夹具工具链固定同一语义。测完副本已删除。

### 5.4 全量回归（2026-12-30）

| 验证 | 结果 |
|---|---|
| `cargo test --workspace --locked` | **361 项通过**，无跳过（judge-core 69、quiz-core 22、storage 39、content 26、content-lint 25、judge-windows 26、judge-cli 3、application 95 = `application.rs` 27 + `account` 14 + `quiz` 17 + `toolchain` 8 + 单元 29、clearner-desktop 30 = DTO 26 + logging 4、fetch-toolchain 19、gen-notices 7；含 `real_toolchain_judges_sum_two_numbers`、lint `*_with_toolchain` 与 matrix 的真实 GCC）；1c 基线 314 |
| `judge-cli selftest` / `content-lint --profile coverage` | 26/26；①–⑨ PASS（36 / 36 / 33），退出码 0 |
| `cargo fmt --all --check` / `cargo clippy … -D warnings` | 通过、零警告 |
| Linux 预演 | `cargo check --locked -p judge-core -p quiz-core --target x86_64-unknown-linux-gnu` 与 `cargo check --workspace --exclude clearner-desktop --locked` 通过 |
| `cargo run -p fetch-toolchain -- verify` | 1910 个文件全部一致（`fetch` 命中包缓存重跑后产出 `files.json`） |
| `cargo run -p gen-notices -- --check` | 「清单与入库文件一致：工具链 19 / Rust 385 / npm 411」，退出码 0 |
| 前端 typecheck / Vitest / build / `check:offline` | 通过（含 `e2e/tsconfig.json`）、**13 文件 71 项**、构建通过（§5.1）、dist 1 html / 1 css / 18 js，无远程资源与 mock 哨兵 |
| Playwright E2E（`npm run test:e2e`） | **24/24**（Chromium）：quiz 7、user-switch 6、clear-progress 3、judge-flow 4、summary 1、toolchain 2、notices 1 |
| dev exe + Vite 冒烟 | **76/76**（§5.5；首轮 75/76 抓出 `.settings-info` 选择器歧义，修复后重跑） |
| release exe（内嵌资产）冒烟 | **76/76**；从 `target/release/` 向上找到仓库 `content/` |

### 5.5 冒烟清单（`frontend/scripts/smoke.mjs`，76 项）

1c 的 70 项编号不变（见 `phase-1-report.md` §5.5），2(a) 新增 6 项：用户菜单段（原 42–45 之后）「重命名非当前档案：列表显示新名字、顶栏不变」、「删除档案：第一次确认取消后列表不变」、「删除档案：两次确认后列表回到 1 个、顶栏不变」；设置页段「第三方许可：工具链 / Rust / npm 三组结构化清单都有条目（INS-006）」（计数 `{"toolchain":19,"rust":385,"npm":411}` 进详情）、「工具链区显示就绪与校验记录（INS-003）」（1910 个文件 · 163.1 MB）、「手动重新校验：进度可见且回到就绪（INS-003）」。第 77 个 `check(` 调用点是 `catch` 里的「冒烟流程异常中断」，只在失败时出现，不计入总数。

运行记录（2026-12-30）：dev 76/76、release 76/76（内嵌资产）。首轮 dev 75/76：「设置页只读信息显示当前用户与数据目录」读到的 `dl.settings-info` 是新工具链区的（同一个类名、文档序更前），断言失败；修复 = 关于区加 `data-settings-section="about"`，冒烟改用 `[data-settings-section="about"] .settings-info`。

## 6. 实现要点（2(a) 踩到的坑）

1. **`cargo metadata` 的 JSON 是 snake_case**：`CargoPackage` 套了 `rename_all = "camelCase"` 后 `license_file` 永远是 `None`，测试里 `licenseFile` 全丢；不要套。
2. **同一包不同版本是两条许可条目**（`string-width 0.1.7` 与 `0.2.x` 并存）：`BTreeSet<NoticeEntry>` 的 `Ord` 字段顺序 (name, version, license, source, licenseFile, repository)，测试断言「名字唯一」会错，要去重键 `(name, version)`。
3. **`sweep_logs` 必须在建 appender 之前**：appender 构造时就打开当天文件，之后再删会因句柄占用失败；只在 `removed` 非空时记「日志清扫」。
4. **`JudgeManager` 的四态要能来回**：手动校验时状态可能已是 `Ready`，先回到 `Checking`（带进度）再按结果置 `Ready / Corrupt`；`verify_lock` 让「启动期自动校验」与「手动校验」互斥；关闸中止不改状态、不写缓存。`precheck` 在 `start_judge` 的协调区读锁内同步跑（重读 1910 条清单 + 指纹，实测 4–33 ms）。
5. **`Corrupt{stage: manifest}` 不是 `Missing`**：清单是工具链的一部分，缺清单意味着安装不完整，错误码用 `TOOLCHAIN_INTEGRITY_FAILED`，`TOOLCHAIN_UNAVAILABLE` 的 `detail` 只有 `state: missing | verifying`。
6. **DTO `Option` → `null` 两套规则**：内嵌清单文件对 `licenseFile` / `repository` 用 `skip_serializing_if`（没有就不写键），解析侧 `#[serde(default)]`；命令 DTO 仍是 `T | null`。
7. **clippy**：`Option::map_or_else` 默认 → `unwrap_or_else`；`zip` 迭代器上调 `.position` 要先 `let mut`。
8. **冒烟选择器歧义**：两个 `dl.settings-info`（工具链区、关于区）→ `find` 取文档序第一个；稳定钩子要限定到 `data-settings-section`。
9. **测量脚本**：同一天的日志是追加写，第二次启动的解析必须按启动前的行数切片，否则读到上一次的 `setup 完成` / 「校验通过」行；首次启动 `logs/` 尚不存在要在轮询内解析（1c 已记）。
10. **PowerShell 5.1 的无 BOM `.ps1` 按 GBK 解析**：`target/` 下的测量脚本只写 ASCII，中文日志用 `\uXXXX` 正则转义匹配。

## 7. 与计划的偏差

| 计划 | 实际 | 原因 |
|---|---|---|
| `judge.rs` 单元两例（`Checking` / `Corrupt` 下 `start`） | 未单独写；由 `tests/toolchain.rs` 的 `same_size_tamper…` / `shutdown_gate…` 与 E2E 覆盖 | 集成测试走的是同一套真实门禁 |
| `ToolchainGateway.verify()` | `BootGateway.verifyToolchain` | 工具链状态本就在 `bootStore`，不为一个方法新建 store |
| `check_toolchain` / `verify_toolchain` 直接读环境 | 另有 `_with` 变体注入定位结果 | 测试用临时副本，不改进程级环境变量 |
| 清单缺失 / 损坏 → `TOOLCHAIN_UNAVAILABLE{stage: manifest}` | `Corrupt{stage: manifest, reason: missing \| invalid \| root-mismatch}` + `TOOLCHAIN_INTEGRITY_FAILED` | 错误码闭集不改；`TOOLCHAIN_UNAVAILABLE` 的 detail 只有 `state` |
| `VerifyReport{missing, size_mismatch, hash_mismatch}` | 加 `unreadable`（存在但打不开 / 读中途失败 / 不是普通文件）与 `extra`（只提示） | 「缺失」与「无法读取」的修复方法不同 |
| 失败明细各截 50 条 | 一致；前端列表再截 20 条（`INTEGRITY_LIST_LIMIT`） | UI 可读 |
| 冒烟 72 → 74 → 75 | 76 | 「工具链区显示就绪与校验记录」与「手动重新校验」分成两项断言 |
| 来源字段 | npm 一律 `https://www.npmjs.com/package/<name>/v/<version>`（`package-lock.json` v3 没有 `repository`）；Rust 用 `cargo metadata` 的 `repository`（384 / 385 有）；工具链用 `https://packages.msys2.org/package/<包名>` | 来源页只是文字，不是链接（架构 §13.3 同一原则） |
| `licenseFile` / `repository` | 文件里没有就不写键，DTO 为 `null` | 文件紧凑，DTO 与其它 `Option` 一致 |
| 首屏 | `SettingsPage` +5.3 kB、`UserMenu` +3.1 kB，都是懒加载分包；入口 +0.9 kB | |
| 发布态冒烟 75/75 | 76/76 | 见上 |

## 8. 遗留与人工项

| 项 | 说明 | 何时 |
|---|---|---|
| 人工走一遍 2(a) 流程 | 用户菜单：重命名当前 / 非当前档案（顶栏与列表即时更新）、删除的两步确认文案（代码、进度、成绩、设置一并删除，不可恢复）、当前档案没有「删除」、判题中「删除」禁用并有提示；设置页：工具链区校验记录、「重新校验完整性」看进度条、三组许可清单展开 50 条以上 | 本机人工 |
| 开机后首次冷启动 ×5（含 (b) 级校验） | 本机 SSD 热态 (b) 级 1.5 s；HDD / 杀软实时扫描下首启未测 | 本机人工 |
| 标准账户 / 干净 VM 实测、稳定性 ≥ 100 次混合提交 | 2(c) | 2(c) |
| `main` 领先 origin 的提交未 push | CI 尚未在阶段 1(c) / 2(a) 代码上跑过（含新增的 `fetch-toolchain verify` 与 `gen-notices --check` 两步） | 用户决定 |
| 阅读位置「重开不恢复」 | 1c 遗留，待用户复述 | 待用户复述 |
| TBD-23 许可全文 | 包级清单已内嵌；全文随安装包 | 2(b) |
| 日志上限只在启动期生效 | 一次长会话内超过 32 MiB 不会被清（当天文件也计入） | 记录 |

## 9. 下一步

**2(b) 打包**：安装器与 WebView2 分发方案落地（TBD-08）、`content/` 与 `.toolchain/files.json` 在安装布局下的定位候选、代码签名（TBD-19）、许可全文（TBD-23）。**2(c) 验证**：稳定性测试（≥ 100 次混合提交）、标准账户 / 干净 VM 实测、开机后首次冷启动。
