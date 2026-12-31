# 阶段 2(a) 应用层补全 + 阶段 2(b) 打包 — 实施报告

> 状态：**阶段 2(a) / 2(b) 已提交并 push（2(a) `65a5337..103dce9` 七个提交 + `075f955`；2(b) `6758588..d253096` 九个提交；CI 修复 `403c5a8` / `86e3e1f` / `413e52f` / `0021ea8`；HEAD == `origin/main`，2026-12-31）。CI run 52903036825（`0021ea8`）三个 job 全绿；2(c) 自动化与 TBD-12 实验见 §11（人工项清单 §11.5）。**2(a) 范围：USR-006 重命名 / 删除档案、INS-003 工具链三段自检、INS-006 Rust / npm 全量许可清单、日志总大小上限、文档漂移修正。2(a) **不在范围**：安装包 / WebView2 / `content/` 安装布局（TBD-08）、代码签名（TBD-19）、许可全文（TBD-23）——三项由 2(b) 处理（§10）；稳定性 ≥ 100 次与标准账户 / 干净 VM 实测留 2(c)。结构沿用 `phase-1-report.md`，决策编号接 1(c) 的 D15（2(a) D16–D22，2(b) D23–D32）。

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
| TBD-08 安装包 / WebView2 / `content/` 布局 | 2(b) 关闭 | 见 §10.4：NSIS + 固定运行时随包；`files.json` 随安装包在 `<INSTDIR>\.toolchain\` 与 `licenses.txt` 同层，运行期定位零改动 |
| TBD-19 代码签名 | 仍开放 | 2(b) 决定暂不签名、预留配置（§10.3 D26）；证书由用户提供时开启 |
| TBD-23 Rust / npm 许可全文（新） | 2(b) 关闭 | 见 §10.4：`license-texts.json` 四组全文编译期内嵌 |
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
| 标准账户 / 干净 VM 实测 | 2(c) 人工项，见 §11.5；2(b) 的安装走查只在开发机（非提权进程）做过，见 §10.8。稳定性 ≥ 100 次混合提交已自动化（§11.2 / §11.3） | 2(c) |
| CI Windows job 失败 | 2(a) 已 push（`65a5337..103dce9` + `075f955`）。GitHub Actions 运行 52693915018（`103dce9`）/ 52716971623（`075f955`）：Linux 与 E2E 两个 job 通过，Windows job 停在「工具链自检（`fetch-toolchain probe`：含空格 / 中文临时目录编译运行 hello world）」步骤，其后的 `verify` / `cargo test --workspace` / `gen-notices --check` / selftest / content-lint 在 CI 上尚未跑到；本机同一步骤通过。日志需要 GitHub 登录才能下载；**2(b) 已在本机复现并定位**（runner 的 ANSI 代码页 1252 表示不了中文，GCC 的 TEMP/TMP 路径变成 `?`），probe 与 spike 改为代码页不能表示中文时退到 ASCII TEMP 并打印跳过，见 §10.6 第 14 条与 §10.8；后续 run 52891970826 的 probe 已过，第 12 步失败的两个根因（CRLF checkout、夹具被 `.gitignore` 吃掉）见第 15 / 16 条，run 52898825786 的第三个根因（fetch-toolchain 单测的 ACP=936 假设）见第 17 条；**run 52903036825（`0021ea8`）三个 job 全部通过——main 上首次全绿**，Windows job 第 1–15 步全部执行 | 已关闭（run 52903036825） |
| 阅读位置「重开不恢复」 | 1c 遗留，待用户复述 | 待用户复述 |
| TBD-23 许可全文 | 2(b) 关闭，见 §10 | — |
| 日志上限只在启动期生效 | 一次长会话内超过 32 MiB 不会被清（当天文件也计入） | 记录 |

## 9. 下一步

**2(c) 验证**：稳定性 ≥ 100 次混合提交已自动化并实测（§11.2 / §11.3）；TBD-12 实验结论与 **D33 轻量修法（明确诊断 + 路径指引）**见 §11.4。剩余均为人工项：标准账户 / 干净 VM（含断网）实测安装 / 卸载 / 数据目录、开机后首次冷启动、`release.yml` 首跑（清单见 §11.5）；代码签名（TBD-19）在用户决定提供证书时开启（§10.3 D26）。2(b) 的打包与安装走查见 §10。

## 10. 阶段 2(b)：安装包 / 固定版 WebView2 / 许可全文

### 10.1 范围与产出

范围（2026-12-30 用户决定）：D-A 不签名、预留配置；D-B 数据目录改为 `%LOCALAPPDATA%\com.clearner.desktop`；D-C 许可全文编译期内嵌；D-D 新增 `release.yml`。不在范围：标准账户 / 干净 VM / 断网实测、稳定性 ≥ 100 次（2(c)）。

| 层 | 产出 | 规模 |
|---|---|---|
| `crates/application/src/paths.rs` | `APP_DIR_NAME = "com.clearner.desktop"`（== `tauri.conf.json` 的 `identifier` == NSIS `${BUNDLEID}`；改名 = 换数据目录，无迁移——没有已发布用户）；`CLEARNER_DATA_DIR` 为相对路径 → `INTERNAL_ERROR{data-dir-not-absolute}` | 单元 +3（`override_must_be_absolute`、`absolute_override_is_returned_verbatim`、`default_dir_name_is_the_bundle_identifier`） |
| `apps/desktop/tests/data_dir.rs`（新） | `include_str!` 读 `tauri.conf.json` 的 `identifier`，断言等于 `application::APP_DIR_NAME` 且是反向域名——把「标识符 = 数据目录名 = 卸载器删的目录」钉成会失败的测试 | 2 |
| `tools/fetch-webview2`（新 crate） | 子命令 `fetch`（按 `packaging/webview2.lock.json` 的 `urls` 顺序下载到 `<dest>/cache/`，流式 SHA-256 + 字节数核对 + `.part` 原子改名；`--cab` 用本地文件；`%SystemRoot%\System32\expand.exe -F:*` 解压到 staging；按标记 `msedgewebview2.exe` 广度优先定位**最浅**目录，整体改名到 `<dest>/EBWebView`）、`verify`（标记 exe 存在 + 文件数 / 字节数与 lock 的 `installed` 一致，不符退出码 1）、`info`、`hash --cab`；全局 `--lock / --dest / --timeout-secs`，默认 dest = `apps/desktop/src-tauri/.webview2`。定位 / HTTP / 哈希 / 原子写是对 `fetch-toolchain` 的有意复制，不共享 crate | 14 个单元测试（lock 4、main 3、http 2、expand 3、util 2；解压定位用 tempfile 构造假目录树，不下载、不调 `expand.exe`） |
| `packaging/webview2.lock.json` + `packaging/webview2-license.txt` | 159.0.4402.78 x64：`.cab` 437 108 272 B、SHA-256 `d54077f5…0682a`（`hash --cab` 实测）；`installed {fileCount: 258, totalBytes: 984 237 682}`（`verify` 实测）；`markerExe` / `targetDir` / `downloadPage` / `versionsApi` / `licenseSource`。许可文件是官方「Microsoft Edge WebView2 Runtime (Fixed Version) license terms」全文（en-us，`licenseSource` 记两个语言链接），UTF-8 无 BOM + LF | `.gitignore` 加 `/apps/desktop/src-tauri/.webview2/` |
| `tools/fetch-toolchain/src/probe.rs`（计划外，CI 修复） | `system_acp()`（`reg.exe query HKLM\…\Nls\CodePage /v ACP`，`unsafe_code = "forbid"` 下不能调 `GetACP`）→ 代码页不能表示中文（1252 等）时编译期 TEMP/TMP 退到 ASCII 目录，cwd / 源码 / `hello.exe` 仍在中文目录；`ProbeReport{compile_tmp_dir, skipped_non_ascii_tmp}`，CLI 打印「跳过（非 ASCII TEMP 未验证，跳过不等于验证通过）」；`run_probe_with(toolchain, layout, acp)` 供测试注入；读不到代码页按能表示处理（严格路径不静默跳过）。`judge-windows` spike 的临时根同样判断（「判题 temp」→「judge temp」） | 单元 +4 → crate 23：`parses_acp_from_reg_query_output`、`only_chinese_code_pages_encode_the_probe_dir`、`system_acp_reads_the_registry`、`probe_falls_back_to_ascii_tmp_only_when_acp_cannot_encode_chinese`（真实 gcc，ACP 1252 → ASCII TEMP 且记原因；936 / 未知 → 中文 TEMP） |
| `tools/gen-notices` | `Group::Webview2`（serde 小写 `webview2`，由 lock 产 1 条，`license` 空 → `bail!`）；新 `texts.rs`：`TextSource` / `LicenseTextsFile{schema: 1, generatedFrom（四个 lock 哈希 + `webview2LicenseSha256`）, toolchain/rust/npm/webview2: [TextRef{name, version, textId?}], texts: [LicenseTextFile{id, fileName, sha256, text}], withoutText: [{group, name, version, reason}]}`；`collect_texts`（候选 = `license_file` ∪ 目录下 `LICENSE* / LICENCE* / COPYING*` 普通文件，按名排序、多文件生成期拼接为一份，段首 `===== <文件名> =====`；工具链组 = `<ucrt64>/share/licenses/<包名>`（`gcc`、`gettext-runtime` 递归收集）；Rust 组 = `cargo metadata` 的 `manifest_path` 父目录；npm 组 = `frontend/<lock 的 packages 键>`；`String::from_utf8` 失败不 lossy → `not-utf8`；按 `sha256(text)` 去重，`id = <slug>-<sha256 前 8 位>`）；`--texts-out / --toolchain-dir / --toolchain-manifest / --node-modules`；`--check` 两份产物都逐字节比对 | 测试 7 → **18**（单元 2 → 7：lib +1 `webview2_entry_requires_license_in_lock`、`texts.rs` +4；集成 5 → 11，新增 `webview2_group_is_one_entry_from_lock_and_requires_license`、`webview2_license_missing_is_an_error_not_a_silent_gap`、`missing_reason_serializes_as_kebab_case`、`texts_collect_covers_npm_and_webview2_and_dedupes`、`texts_collect_dedupes_concats_and_records_why_text_is_missing`、`texts_render_is_deterministic_and_round_trips`）；夹具 `tests/fixtures/notices/license-tree/` + `webview2.lock.json` + `webview2-license.txt` |
| `packaging/third-party-notices.json` / `packaging/license-texts.json` | 清单 160 150 B，工具链 19 / Rust 385 / npm 411 / WebView2 1 条；全文 2 657 263 B，373 份去重文本服务 816 条引用，61 条 `withoutText`（npm `no-license-dir` 36、npm `no-license-file` 8、Rust `no-license-file` 11、工具链 `no-license-dir` 6） | 两份都入库，`--check` 守漂移 |
| `crates/application/src/notices.rs` | `include_str!("../../../packaging/license-texts.json")`（2.66 MB 原文进 exe）；`NoticeGroup`（手写 parse，未知 → `None`）、`LicenseText{textId, fileName, text}`、`license_text(group, name, version) -> Option<LicenseText>`，`OnceLock` 建 `(group, name, version) → text` 索引，**首次调用才解析**；`ThirdPartyNotices` 加 `webview2`（不加 `serde(default)`） | 单元 +4（`embedded_texts_parse_and_dedupes_by_content`、`license_text_returns_full_text_for_each_group`、`notice_group_parse_is_exact_lowercase`、`license_text_none_for_unknown_or_packages_without_text`） |
| `apps/desktop` | 命令 32 → 33：同步 `get_license_text(group, name, version) -> Option<LicenseText>`，不带 `user_context`、永不返回错误 | DTO +1 `license_text_shape`；`data_dir.rs` 2；`packaging.rs` 5（见 10.2）；crate 共 38 |
| `frontend` | `types.ts`：`NoticeGroup` 加 `"webview2"`、`LicenseText`、`ThirdPartyNotices.webview2`；`local-gateway.ts` `ProgressGateway.getLicenseText`（平铺 `call("get_license_text", {group, name, version})`）；`SettingsPage.tsx` 第四组「Microsoft Edge WebView2 固定版运行时」+ 每条 `button.notice-text-toggle[data-license-text][data-license-group][data-license-state="closed|loading|ready|missing|failed"][aria-expanded]` → `pre.license-text[data-license-text-body][data-text-id][data-file-name]` / `[data-license-text-missing]`；状态是组件内 `useState`，不建 store | Vitest 71（13 个文件，与 2(a) 持平：`local-gateway.test.ts` 的用例里加 `get_license_text` 调用、参数与夹具断言，不新增 `it`） |
| E2E / 冒烟 / CI | E2E 24 → 25（`notices.spec` +1「每条可按需查看许可全文：首次点击才加载、可收起、未收录只说明、同文本共用 textId」）；冒烟 76 → 77（三组计数 → 四组；新项「第三方许可：按需查看 gcc 许可全文（多文件拼接、可收起）」；窗口标题改为等待而非一次 `getTitle`，见 10.6 第 9 条）；`ci.yml` 只改 `gen-notices --check` 步骤名与注释（它现在同时比对全文，依赖 `npm ci` / `fetch` / `cargo test` 先跑）；新 `release.yml`（D30） | §10.5 |
| 打包 | `apps/desktop/src-tauri/tauri.packaging.conf.json`（overlay）、`nsis/SimpChinese.nsh`、`package.json` 的 `desktop:bundle`、`tests/packaging.rs` | 5 个测试 |
| 文档 | SRS V1.6（INS-001 / 005 / 006、DAT-006、NFR-PKG、TBD-04 / 08 / 19 / 23）、架构 V1.4（§7.4 / §8.1 / §16.1 / §18 / §19 / §22）、`CLAUDE.md`（2(b) 契约段）、`README.md`、本报告 | |

### 10.2 验收标准对照

| 条目 | 状态 | 证据 |
|---|---|---|
| NFR-PKG-001 完整离线安装包 | ✓ | 安装器与运行期都没有下载逻辑：内容包、工具链、WebView2 全部随包（2558 个文件 = 1 exe + 1 卸载器 + 385 内容 + 1910 `ucrt64` + 3 清单 + 258 运行时）；安装后首启日志 `内容包已加载 dir=<INSTDIR>\content`、`GCC 工具链完整性校验通过 file_count=1910`；断网实测留 2(c) |
| NFR-PKG-002 免管理员、不改 PATH | ✓ | `installMode: currentUser`；本机非提权启动安装器无 UAC，向导默认 `$INSTDIR = C:\Users\a\AppData\Local\Clearner`，注册表只写 `HKCU\…\Uninstall\Clearner`（`InstallLocation` / `UninstallString` / `EstimatedSize` 1 148 901 KiB）；标准账户实测留 2(c) |
| NFR-PKG-003 第三方许可 | ✓ | 四组清单 + 许可全文（373 份）；无全文的 61 条在设置页明确说明原因，不静默 |
| NFR-PKG-004 工具链版本与清单 | ✓ | `files.json` / `report.json` / `licenses.txt` 随包位于 `<INSTDIR>\.toolchain\`；设置页「1910 个文件 · 163.1 MB」+ 校验记录 |
| NFR-PKG-005 / TBD-04 体积 | ✓（基线 + 复核阈值） | 安装包 359 053 740 B（342.42 MiB）；安装后 1 176 475 670 B（1121.9 MiB），其中 WebView2 984 237 682 B（938.6 MiB）、工具链 171 018 102 B（163.1 MiB）、主程序 20 393 472 B（19.45 MiB）、内容包 0.4 MiB。WebView2 占安装后约 84%，体积主要由微软发版决定——用户 2026-12-31 决定不设硬性上限，NFR-PKG-005 改为「基线 + 复核阈值」（D32） |
| NFR-PKG-006 WebView2 离线 | ✓ | 固定运行时随包；安装后进程路径实测 `C:\Users\a\AppData\Local\Clearner\.webview2\EBWebView\msedgewebview2.exe`（7 个进程），不是系统 `EdgeWebView\Application` 下的运行时 |
| NFR-PKG-007 最小权限 | ✓（不变） | overlay 不改 `app.security` / capabilities |
| NFR-PKG-008 代码签名 | **✗ 未满足** | D26 不签名；`tests/packaging.rs` 断言 overlay 没有任何签名键位 |
| NFR-PKG-009 WebView2 方案 | ✓ | 固定运行时（D25），关闭 TBD-08 |
| INS-001 安装布局 | ✓ | `tests/packaging.rs::overlay_resources_match_the_install_layout` 钉住四条映射（`ucrt64/` 目标名不能改，`files.json` 的 `root` 必须仍是 `ucrt64`）；安装后 `$INSTDIR` 树与 §16.1 一致、**无** `.toolchain\cache` |
| INS-005 卸载 | ✓ | `nsis/SimpChinese.nsh` 只改 `deleteAppData` 文案「删除应用数据（全部档案的代码、进度、成绩、设置与日志）」；卸载器模板勾选后 `RmDir /r $APPDATA\${BUNDLEID}` 与 `$LOCALAPPDATA\${BUNDLEID}`（DAT-006）；本机走查见 10.5.2 |
| INS-006 许可全文（TBD-23 关闭） | ✓ | application 4 个单元测试、DTO `license_text_shape`、E2E、冒烟「按需查看 gcc 许可全文（copying-runtime-51de840a · 37 637 字符）」 |
| DAT-006 数据位置 | ✓ | 首启日志 `data_dir=C:\Users\a\AppData\Local\com.clearner.desktop`；`data_dir.rs` 两个测试 |

### 10.3 冻结决策（D23–D32）

1. **数据目录改名（D23）**：`%LOCALAPPDATA%\Clearner`（1(b) 起）→ `%LOCALAPPDATA%\com.clearner.desktop`，等于 tauri `identifier` / `app_local_data_dir()`（WebView2 用户数据 `EBWebView\` 已在此）和 NSIS `${BUNDLEID}`；否则 `currentUser` 默认 `$INSTDIR = %LOCALAPPDATA%\Clearner` 会把程序与数据混在一个目录、卸载器「删除应用数据」删不到数据。无迁移。
2. **打包 overlay + `desktop:bundle`（D24）**：基础 `tauri.conf.json` 保持 `bundle.active = false`（日常 `cargo build` 不复制 1 GB 资源）；`tauri.packaging.conf.json` 只含 `bundle` 段（资源五条映射、`fixedRuntime`、NSIS），不改标识符 / 版本 / 产品名 / 图标 / 构建钩子。
3. **固定版 WebView2 随包（D25，关闭 TBD-08）**：`webviewInstallMode: {type: fixedRuntime, path: ".webview2/EBWebView"}`——`path` 被 tauri-build 当作相对 `src-tauri` 的资源路径原样复制到 exe 旁，运行期 `exe_dir.join(path)` 设 `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER`，所以只能是纯相对名。运行时由 `fetch-webview2` 按 lock 下载、校验、解压，版本 159.0.4402.78 与本机 `msedgedriver` / 系统运行时一致（冒烟可复用）。
4. **不签名、预留配置（D26，TBD-19 开放）**：overlay 没有任何签名键位；加 `certificateThumbprint` / `digestAlgorithm: "sha256"` / `timestampUrl` 三行即可签 exe + 安装器 + 卸载器。SmartScreen 警告与杀软误报记入遗留。
5. **gen-notices 四组 + 全文（D27）**：`webview2.lock.json` 是第四个 lock；`license-texts.json` 与清单同一套 `generatedFrom` 哈希锚定，确定性输出（无时间戳、按 name 排序、按内容去重）；`withoutText.reason` 是闭集 `no-license-file | no-license-dir | not-utf8 | unreadable`。
6. **许可全文编译期内嵌 + `get_license_text`（D28）**：安装包不另带文件、改全文必须重新编译；2.66 MB JSON 用 `OnceLock` 在首次点击时解析一次，不进启动路径；命令同步、不带 `user_context`、永不返回错误（未知 / 未收录 → `null`，前端显示「未收录」说明）。
7. **NSIS 单语言 + 自定义语言文件只改 `deleteAppData`（D29）**：`languages: ["SimpChinese"]`、`displayLanguageSelector: false`（英文系统也中文，已知取舍）；`customLanguageFiles` 是整份替换，`nsis/SimpChinese.nsh` 是上游 tauri-cli 2.13.1 同名文件的复制，测试钉住 28 条 `LangString` 全在、只有 `deleteAppData` 文案不同且不含 `$`。
8. **`release.yml`（D30）**：`workflow_dispatch` + `v*` tag，只在 `windows-latest` 跑；不签名、不建 Release、不上传外部服务——产物作为 artifact 保留 14 天，附 `.sha256` 旁车与 `build-info.txt`（ref / commit / rustc / tauri_cli、安装包与安装后体积；超过 NFR-PKG-005 复核阈值时 `::warning::` 不失败，D32）。
9. **`installMode: currentUser`（D31）**：免管理员、无 UAC、`$INSTDIR = %LOCALAPPDATA%\<productName>`，注册表 HKCU；与 D23 配合实现「程序与数据分离」。
10. **体积按「实测基线 + 复核阈值」管理（D32，2026-12-31 用户决定，关闭 TBD-04）**：首版基线 安装包 342.42 MiB / 安装后 1121.9 MiB（WebView2 159.0.4402.78）。WebView2 占安装后约 84%、内置工具链 14.5%，应用自有部分不足 20 MiB——体积主要由微软发版决定，写成硬性「应」只会在运行时升级后逼着改 SRS 或钉旧版本（拿不到安全更新），所以 NFR-PKG-005 改为：**宜** ≤ 500 MiB（安装包）/ ≤ 2 GiB（安装后），超出时在升级 WebView2 / 工具链之前必须重新评估体积与分发方案。机制：`release.yml` 把安装包与安装后体积写进 `build-info.txt`（安装后 ≈ `target/release` 下 `clearner.exe` + `content/` + `.toolchain/` + `.webview2/` 之和，NSIS 生成的卸载器约 1 MiB 不计；该脚本在本机对打包副本跑过，得 1121.9 MiB，与安装后实测一致——注意 `Get-ChildItem -Recurse` 传文件路径会把该文件返回两次，`clearner.exe` 要单独取长度），超阈值打 `::warning::` 但不使构建失败——「不作未经验证的硬性承诺」的原则不变。备选「只记录不设阈值」（体积回归无人察觉）与「硬性上限 400 MiB / 1.3 GiB」（理由同上）未采纳。

### 10.4 TBD 逐项

| TBD | 状态 | 说明 |
|---|---|---|
| TBD-08 安装包 / WebView2 / `content/` 布局 | **关闭** | NSIS + 固定运行时随包（D25）；运行期定位零改动即覆盖安装布局（`<exe_dir>/content`、`walk_up` 找 `.toolchain/ucrt64`、清单在 `<工具链目录>/../files.json`）；安装 / 首启 / 卸载走查见 10.5.2 |
| TBD-19 代码签名 | 开放 | 暂不签名（D26）；最迟在阶段 3 首次安装验收前关闭 |
| TBD-23 许可全文 | **关闭** | 四组全文编译期内嵌（D27 / D28） |
| TBD-04 体积目标 | **关闭**（2026-12-31） | 实测 342.42 MiB / 1121.9 MiB（WebView2 占 84%）；用户采纳「基线 + 复核阈值」（D32）：不设硬性上限，NFR-PKG-005 改为宜 ≤ 500 MiB / ≤ 2 GiB，超出时升级 WebView2 / 工具链前重新评估；`release.yml` 写入体积并在超阈值时告警不失败 |

### 10.5 实测数据

#### 10.5.1 打包（本机，2026-12-30）

`cd frontend; npm run desktop:bundle`（= `tauri build --config src-tauri/tauri.packaging.conf.json -- --locked`）：

| 阶段 | 耗时 | 说明 |
|---|---:|---|
| `beforeBuildCommand`（`npm run build` = typecheck + vite） | ≈ 8 s | vite 本体 0.5 s |
| `cargo build --release --locked` | ≈ 51 s | 增量 |
| 资源复制 + `makensis` lzma 固态压缩 | ≈ 9 min | 2558 个文件 ≈ 1.1 GB；`makensis` 单线程 ≈ 300 s CPU |
| **合计** | **615 s** | 产物 `target/release/bundle/nsis/Clearner_0.1.0_x64-setup.exe` 359 053 740 B（342.42 MiB，压缩比 ≈ 3.3 : 1） |

`target/release/` 下同时留下资源副本（`content/` 0.4 MiB、`.toolchain/` 163.4 MiB、`.webview2/` 938.6 MiB）与 `clearner.exe` 20 393 472 B（内嵌 dist + 许可清单 160 kB + 全文 2.66 MB），≈ 1.1 GB 磁盘。NSIS 工具缓存在 `%LOCALAPPDATA%\tauri`：`nsis-3.13\`（tauri 2.13.1 的 `NSIS_CACHE_DIRECTORY`，磁盘上显示小写）与 `NSIS-plugins\nsis_tauri_utils-0.6.1\`；tauri 自己从 GitHub 下载在本机网络下超时（ureq 全局超时），改为经 `https://ghproxy.net/` 镜像下载 zip 后按哈希校验再放进去（NSIS zip SHA-1 `DB14F8AF…`、`NSIS.exe` SHA-1 `6D45D4E8…`；插件 zip SHA-256 `83AEDE92…`、`nsis_tauri_utils.dll` x86-unicode `FC918620…` / x86-ansi `F4987CF1…`）。CI 的 `release.yml` 由 runner 自己下载并缓存该目录。

#### 10.5.2 安装 / 首启 / 卸载走查（本机，2026-12-30，UI Automation + 真实鼠标点击驱动 NSIS 向导）

安装前把开发机残留的旧数据目录 `%LOCALAPPDATA%\Clearner`（1(c) 的 db / users / tmp / logs，0.47 MiB）改名为 `Clearner.dev-data-backup-20261230`——它与 `$INSTDIR` 同名，不改名会让程序与数据混目录、卸载 `RMDir` 失败。

| 步骤 | 结果 |
|---|---|
| 启动安装器（非提权 `Start-Process`） | 1.5 s 出向导，**无 UAC**；全程简体中文：「Clearner 安装」→「欢迎使用 Clearner 安装程序」→「选择安装位置」（默认 `C:\Users\a\AppData\Local\Clearner`，「所需空间: 1.1 GB」）→「选择开始菜单文件夹」（`Clearner`）；没有许可页（未定义 `LICENSE`） |
| 点「安装(I)」 | 「正在安装」带进度条与「解压缩: …」详情；**62 s** 后「安装完成」→「安装程序成功完成安装。」（此页需再点「下一步」） |
| 结束页 | 「运行 Clearner(R)」「创建桌面快捷方式」均默认未勾选；点「完成(F)」退出，未自动启动应用 |
| 安装树 | 2558 个文件 / 1 176 475 670 B：`clearner.exe`、`uninstall.exe`（98 893 B）、`content\` 385、`.toolchain\ucrt64\` 1910 + `files.json` / `licenses.txt` / `report.json`、`.webview2\EBWebView\` 258；**无** `.toolchain\cache`。NSIS 保留源文件 mtime（工具链文件显示包内时间），自检只看大小 + SHA-256，不受影响 |
| 注册表 / 快捷方式 | `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Clearner`：`DisplayName / DisplayVersion 0.1.0 / Publisher / InstallLocation "…\Clearner" / UninstallString …\uninstall.exe / EstimatedSize 1 148 901 / NoModify / NoRepair`；开始菜单 `Programs\Clearner\Clearner.lnk`；无桌面快捷方式（未勾选） |
| 首启 | 日志：`Clearner 启动 version="0.1.0" data_dir=C:\Users\a\AppData\Local\com.clearner.desktop` → `内容包已加载 dir=…\Clearner\content version="2026.12.1"` → `setup 完成 2235 ms` → `GCC 工具链已定位，等待完整性校验 dir=…\Clearner\.toolchain\ucrt64` → `GCC 工具链完整性校验通过 file_count=1910 total_bytes=171018102 elapsed_ms=1401`（首启无缓存）；WebView2 进程 7 个全部来自 `…\Clearner\.webview2\EBWebView\msedgewebview2.exe` |
| 关闭 | `WM_CLOSE` → 「请求关闭：等待前端刷新保存队列」→「前端确认关闭」→「关闭完成，退出 clean=true」，64 ms |
| 对安装后的 exe 冒烟 | `$env:CLEARNER_SMOKE_EXE="$env:LOCALAPPDATA\Clearner\clearner.exe"; $env:CLEARNER_SMOKE_EMBEDDED="1"; npm run smoke`：**77/77**（26 s；首轮 76/77——「窗口标题」一次 `getTitle` 抢跑，见 10.6 第 9 条）。判题走的是安装目录里的工具链（`工具链区显示就绪与校验记录（1910 个文件）`、手动重新校验 1611 ms），许可区四组计数 `{"toolchain":19,"rust":385,"npm":411,"webview2":1}`、gcc 全文 `copying-runtime-51de840a · 37 637 字符` |
| 卸载（不勾选） | 确认页「卸载 Clearner / 卸载目录: C:\Users\a\AppData\Local\Clearner\」，勾选框「删除应用数据（全部档案的代码、进度、成绩、设置与日志）」**默认未勾选**（模板只在 `/DELETEAPPDATA` 时预勾）；点「卸载(U)」→ 4.7 s「卸载完成」；`$INSTDIR` 整个删除，数据目录 `com.clearner.desktop`（db / logs / EBWebView）**保留**，注册表项与开始菜单快捷方式删除。卸载器从 `%TEMP%\~nsu*.tmp\Un.exe` 运行（NSIS 自复制，所以原 `uninstall.exe` 进程立即退出） |
| 卸载（勾选 / `/DELETEAPPDATA`） | 静默安装 `/S` 43.5 s（2558 个文件、不自动运行）后 `uninstall.exe /S /DELETEAPPDATA` → 4.6 s：`$INSTDIR`、`%LOCALAPPDATA%\com.clearner.desktop`、注册表项、快捷方式**全部删除**（DAT-006）。走查结束后已静默重装，本机当前处于已安装状态 |

#### 10.5.3 WebView2 固定运行时

`cargo run -p fetch-webview2 -- fetch`：`.cab` 437 108 272 B（416.9 MiB）按 lock 校验 SHA-256 → `expand.exe -F:*` 解压（cab 内为 `Microsoft.WebView2.FixedVersionRuntime.159.0.4402.78.x64\` 一层）→ 改名到 `.webview2\EBWebView\`：258 个文件 / 984 237 682 B（938.6 MiB）；`verify` 通过；`cache\` 保留 `.cab`（重跑不下载；打包 overlay **不**映射它）。版本 159.0.4402.78 与本机 `target/msedgedriver/msedgedriver.exe`（159.0.4402.78）一致，所以安装后的 exe 可以直接用现有 driver 冒烟；换版本时 driver 要同步换。

#### 10.5.4 许可清单与全文

| 项 | 数值 |
|---|---|
| `third-party-notices.json` | 160 150 B；工具链 19 / Rust 385 / npm 411 / WebView2 1；`generatedFrom` 四个 lock 哈希 |
| `license-texts.json` | 2 657 263 B；373 份去重文本（正文合计 2 433 396 字符）服务 816 条引用；`withoutText` 61 = npm `no-license-dir` 36 + npm `no-license-file` 8 + Rust `no-license-file` 11 + 工具链 `no-license-dir` 6 |
| `gen-notices --check` | 退出码 0；任一产物改一个字节 → 退出码 1（见 10.5.5） |
| exe 体积 | release 20 393 472 B（2(a) 17 710 592 B）：+160 kB 清单 +2.66 MB 全文 JSON（UTF-8 原文进 `.rdata`）+ `get_license_text` / 路径逻辑 |

#### 10.5.5 全量回归（2026-12-30）

| 验证 | 结果 |
|---|---|
| `cargo test --workspace --locked` | **405 通过、0 失败、0 忽略**（2(a) 基线 361，+44；含 CI 修复的 probe +4）：judge-core 69、quiz-core 22、storage 39、content 26、content-lint 25、judge-windows 26、judge-cli 3、application 102（lib 36 + account 14 + application 27 + quiz 17 + toolchain 8）、clearner-desktop 38（lib 4 + data_dir 2 + dto 27 + packaging 5）、fetch-toolchain 23、fetch-webview2 14、gen-notices 18 |
| `cargo fmt --all --check` / `cargo clippy … -D warnings` | 都通过，clippy 零警告（`all` + `pedantic`） |
| `judge-cli selftest` / `content-lint --profile coverage` | selftest「共 26 项，通过 26，不符 0」（真实 GCC，含 `memory_limit_*` / `spawn_children` 的无上限变体）；content-lint ①–⑨ 全 PASS，回归段模板 36 / 参考解答 36 / 教程示例 33 |
| Linux 预演 | `cargo check --locked -p judge-core -p quiz-core --target x86_64-unknown-linux-gnu` 与 `cargo check --locked --workspace --exclude clearner-desktop` 都通过（退出码 0） |
| `cargo run -p fetch-toolchain -- verify` / `cargo run -p fetch-webview2 -- verify` | 工具链「校验通过：1910 个文件 / 163.1 MiB，指纹 `f27d6e95…`」（11.5 s）；运行时「159.0.4402.78 完整：258 个文件，938.6 MiB；cache/ 中的 .cab 与 lock 一致」；都退出码 0 |
| `cargo run -p gen-notices -- --check` | 退出码 0（清单 19 / 385 / 411 / 1，全文 373 份 / 未收录 61）；把 `third-party-notices.json` 的 `"schema": 1` 改成 `2` → 退出码 1「清单已漂移…第一处不同在第 2 行」；对 `license-texts.json` 同样 → 退出码 1「许可全文已漂移…」；从备份恢复后逐字节相同、再次 `--check` 退出码 0 |
| 前端 typecheck / Vitest / build / `check:offline` | 全部退出码 0；Vitest 71 / 71（13 个文件）；`check:offline`：dist 1 个 html、1 个 css、18 个 js，无远程资源引用、不含 MockGateway |
| Playwright E2E | **25 / 25**（23.3 s） |
| dev exe + Vite 冒烟 / release exe 冒烟 | 都 **77 / 77**（`npm run smoke`：debug exe + vite 1420，系统 WebView2 运行时；`CLEARNER_SMOKE_EXE=target\release\clearner.exe` + `CLEARNER_SMOKE_EMBEDDED=1`：`cargo build --release --features tauri/custom-protocol` 的 exe，不起 vite）；手动重新校验一项 release 1600 ms、debug 10 869 ms（debug 构建的 sha2 慢，见 §5.2） |
| 安装后 exe 冒烟 | 见 10.5.2 |
| `release.yml` | 需 push 后才能触发；本地已做 YAML 解析 + 步骤顺序检查（`gen-notices --check` 在 `npm ci` / `fetch` / `cargo fetch --locked` 之后，`check:offline` 在 bundle 之后） |

### 10.6 实现要点（2(b) 踩到的坑）

1. **`fixedRuntime.path` 是资源路径**：tauri-build 把它塞进资源列表（源相对 `src-tauri`、目标同名复制到 exe 旁），运行期 `exe_dir.join(path)` 设 `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER`——只能是纯相对 `.webview2/EBWebView`，且只能放 overlay（放基础配置每次 `cargo build` 复制 500 MB+）。
2. **`bundle.resources` 用 map 形态**：源相对 `apps/desktop/src-tauri`，目标相对 exe；绝不映射整个 `.toolchain/`（会带上 `cache/` 里 100 MB 下载包），`ucrt64/` 目标名不能改（`files.json` 的 `root`）。`files.json` 的 `files` 是对象映射不是数组，CI 形状检查用 `fileCount`。
3. **npm 脚本里的命令路径**：cmd.exe 把 `../../frontend/node_modules/.bin/tauri` 在第一个 `/` 处截断（`'..' is not recognized`）→ `cd ../apps/desktop && tauri build …`，由 PATH 解析。
4. **tauri 下载 NSIS 走 ureq 全局超时**：本机从 GitHub 两次 `timeout: global`；镜像下载后必须按哈希校验再放进 `%LOCALAPPDATA%\tauri`。`NSIS-3.13`（磁盘 `nsis-3.13`）是工具目录不是临时目录——我误删过一次，重新解压修复。
5. **`customLanguageFiles` 整份替换**：只带一条 `LangString` 的文件会让其余 27 条变空；文案里不能有 `$`（NSIS 变量 / 换行转义），所以 `deleteAppData` 不写 `%LOCALAPPDATA%` 路径。
6. **`$INSTDIR` 与旧数据目录同名**：开发机必须先把旧 `%LOCALAPPDATA%\Clearner` 改名备份，否则安装器把文件写进数据目录。
7. **NSIS 完成流程**：instfiles 结束后停在「安装完成」页等用户点「下一步」，结束页两个勾选默认都未勾；`/P` 被动模式与 `/S` 静默模式才自动关闭。
8. **UI Automation 驱动 NSIS**：按钮是 owner-drawn（`ControlType.Pane` + `ClassName=Button`，没有 `InvokePattern`）；`BM_CLICK` 在欢迎页有效、在开始菜单页无效，改用 `SetForegroundWindow` + 真实鼠标点击；控件文字用 `WM_GETTEXT`（`Name` 把 `(&N)` 渲染成 `(N)`）。脚本只写 ASCII（PS 5.1 无 BOM 按 GBK 解析），输出到 UTF-8 文件再读。
9. **冒烟「窗口标题」一次 `getTitle` 会抢跑**：安装后 exe 用固定运行时首次启动要先初始化用户数据目录，会话创建 824 ms 后页面还没加载，`getTitle()` 为空 → 76/77；改为与其它项一样 `waitFor`（≤ 15 s）。
10. **WebView2 用户数据不受 `CLEARNER_DATA_DIR` 控制**：`EBWebView\` 取 `app_local_data_dir()`，对安装后的 exe 冒烟会写真实 `%LOCALAPPDATA%\com.clearner.desktop\EBWebView\`（只有缓存）；数据库 / 代码 / 日志仍隔离在 `target/smoke-data`。
11. **许可全文去重键**：同一份 GPL-3.0 文本被几十个 Rust 包共用，按 `sha256(text)` 去重后 816 条引用只剩 373 份；`id` 取 slug + 哈希前 8 位，前端 `data-text-id` 可见（冒烟断言 `copying-runtime-51de840a`）。`include_str!` 的 2.66 MB JSON 不在启动路径解析。
12. **`release.yml` 的顺序**：`gen-notices --check` 要读 cargo registry 里每个包的许可文件、`frontend/node_modules`、`.toolchain/ucrt64` 与 `.webview2`，所以 `cargo fetch --locked` / `npm ci` / 两个 fetch 都要在它之前；`check:offline` 在 bundle 之后（bundle 重建 dist）；结束时删掉 `target/release` 下的资源副本，不让 rust-cache 存 1 GB。
13. **clippy**：模块文档里的 `WebView2` 要用反引号（`doc_markdown`）；`eprintln!` 用内联格式参数（`uninlined_format_args`）。
14. **CI Windows job 从未跑过第 10 步之后的步骤，首次跑到 `fetch-toolchain probe` 就失败——根因是 GCC 的 TEMP/TMP 依赖系统 ANSI 代码页**：`075f955` 的 run 52716971623 里 clippy 已通过，但「工具链自检」失败（日志需要仓库管理员权限才能下载，只能从本机复现）。本机把探针目录名换成 GBK 表示不了的字符（emoji）复现：cwd 在该目录 + **TEMP/TMP 也在该目录** → `as` 报 `Fatal error: can't create …\clearner probe ?? test\cc6WIQO3.o: Invalid argument`（加 `-pipe` 也一样）；同一目录但 TEMP/TMP 指向 ASCII 目录 → 编译运行都正常（cwd 含一个或两个不可表示分量、再深七层也都通过）。机制：MSYS2 的 `cc1` / `as` 用 ANSI API 在 TEMP 下创建 `.s` / `.o`，路径经 ACP 转换，表示不了的字符变成 `?`；cwd、相对文件名、`CreateProcessW` 走宽字符 API 不受影响。中文 Windows（ACP 936）下中文路径全部通过，en-US runner（ACP 1252）必败。处理：`fetch-toolchain probe` 用 `reg.exe query … CodePage /v ACP` 读代码页（`unsafe_code = "forbid"` 不能调 `GetACP`），不能表示中文时编译期 TEMP/TMP 退到 ASCII 目录并打印「跳过（非 ASCII TEMP 未验证，跳过不等于验证通过）」；`judge-windows` 的 spike 测试（临时根「判题 temp」）同样处理。读不到代码页时一律按能表示处理（严格路径不会被静默跳过）。本机（ACP 936）两者仍走严格路径：probe 临时目录含中文、spike 7/7。

15. **CI Windows job 第 12 步 `cargo test --workspace` 失败——根因是 runner 的 checkout 是 CRLF**（run 52891970826，`86e3e1f`；第 1–11 步全过，probe 的代码页回退首次在 CI 上验证）。GitHub 托管的 Windows runner 把系统级 `core.autocrlf` 设为 `true`，仓库又没有 `.gitattributes`，checkout 出来的 756 个文本文件全是 CRLF（日志仍要登录才能下载，继续从本机复现：`git -c core.autocrlf=true clone` 到 `target/crlf-wt`，`cargo +1.101.0 test --workspace --no-fail-fast`）。复现出 8 个行尾失败：`clearner-desktop` 的 `nsis_language_file_replaces_only_the_delete_app_data_label`（`入库文件用 LF`）与 `content-lint` 的 7 个（⑧ 对仓库 `content/` 与 `valid-minimal` 夹具逐文件报「含回车符（CR）」）；同一 checkout 下 `gen-notices --check` 也漂移（`generatedFrom` 记的是四个 lock 文件逐字节的 SHA-256，第 4 行起不同）、`content-lint --profile coverage` 的 ⑧ 必败——第 13 / 15 步即使跑到也会失败。修法：仓库根 `.gitattributes` 写 `* text=auto eol=lf`（actions/checkout 维护者与 GitHub 文档推荐的唯一可靠办法，覆盖 runner 的系统配置；`icon.ico` 与 `some-git-dep` 的二进制 LICENSE 仍按二进制处理）。在同一克隆里保留 `core.autocrlf=true` 重新 checkout：756 个文件 `w/lf`，`gen-notices --check` 退出 0、content-lint ①–⑨ PASS。本机 `core.autocrlf=false`，所以本地一直是 LF、从未暴露。
16. **`.gitignore` 的 `node_modules/` 把测试夹具吃掉了**：`tests/fixtures/notices/license-tree/node_modules/`（npm 组的 5 个文件）被无锚点的 `node_modules/` 忽略，从未入库——本机磁盘上有（2(b) 本地全绿），CI 的 checkout 里没有，`gen-notices` 的 `texts_collect_covers_npm_and_webview2_and_dedupes` / `texts_render_is_deterministic_and_round_trips` 与行尾无关地失败（复现 CRLF 时一并暴露，修完第 15 条仍在）。修法：`.gitignore` 改为 `/frontend/node_modules/`（前端是唯一的 npm root），夹具 5 个文件入库，夹具 README 注明不要改回；修后克隆里 `cargo test --workspace` 405/0/0。教训：CI 的 checkout 不带任何未跟踪文件，新增夹具后本机 `git status --ignored -- tests/` 看一眼。

17. **`fetch-toolchain` 的单测在非中文代码页系统上必败**（run 52898825786，`413e52f`：第 15 / 16 条修后 Windows job 越过了 packaging 与 content-lint，第一次跑完 application / 桌面 / content / content-lint，停在 `probe_falls_back_to_ascii_tmp_only_when_acp_cannot_encode_chinese`）：该测试注入 ACP=936 后期望「自检通过」，但注入只影响**我们**选哪个 TEMP，`as` 用的是真实代码页——en-US runner 上含中文的 TEMP 照样 `can't create …ccXXXX.o: Invalid argument`。本机 ACP 936 永远走不到这个分支，所以本地全绿。修法：ACP=936 / 未知的严格路径只在 `system_acp()` 真能表示中文时断言通过；否则断言 `Err` 且消息含「编译失败」（钉住「注入 ACP 骗不过工具链」这一事实），打印跳过原因（跳过不等于验证通过）。同时 CI 第 12 步改 `cargo test --workspace --locked --no-fail-fast`：cargo 默认在第一个失败的测试二进制处停下，字母序靠后的 fetch-webview2 / gen-notices / judge-cli / judge-core / judge-windows / quiz-core / storage 在 CI 上仍未验证过，每修一个根因再等一轮（约 8 分钟到第 12 步）太慢。**结果**：run 52903036825（`0021ea8`）三个 job 全部通过——main 上首次全绿。Windows job 15 分 23 秒：第 12 步 313 s（12 个测试二进制全部跑完，`--no-fail-fast` 下无一失败）、13 `gen-notices --check` 17 s、14 selftest 49 s、15 `content-lint --profile coverage` 97 s；fetch-webview2 / gen-notices / judge-cli / judge-core / judge-windows / quiz-core / storage 的测试与第 13–15 步首次在 CI 上真正执行并通过（judge-windows 的计时敏感测试与 `ping` / `sort` 夹具在 Windows Server 上没有问题）。

### 10.7 与计划的偏差

| 计划 | 实际 | 原因 |
|---|---|---|
| `desktop:bundle` = `cd ../apps/desktop && ../../frontend/node_modules/.bin/tauri build …` | `… && tauri build …` | cmd.exe 路径截断（10.6 第 3 条） |
| `deleteAppData` 文案含 `%LOCALAPPDATA%\com.clearner.desktop` | 「删除应用数据（全部档案的代码、进度、成绩、设置与日志）」 | NSIS 字符串里的 `$` 会被展开 |
| `release.yml` 步骤 | 加 `cargo fetch --locked`、`content-lint --profile release`、`npm run test`、形状检查、`build-info.txt`（含安装后体积）与 NFR-PKG-005 复核阈值告警（D32）、清理步骤；`npm run typecheck` 不单跑（`build` 已含） | `--check` 的输入依赖；发布前流水线独有绝对数量校验（架构 §18.2）；rust-cache 配额 |
| `texts.rs` 的 `generatedFrom` 记五个哈希 | 四个 lock 哈希 + `webview2LicenseSha256`（WebView2 许可文件自身的哈希，改文案也会漂移） | 与计划一致，记明第五个哈希是什么 |
| 安装走查「标准账户」 | 本机管理员账户下的非提权进程 + UI Automation | 标准账户 / 干净 VM 留 2(c) |
| 冒烟 77 | 首轮 76/77（窗口标题抢跑）→ 修复后 77/77 | 10.6 第 9 条 |
| 计划外：`fetch-toolchain probe` 与 `judge-windows` spike 在 ACP≠中文的系统上退到 ASCII TEMP / 临时根 | `probe.rs` +4 测试（`reg.exe` 读 ACP、四个中文代码页、真实工具链下 1252 → ASCII TEMP、936 / 未知 → 中文 TEMP）、`spike.rs` 同样判断；`ci.yml` 只改步骤名与注释 | CI Windows job 首次跑到 probe 即失败，10.6 第 14 条；判题链路本身不改（见 10.8 遗留） |

### 10.8 遗留与人工项

| 项 | 说明 | 何时 |
|---|---|---|
| 标准账户 / 干净 VM / 断网实测 | 安装（无 UAC）、首启、判题、卸载两种勾选；本机只做了非提权管理员账户 | 2(c) |
| 代码签名（TBD-19） | 暂不签名；SmartScreen 会警告「Windows 已保护你的电脑」，杀软可能误报；加三行配置 + 用户提供证书即可开启 | 用户提供证书时 |
| 安装包体积 | 342 MiB（WebView2 解压后占 939 MiB）；退路：`compression: zlib` 更快但更大；不随包则违背 NFR-PKG-006 | 记录 |
| `release.yml` 首次运行 | 需要 push `v*` tag 或手动触发；artifact 可下载、`.sha256` 与本地比对 | push 后 |
| 旧数据目录备份 | `%LOCALAPPDATA%\Clearner.dev-data-backup-20261230`（1(c) 开发数据 0.47 MiB，无迁移价值） | 已关闭：2026-12-31 用户确认后删除 |
| 单语言安装器 | 英文系统也是简体中文 | 记录 |
| 人工走一遍 2(b) 流程 | 安装后设置页四组许可、点「查看全文」看 gcc 三份许可拼接、WebView2 组全文；卸载器两种勾选 | 本机人工 |
| CI Windows job 失败 | run 52888051774（`d253096`）第 8 步 clippy 1.101 `assert_is_empty`，已修（`86e3e1f`）；run 52891970826（`86e3e1f`）第 12 步因 runner checkout 为 CRLF 与 `.gitignore` 吃掉 gen-notices 夹具失败，已修（`413e52f`，10.6 第 15 / 16 条）；run 52898825786（`413e52f`）第 12 步越过 packaging / content-lint，停在 fetch-toolchain 单测的 ACP=936 假设（10.6 第 17 条），已修并给第 12 步加 `--no-fail-fast`（`0021ea8`）；**run 52903036825（`0021ea8`）三个 job 全部通过——main 上首次全绿**：Windows job 第 1–15 步全部执行，fetch-webview2 / gen-notices / judge-cli / judge-core / judge-windows / quiz-core / storage 的测试与第 13–15 步（`gen-notices --check` / 矩阵表 / `content-lint`）首次在 CI 上真正执行 | 已关闭 |
| TBD-12 收窄：非中文 locale + 非 ASCII 用户名 | 判题把编译期 `TEMP=TMP=<任务目录>\tmp` 指到 `%LOCALAPPDATA%\com.clearner.desktop\…`，用户名含系统 ACP 表示不了的字符（如 en-US Windows 的中文用户名）时 `as` 创建临时文件失败 → 按现有分类逻辑是 **`SYSTEM_ERROR{TOOLCHAIN_UNAVAILABLE}`**（编译器退出码 1 但没有指向 `main.c` 的诊断），不是学生代码的 CE；本行此前「学生看到的是 CE」的写法不准确。中文 Windows（目标用户）不受影响。**2(c) 完成实验矩阵并由用户拍板 D33 方案 A（§11.4）：保持状态分类，命中 MSYS2 ANSI 路径失败特征时明确 message，设置页常驻安装路径 / 用户名指引；不实施硬链接树、ASCII 任务根或已被否定的 8.3 短路径** | 已关闭（D33；路径限制保留并明示） |

## 11. 阶段 2(c)：稳定性自动化 + TBD-12 实验与决策

### 11.1 范围

- **自动化（本节）**：SRS NFR-REL-003 / E10 的「≥ 100 次正确、错误、超时混合提交」——`crates/application/tests/stability.rs`，真实 GCC + 真实 Windows 进程，覆盖 Rust 侧 `AppServices` / `JudgeManager` / storage / 事件 tap；主应用全程不重启。WebView2 / 前端不在其中（靠人工实测）。
- **仍是人工项**：标准账户 / 干净 VM 断网安装与首启、卸载两种勾选、开机冷启动 ×5、`release.yml` 首跑与 artifact 比对（§11.5）。
- **TBD-12**：实验矩阵与 D33 决策见 §11.4；按用户选定的方案 A 只改诊断 message 与设置页指引，不改目录布局或判题状态分类。

### 11.2 稳定性测试设计

命令：`cargo test --locked -p application --test stability -- --ignored --nocapture`（`#[ignore]`，默认 100 次；`CLEARNER_STABILITY_ITERATIONS` 改次数，< 100 打印「跳过不等于验证通过」；缺工具链打印跳过）。`tempfile` 隔离数据目录，3 个用户轮转，10 个固定场景一轮 × 10 轮，全部打 `hello-clearner`（1 公开 + 5 隐藏用例）。

| # | 场景 | 模式 | 期望 |
|---|---|---|---|
| 1 | 正确（参考解答） | SUBMIT | `Ac`，写完成事实 |
| 2 | 正确（参考解答） | RUN | `PublicPassed` |
| 3 | 错误答案（模板） | SUBMIT | `Wa` |
| 4 | 编译错误 | SUBMIT | `Ce` |
| 5 | 死循环 | SUBMIT | `Tle` |
| 6 | 持续申请并触碰内存（spike 的 `MEMORY_HOG` 同款） | SUBMIT | `Mle` |
| 7 | 空指针写入 | SUBMIT | `Re` |
| 8 | 无限输出 | SUBMIT | `Ole` |
| 9 | 派生 3 个空转子进程后正常输出 | RUN | `PublicPassed`；子进程由 Job `KILL_ON_JOB_CLOSE` 回收 |
| 10 | 死循环，启动 300 ms 后取消 | RUN | `Cancelled`；偶数轮 `cancel`（≤ 3 s），奇数轮 `begin_shutdown` → `abort_shutdown`（≤ 8 s，NFR-REL-008） |

每次提交后的不变量：状态与 `persisted` 符合预期、事件 `sequence` 严格递增、`revision` 恰好 +1（If-Match）、`running_images_under([工具链, 数据根/tmp])` 轮询 ≤ 2 s 后为空（覆盖 gcc / cc1 / as / ld / collect2 与学生进程残留）、所有用户 `tmp/<uid>/` 下无 `judge-*` 目录。每轮结束在判题空闲时 `switch_user` 一次（走完整会话轮换）；第 3 / 7 轮在 TLE 判题进行中断言 `USER_SWITCH_BLOCKED{judge-active}`。收尾按 `min(该用户提交数, SUBMISSIONS_KEEP=20)` 断言摘要条数（裁剪计入）、完成事实只在轮到「正确 SUBMIT」的用户上出现。

两个测量原语在 `judge_windows::process`（Win32 的家，各带单元测试）：`running_images_under`（ToolHelp 快照 + `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `QueryFullProcessImageNameW`，只读、打不开的进程跳过）与 `own_working_set_bytes`（`GetProcessMemoryInfo`）。判题流程本身不做进程枚举，只按 Job 回收（避免 PID 复用误杀）。

**场景 9 的两个实测事实**（写测试时踩到，值得记录）：

1. 判题**只等主进程退出 + 两路管道 EOF**（`judge-core` 另有 DRAIN_GRACE 兜底），**不等整棵进程树**。所以「父进程 AC、子进程仍在空转」是合法且确定的通过路径，子进程由 Job 句柄关闭时的 `KILL_ON_JOB_CLOSE` 回收；任务目录能删除本身就是强信号（子进程活着时 `main.exe` 被映像锁定）。
2. 子进程若通过 `CopyFileA` 复制自身 exe 再启动，**首次运行时杀毒软件逐个扫描新 exe** 会把父进程拖过 2 s 用例限时，状态在 `PublicPassed` / `Tle` 之间抖动（实测两种都出现过）。因此场景 9 改为直接以自身镜像 `CreateProcessA`（`bInheritHandles = FALSE`，子进程不持有判题管道），不复制 exe。

### 11.3 实测（2026-12-31，本机 ACP 936，真实 ucrt64 工具链）

| 项 | debug（`cargo test`） | release（`--release`） |
|---|---|---|
| 提交总数 / 总耗时 | 100 / 72 s | 100 / 85 s |
| 状态分布 | `Ac` 10、`PublicPassed` 20、`Wa` 10、`Ce` 10、`Tle` 10、`Mle` 10、`Re` 10、`Ole` 10、`Cancelled` 10 | 同左（各场景计数一致） |
| 单次提交耗时 p50 / p95 / max | 362 / 2214 / 2260 ms | 430 / 2453 / 4326 ms |
| 取消最大耗时 | 16 ms | 140 ms |
| 关闭握手最大耗时（含取消在途任务） | 32 ms | 62 ms |
| 自身工作集：首采样 → 末采样 | 14.6 → 14.8 MiB | 11.1 → 11.7 MiB |
| 第 3 采样点 → 末点增长 / 后半段斜率 | +225 280 B / +9 830 B·轮⁻¹ | +507 904 B / +46 694 B·轮⁻¹ |
| 残留进程 / 残留任务目录 | 0 / 0 | 0 / 0 |

内存复核阈值（与 D32 同思路「实测基线 + 复核阈值」，不是硬性承诺）：第 3 个采样点（热身结束）到末点总增长 ≤ 32 MiB，后半段最小二乘斜率 ≤ 1 MiB/轮。实测比阈值低约两个数量级。工作集测的是**测试进程自身**（`AppServices` + SQLite + tokio），不是学生进程。第三次 debug 复跑同样 100/100（86 s，增长 +147 456 B，斜率 −26 624 B/轮）——本机连续三次全绿后，`ci.yml` Windows job 在 `cargo test --workspace` 之后加了同一条稳定性步骤（架构 §18.2）。lint 清理后的最终代码状态又做第四次 debug 复跑，同样 100/100（71 s，增长 +339 968 B，斜率 +18 022 B/轮，取消最大 16 ms，关闭握手最大 31 ms，残留 0 / 0）。

**一次未复现的异常**：首轮尝试中第 4 轮（round index 3）的关闭握手返回 `timed_out = true`（取消 5 s 未收尾 → 走 `force_finish` 强制收尾，架构 §9.2 允许的降级路径）。随后针对性探针（编译中取消 ×20 + 运行中取消 ×20）全部 ≤ 1.2 s，带完整 tracing 的 100 次跑也全部 ≤ 32 ms，未再复现；当时首轮运行伴随杀毒软件对新 exe 的扫描（场景 9 的抖动同源）。测试保留 `timed_out == false` 的严格断言——若 CI 上出现，应按真实缺陷排查而不是放宽。

### 11.4 TBD-12 实验矩阵（2026-12-31，本机 ACP 936，用 GBK 表示不了的 emoji 构造不可表示路径）

| 编号 | 布置 | 结果 |
|---|---|---|
| E0 | 全 ASCII 基线（显式 `PATH=<ucrt64>\bin`、TEMP/TMP ASCII） | 成功 |
| E1 | 工具链经 emoji **junction**、TEMP ASCII | 成功——但 junction 被 GCC `realpath` 解析回真实 ASCII 路径，**不能**代表真实安装场景 |
| E2 / E5 | 工具链 ASCII，仅 TEMP/TMP 非 ASCII | 失败：`as: Fatal error: can't create …\ccXXXX.o: Invalid argument` |
| E4 | 工具链真实位于非 ASCII 目录、TEMP ASCII | 失败：`collect2.exe: fatal error: cannot find 'ld'`——**工具链自身路径也受 ACP 限制**，只修 TEMP 是半修 |
| E6 | 工具链 / TEMP ASCII，`-o` 输出文件在非 ASCII 目录 | 失败：`ld.exe: cannot open output file`——**任务目录也必须是 ASCII** |
| E7 | 仅源文件路径非 ASCII | 成功 |
| E8 | 工具链 / 任务目录用 8.3 短路径 | 失败：gcc 内部把短路径展开回长路径，`liblto_plugin.dll` 加载失败 |
| E9 | E8 + `-fno-use-linker-plugin` | 仍失败：`ld` 无法打开输出文件；且中文目录的短名形如 `真实~1`，在 en-US ACP 下依然不可表示 |
| E10 | 真实非 ASCII 工具链经 **ASCII 硬链接树**、原始冻结编译参数 | 编译、运行成功（硬链接树不被 `realpath` 穿透） |

**实验结论**：① 8.3 短路径方案被实验否定，不实施；② 完整修法 = ASCII 工具链硬链接树 **+** ASCII 任务根（E6 证明只搬工具链不够），还要一并设计运行目录位置、多用户 ACL、卸载清理，属于较大的布局改动；③ 轻量选项是只做明确诊断 + 安装路径 / 用户名指引。

**D33（2026-12-31，用户拍板方案 A：轻量诊断与指引）**：TBD-12 作为已知平台限制关闭决策，不实施完整 ASCII 运行目录，也不恢复被 E8 / E9 否定的短路径。具体实现：

- **状态分类不变**：E2 / E4 / E6 仍是 `SYSTEM_ERROR{TOOLCHAIN_UNAVAILABLE}`，学生 CE、其它系统错误与 SRS 7.6 的优先级均不变。
- `judge-core::diagnostics::looks_like_ansi_path_failure` 识别实测 stderr 形态：`can't create` 或 `cannot open output file` 与 `Invalid argument` 同时出现（E2 / E6），或 `cannot find 'ld'`（E4）。命中时 `service.rs` 保留 `TOOLCHAIN_UNAVAILABLE`，只把 message 改为：若安装目录 / 数据目录含当前系统 ANSI 代码页无法表示的字符，则属于 TBD-12；建议使用纯 ASCII 的 Windows 用户名和安装路径，或把系统区域设置改为中文（简体，中国），并指向「设置 → 工具链」。`Permission denied` 不匹配；`cannot find 'ld'` 也可能是工具链残缺，所以 message 是条件说明，不断言路径就是根因。
- 设置页工具链区新增常驻 `[data-toolchain-path-limit]` 指引：`Ready` 也显示，因为 files.json 完整性校验不覆盖 ANSI 路径限制。内容覆盖非 ASCII 用户名 / 安装目录 / 数据目录、纯 ASCII 与系统区域设置两种修复方向，并明确中文 Windows 默认配置不受影响。
- 测试：`diagnostics` 单测固定 E2 / E4 / E6 样本与学生 CE、`Permission denied` 反例；`judge-core/tests/service.rs` 断言该失败仍是 `ToolchainUnavailable` 且 message 含 `TBD-12` / `ANSI` / `纯 ASCII`；Playwright `toolchain.spec.ts` 断言 `Ready` 下指引可见。

未采用的完整 ASCII 硬链接树方案仅保留以上实验结论，不列为待做项；若未来目标用户范围改变，需要重新立项评估目录布局、ACL 与卸载清理。

### 11.5 人工项清单（2(c) 收尾，需用户执行）

- [ ] 标准账户安装（无 UAC 提权）、首启、判题、卸载两种勾选（删 / 不删数据目录）。
- [ ] 干净 VM 断网：安装（不下载 WebView2 / GCC）、首启、判题、卸载；设置页四组许可与 gcc 许可全文。
- [ ] 开机后首次冷启动 ×5（含 (b) 级工具链校验），记录耗时。
- [ ] `release.yml` 首跑（`v*` tag 或手动触发），下载 artifact 比对 `.sha256` 与 `build-info.txt`。
- [ ] 人工走一遍 2(a) / 2(b) 界面流程（§8 / §10.8 已列明细）。
