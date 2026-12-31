# 阶段 0(a) 判题命令行样机 — 实施报告

> 日期：2026-12-27　范围：SRS 14.1 / 架构 §19 的样机 (a)。样机 (b)（Tauri 桌面骨架）不在本报告内。
> 原始探针输出见 [`phase-0-probe-report.md`](phase-0-probe-report.md)（`judge-cli probe` 生成）。

## 1. 范围与产出

纯 Rust 命令行样机：读入源码 → 用内置 GCC 编译 → 在 Job Object 里跑用例 → 输出 `JudgeReport` JSON。
不含 Tauri/WebView。关闭 SRS TBD-01/02/03/11/12/13/14/15/16/17/18（TBD-08 属于安装包与 WebView2，留给样机 (b)/阶段 2）。

| 产出 | 作用 | 规模 |
|---|---|---|
| `crates/judge-core` | 平台无关：协议（§8.2/8.3）、错误码（SRS 7.9）、资源上限（7.7）、输出规范化（7.5）、诊断解析、判定优先级（§10.6）、初学者中文反馈（7.8）、`ProcessExecutor` trait、`JudgeService` | 3 653 行 + 1 366 行测试 |
| `crates/judge-windows` | `CreateProcessW` + Job Object + overlapped 命名管道执行器（§11.2） | 1 412 行 + 755 行测试 |
| `crates/judge-cli` | `run` / `selftest` / `probe` 三个子命令（架构 §6 未列，见 §7） | 2 022 行 + 夹具矩阵测试 |
| `tools/fetch-toolchain` | 读 manifest → 沿 MSYS2 依赖闭包 resolve → 写 lock → 下载校验解压裁剪 → 许可清单 | 1 682 行 |
| `packaging/toolchain-manifest.json` / `toolchain.lock.json` | 工具链来源、镜像、裁剪规则；精确版本 + sha256（来自仓库元数据） | 19 个包 |
| `tests/fixtures/` | 24 个夹具，覆盖全部判题状态与 Windows 进程控制风险点（见 `README.md`） | 26 次运行 |
| `.github/workflows/ci.yml` | Windows（真实工具链全矩阵）+ Linux（judge-core） | — |

验证结果（本机，Windows 11 Pro 26300，Rust 1.94.1 stable）：`cargo fmt --check`、`cargo clippy --workspace --all-targets -D warnings` 通过；
`cargo test --workspace` 104 个测试通过（fetch-toolchain 14、judge-core 64、judge-windows 25、judge-cli 夹具矩阵 1 = 26 次判题）；
`cargo check -p judge-core/-p judge-windows -p judge-cli --target x86_64-unknown-linux-gnu` 通过（`judge-core` 零平台依赖，另两个 crate 的 Windows 代码全部 `cfg(windows)`）。

```powershell
cargo run -p fetch-toolchain -- fetch            # 首次：按 lock 拉取并校验 19 个包 → .toolchain/ucrt64
cargo run -p judge-cli -- run --source main.c --cases cases.json --pretty
cargo run -p judge-cli -- selftest               # 26 次运行，表格；退出码 3 = 有不符
cargo run -p judge-cli -- probe --cold-dir target/cold --out target/probe.md
cargo test --workspace
```

## 2. 验收标准对照（架构 §19 样机 (a)）

| 通过标准 | 结果 | 证据 |
|---|---|---|
| CE/WA/TLE/RE/OLE 全部正确分类 | 通过；另有 MLE、COMPILE_TIMEOUT、CANCELLED、PUBLIC_PASSED 与 21 个操作错误码 | 夹具矩阵 26/26（§5.1）；`judge-core` 64 个单测/契约测试 |
| `CreateProcessW` + Job Object 流程稳定 | 通过 | `spawn.rs`：Job → 管道 → `CREATE_SUSPENDED` 创建 → `AssignProcessToJobObject` → `ResumeThread`；26 次矩阵 + 7 个 spike + 11 个执行器测试无一失败；孙进程全部回收（`spawn_children` 检查 PID 文件） |
| WER 对话框被抑制 | 通过（本机） | `re_null_deref` 274 ms 内 RE `0xC0000005`；spike `crashing_process_exits_promptly_without_wer_dialog` 260 ms（有对话框会一直挂住）；`dynamic_libgcc` 缺 DLL 无硬错误弹窗 |
| 取消与清理超时兜底生效 | 通过 | spike：取消后 17 ms 到 `CANCELLED`，任务目录已删；`compile_timeout` 夹具 3.0 s 判 COMPILE_TIMEOUT 且编译进程树被终止 |
| 静态链接后学生 exe 可在任意目录运行 | 通过 | `objdump -p` 只有 `KERNEL32.dll` + `api-ms-win-crt-*`（§5.3）；含中文/空格目录、**无 PATH** 环境下运行成功 |

## 3. 冻结决策

| 项 | 决策 | 依据 |
|---|---|---|
| 工具链 | **MSYS2 `ucrt64` 包集**：`mingw-w64-ucrt-x86_64-gcc 16.2.0-9` 及其依赖闭包共 19 包（binutils 2.47-5、crt/headers 14.0.0.r777、winpthreads、gmp/mpfr/mpc/isl/zlib/zstd/gettext-runtime/tzdata 等）。版本与 sha256 记录在 `packaging/toolchain.lock.json`；裁剪后 1 910 个文件 / 171 MB（裁剪前 538 MB，磁盘占用 168 MB） | TBD-01/18（§4） |
| 编译参数 | `-std=c17 -O0 -Wall -Wextra -static-libgcc -static -D__USE_MINGW_ANSI_STDIO=1 -fmessage-length=0 -fdiagnostics-color=never`（`judge_core::DEFAULT_COMPILE_FLAGS`） | TBD-02（§4） |
| 编译环境块 | `SYSTEMROOT`、`WINDIR`、`TEMP=TMP=<任务目录>\tmp`、`PATH=<工具链>\bin`、`LC_ALL=C`、`LANG=C`，从零构造 | ADR-017、TBD-17 |
| 运行环境块 | 只有 `SYSTEMROOT`、`WINDIR`；**不设 PATH** | TBD-11 |
| 内存上限 | **启用**。`memoryLimitBytes` 同时写入 Job 的 `JOB_OBJECT_LIMIT_PROCESS_MEMORY` 与 `JOB_OBJECT_LIMIT_JOB_MEMORY`（提交内存）；MLE 由 Job 完成端口的 `JOB_OBJECT_MSG_*_MEMORY_LIMIT` 消息判定，每 50 ms 收一次、进程退出后补收一次；`WindowsExecutor::new()` 默认开启。机制与具体数值无关，**产品默认值仍按 SRS 7.7 取 256 MiB**，由桌面层注入（`ResourceLimits` 默认 `None` 便于夹具显式控制） | TBD-03（§4） |
| 时间上限 | 编译 10 s、单用例 2 s、任务 60 s（SRS 7.7）不变。本机热编译 157 ms、冷编译（新目录首扫）384 ms，余量充足 | TBD-16（§4） |
| 诊断语言 | 恒为英文；`LC_ALL=C` 保留为双保险；中文解释按英文原文关键字附加，不替换原文 | TBD-17（§4） |
| 路径 | 全链路宽字符 API，支持含中文与空格的路径；工具链与临时目录**不再要求**纯 ASCII，但架构 §11.4 仍建议临时目录 ASCII-only | TBD-12（§4） |
| 获取方式 | 开发机与 CI 都走 `fetch-toolchain fetch`（按 lock 校验）；开发机用 TUNA 镜像，CI 用 `repo.msys2.org`；`.toolchain/` 不入库，lock 入库 | TBD-18（§4） |

## 4. TBD 逐项

### TBD-01 发行版、文件清单、许可、可重定位性 — 已关闭

- **结论**：MSYS2 ucrt64 可解压到任意目录直接运行（含中文/空格目录，TBD-12 探针），`gcc.exe` 按 argv[0] 推算前缀找 `cc1`，因此**传入 gcc 的路径必须是绝对路径**（相对路径 + 不同 cwd 会报 `cannot execute 'cc1'`，阶段 0 实测）。
- **文件清单**：lock 列出 19 个包的精确版本、sha256（来自 `ucrt64.db` 的 `%SHA256SUM%`，不是下载后自算自认）与 SPDX 许可。裁剪规则在 manifest：`include/c++`、`share/locale|man|doc`、`libstdc++/libgomp/libgfortran`、`cc1plus`、`*.pdb/*.la/*.idl` 等。
- **许可**：GCC 运行库带 GCC-exception-3.1，学生程序静态链接后不受 GPL 传染；工具链本体 GPL-3.0-or-later，**分发时须提供对应源码**。`.toolchain/licenses.txt` 由 lock 生成，列出每包的上游源码地址与 MSYS2 构建脚本，供阶段 2 许可页面复用（TBD-18）。
- **冻结**：见 §3「工具链」。

### TBD-02 编译参数、格式占位符、字符集 — 已关闭

- **格式符矩阵**（`judge-cli probe`，12 行 × 3 组参数）：`-std=c17` 与 `-std=gnu17` 下 `%Lf`、`%.2Lf`、`scanf("%Lf")` **全部错误**（UCRT 的 `printf` 把 `long double` 当 `double` 处理，输出 `0.000000`）；`%lld %zu %llu %hd %hhd %e %g %5.1f` 都正确。加 `-D__USE_MINGW_ANSI_STDIO=1` 后 12 行全部正确。
- **模板警告**：初学者模板（中文提示语、`scanf`、`int sum = a + b;`）在 `-Wall -Wextra` 下 0 条警告。
- **字符集**：不带 BOM 的 UTF-8 源码、中文字符串输出字节原样（夹具 `utf8_chinese` AC）；输出比较前按 SRS 7.5 规范化（BOM、CRLF→LF、行尾空白、末尾空行），展示值保留 CRLF。
- **冻结**：§3「编译参数」。`__USE_MINGW_ANSI_STDIO=1` 必须保留，否则 `long double` 教学会出错。

### TBD-03 内存限制 — 已关闭（启用）

- **实测（64 MiB 上限，6 种分配粒度）**：进程级提交内存上限让越限分配直接失败（`malloc` 返回 NULL），但进程自己看到的峰值差异极大：64 KiB 块 66.0 MB、16 MiB 块 51.0 MB、单次 100 MiB 分配只有 **1.2 MB** —— **按峰值阈值判 MLE 不可靠**（单次超大分配判不出来，粗粒度分配会误判）。
- **采用方案**：给 Job 关联完成端口（`JobObjectAssociateCompletionPortInformation`），内核在越限分配失败的那一刻投递 `JOB_OBJECT_MSG_PROCESS_MEMORY_LIMIT`(9)/`JOB_OBJECT_MSG_JOB_MEMORY_LIMIT`(10)；执行器在 `wait()` 里每 50 ms 收一次，收到即 `TerminateJobObject` 并记 `LimitEvent{Mle}`，进程退出后再补收一次（覆盖两次轮询之间触发并自行退出的程序）。6 种粒度全部判 MLE，`limitEventAtMs` 18–54 ms。
- **取消安全**：消息从端口取走就没了，而 `JudgeService` 的 `select!` 会反复取消重建 `wait()`；首次观察到超限的时刻因此记在进程句柄里（`WindowsProcess::memory_exceeded_at`），不在局部变量里。`memory_limit_touch` 夹具就是这个回归测试（修复前被误判 RE）。
- **对照**：关闭上限后同一程序只能等到用例时限 → TLE（夹具 `expectWithoutMemoryLimit` + spike 测试）。
- **冻结**：§3「内存上限」。`MLE` 状态在 Windows 上**会**产生。

### TBD-11 学生 exe 的 DLL 依赖 — 已关闭

冻结参数编译的 exe 导入表：`KERNEL32.dll` + 11 个 `api-ms-win-crt-*`（→ `ucrtbase.dll`，Win10 起内置）。无 `libgcc_s_seh-1.dll`、`libwinpthread-1.dll`、`libstdc++`。运行时不需要工具链目录，也不需要 PATH（TBD-12 探针以无 PATH 环境运行成功）。对照夹具 `dynamic_libgcc`（`-shared-libgcc`）启动失败 `0xC0000135`，证明静态链接确实生效。

### TBD-12 非 ASCII 路径 — 已关闭

源码、exe、cwd 都在 `…\含 空格 的目录` 下编译退出码 0、运行正常；`judge-windows` 的 spike 与 `executor_cmd` 测试把临时根放在「判题 temp」下，夹具检查任务目录被正确清理。全链路 `CreateProcessW`/`CreateFileW` 宽字符 API，参数转义按 MS CRT 规则（`command_line.rs` 单测）。结论：**不要求** ASCII 路径。

**阶段 2(b) 补充（收窄前提）**：以上只在「系统 ANSI 代码页能表示路径字符」时成立——MSYS2 的 `cc1` / `as` 用 ANSI API 在 TEMP 下创建 `.s` / `.o`，ACP 1252（en-US 的 CI runner）下含中文的 TEMP 会让 `as` 报 `Fatal error: can't create …\ccXXXX.o: Invalid argument`；cwd、相对文件名、`CreateProcessW` 不受影响（本机用 GBK 表示不了的目录名复现）。中文 Windows（ACP 936）下结论不变；判题把编译期 TEMP 指到任务目录，所以「非中文 locale + 非 ASCII 用户名」是已知限制，见 `phase-2-report.md` §10.6 第 14 条与 §10.8。`fetch-toolchain probe` 与 spike 测试在代码页不能表示中文时退到 ASCII TEMP 并打印跳过。

### TBD-13 子进程创建方式 — 已关闭

`CreateProcessW(CREATE_SUSPENDED | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT)` + `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`（只继承 3 个管道句柄）→ `AssignProcessToJobObject` → **失败则 `TerminateProcess` 并返回 `SYSTEM_ERROR`，绝不 `ResumeThread`** → `ResumeThread`。Job：`KILL_ON_JOB_CLOSE` + 全部 UI 限制 + 内存上限。`TerminateJobObject` 后阻塞线程上等待 Job 句柄有信号（Win8+）确认整棵树清空（上限 5 s）。26 次矩阵 + 11 个执行器测试（含孙进程终止）无失败。Job 嵌套：Windows 8+ 支持嵌套 Job，在已处于 Job 内的宿主（如 CI runner）里分配也能成功 —— 待 CI 首次运行确认。

### TBD-14 WER 抑制与 `CREATE_NO_WINDOW` — 已关闭（本机）

spawn 前 `SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX)`，子进程继承；spawn 后恢复父进程的 error mode（`wer.rs`）。证据：`re_null_deref` / `re_divide_by_zero` / `re_stack_overflow` / `re_abort` 全部在 < 450 ms 内给出 RE 与对应 NTSTATUS；`dynamic_libgcc` 缺 DLL 不弹硬错误框。所有进程 `CREATE_NO_WINDOW`，无控制台闪烁。**人工项**：在干净 VM 上目视确认（§8）。

### TBD-15 管道并发模型 — 已关闭

采用「overlapped **命名管道**服务端 → `NamedPipeServer::from_raw_handle` 交给 tokio」+ 阻塞线程 `WaitForSingleObject` 放 `spawn_blocking`（对 `select!` 可取消，结果缓存在句柄）。并发分支：stdin 写、stdout 读、stderr 读、wait、用例 deadline、取消，输出计数器共享 1 MiB 上限。验证夹具：`pipe_fill`（先输出 64 KiB 填满缓冲再等 stdin EOF → AC，不死锁）、`silent_hang`（不输出不退出 → TLE）、`ole_stdout`/`ole_stderr`（越过 1 MiB 立即 OLE，`limitEventAtMs` 92–95 ms）。关键坑：tokio 对管道的 `poll_shutdown` 是空操作，`StdinWriter` 要先 `FlushFileBuffers` 等子进程读走再关闭服务端句柄让子进程读到 EOF；**不能**用 `DisconnectNamedPipe`（子进程得到 `ERROR_PIPE_NOT_CONNECTED`，`scanf`/`sort` 当成读错误，实测）。

### TBD-16 杀软首扫与编译超时 — 已关闭（本机）

热编译 5 次：最小 157 ms、平均 166 ms；工具链复制到新目录后首次编译 384 ms，随后 162 / 168 ms —— 本机（Windows Defender）首扫代价约 220 ms。编译超时保持 10 s。`compile_timeout` 夹具覆盖 `compileTimeoutMs=3000`，实测 3 045 ms 判 COMPILE_TIMEOUT。**人工项**：其他杀软（360/火绒）在干净 VM 复测（§8）。

### TBD-17 诊断本地化 — 已关闭

ucrt64 的 GCC 不带本地化消息目录（`share/locale` 已裁剪），三组环境（`LC_ALL=C`、`zh_CN.UTF-8`、不设）下诊断全部为英文且格式稳定。`compile_env` 仍固定 `LC_ALL=C`。附带发现：GCC 16 在 C17 下把「未声明的函数」报为 `error: implicit declaration of function 'print'; did you mean 'printf'?`，`feedback::EXPLANATIONS` 按 `implicit declaration` 匹配附加中文解释。

### TBD-18 获取方式与源码义务 — 已关闭

`fetch-toolchain resolve` 从 `ucrt64.db`（zstd 压缩的 tar）沿 `%DEPENDS%` 求闭包，把版本 + sha256 + 许可写入 `packaging/toolchain.lock.json`（入库）；`fetch` 按 lock 下载到 `.toolchain/cache/`、校 sha256、解压（拒绝路径穿越与符号链接，MSYS2 的硬链接/符号链接实体化 784 个）、裁剪、生成 `report.json` 与 `licenses.txt`。CI 用 `repo.msys2.org`，开发机用 TUNA。**不用 Git LFS**。GPL 对应源码：发布包须附带源码获取地址或书面要约（`licenses.txt` 已含），阶段 2 打包时落实。

## 5. 实测数据

### 5.1 夹具矩阵（`judge-cli selftest`，26 次运行，0 不符）

| 夹具 | 变体 | 期望 | 实际 | 墙钟 ms | 限幅事件 ms | 退出码 |
|---|---|---:|---|---:|---:|---:|
| `ce_link_error` | 默认 | CE | CE | 164 |  |  |
| `ce_missing_semicolon` | 默认 | CE | CE | 72 |  |  |
| `ce_undeclared` | 默认 | CE | CE | 72 |  |  |
| `compile_timeout` | 默认 | COMPILE_TIMEOUT | COMPILE_TIMEOUT | 3045 |  |  |
| `dynamic_libgcc` | 默认 | RE | RE | 280 |  | -1073741515 |
| `exit_nonzero_matching_output` | 默认 | RE | RE | 283 |  | 1 |
| `fmt_specifiers` | 默认 | AC | AC | 277 |  | 0 |
| `large_source_64k` | 默认 | 操作错误 SOURCE_JUDGE_LIMIT | SOURCE_JUDGE_LIMIT | 0 |  |  |
| `memory_limit_huge_alloc` | 默认 | MLE | MLE | 278 | 19 | 0 |
| `memory_limit_huge_alloc` | 无内存上限 | AC | AC | 249 |  | 0 |
| `memory_limit_touch` | 默认 | MLE @0..1900 ms | MLE | 381 | 86 | 1 |
| `memory_limit_touch` | 无内存上限 | TLE @1900..3800 ms | TLE | 2782 | 2005 | 1 |
| `ole_stderr` | 默认 | OLE @0..2000 ms | OLE | 296 | 92 | 1 |
| `ole_stdout` | 默认 | OLE @0..2000 ms | OLE | 288 | 95 | 1 |
| `pass_sum` | 默认 | AC | AC | 337 |  | 0 |
| `pipe_fill` | 默认 | AC | AC | 277 |  | 0 |
| `re_abort` | 默认 | RE | RE | 402 |  | -1073740791 |
| `re_divide_by_zero` | 默认 | RE | RE | 285 |  | -1073741676 |
| `re_null_deref` | 默认 | RE | RE | 274 |  | -1073741819 |
| `re_stack_overflow` | 默认 | RE | RE | 279 |  | -1073741571 |
| `silent_hang` | 默认 | TLE @1900..3800 ms | TLE | 2222 | 2014 | 1 |
| `spawn_children` | 默认 | TLE @1900..3800 ms | TLE | 2886 | 2006 | 1 |
| `tle_loop` | 默认 | TLE @1900..3800 ms | TLE | 2212 | 2008 | 1 |
| `utf8_chinese` | 默认 | AC | AC | 275 |  | 0 |
| `wa_hardcoded_public` | 默认 | WA | WA | 312 |  | 0 |
| `wa_prompt_text` | 默认 | WA | WA | 287 |  | 0 |

墙钟含编译（约 150–200 ms）。TLE 的 `limitEventAtMs` 2 004–2 014 ms（上限 2 000 ms），终止后收尾 ≤ 1 s（持续输出的程序要排空管道）。

### 5.2 `judge-windows` spike（真实工具链）

hello world：PUBLIC_PASSED，273 ms（含编译）。MLE：32 MiB 上限在运行中判 MLE，`limitEventAtMs` < 2 s 且不等用例时限。取消：取消后 **17 ms** 到 `CANCELLED`，任务目录已清理。崩溃：`0xC0000005`，260 ms，崩溃前已刷新的输出保留。

### 5.3 探针（摘要，全文见 `phase-0-probe-report.md`）

| 格式符 | 期望 | `-std=c17` | `-std=gnu17` | `-std=c17 + __USE_MINGW_ANSI_STDIO=1` |
|---|---|---|---|---|
| `%lld` | `-1234567890123` | ✓ | ✓ | ✓ |
| `%zu` | `123456789` | ✓ | ✓ | ✓ |
| `%llu` | `18446744073709551615` | ✓ | ✓ | ✓ |
| `%hd` | `-12345` | ✓ | ✓ | ✓ |
| `%hhd` | `-5` | ✓ | ✓ | ✓ |
| `%Lf` | `1.500000` | ✗ | ✗ | ✓ |
| `%.2Lf` | `1.50` | ✗ | ✗ | ✓ |
| `%e` | `1.234568e+04` | ✓ | ✓ | ✓ |
| `%g` | `0.0001` | ✓ | ✓ | ✓ |
| `%5.1f` | `  3.1` | ✓ | ✓ | ✓ |
| `scanf %Lf` | `1.50` | ✗ | ✗ | ✓ |
| `scanf %zu` | `42` | ✓ | ✓ | ✓ |

| 分配方式（上限 64 MiB） | 开启上限 | 关闭上限 | 进程自己看到的峰值提交 |
|---|---|---|---|
| 64 KiB 块，触碰 | MLE @53 ms | WA @0 ms | `limit=67108864 peakProcess=65998848 peakJob=67162112` |
| 1 MiB 块，触碰 | MLE @36 ms | WA @0 ms | `limit=67108864 peakProcess=66973696 peakJob=68145152` |
| 1 MiB 块，只 malloc 不触碰 | MLE @19 ms | WA @0 ms | `limit=67108864 peakProcess=65957888 peakJob=67137536` |
| 4 MiB 块，触碰 | MLE @40 ms | WA @0 ms | `limit=67108864 peakProcess=63627264 peakJob=64811008` |
| 16 MiB 块，触碰 | MLE @31 ms | WA @0 ms | `limit=67108864 peakProcess=50950144 peakJob=52125696` |
| 单次 100 MiB（超过上限） | MLE @25 ms | WA @0 ms | `limit=67108864 peakProcess=1179648 peakJob=1683456` |

（「关闭上限」列的 WA 只是因为期望输出为空；程序累计到 1 GiB 后自行停止、正常退出。）

## 6. 实现要点（阶段 0 踩到的坑）

1. **MLE 看消息不看峰值**（TBD-03）：完成端口消息是「上限被触发」的唯一准确信号；消息只能取一次，观察结果必须存在进程句柄里以扛住 `select!` 取消。
2. **UCRT 的 `abort()`**：退出码 `0xC0000409`（`__fastfail`），不是 msvcrt 的 `3`；且**不刷新 stdio 缓冲区**，`printf` 过但没换行/没 `fflush` 的内容会丢。`feedback.rs` 两种退出码都给提示。
3. **`long double` 需要 `__USE_MINGW_ANSI_STDIO=1`**：UCRT 的 `printf/scanf` 把 `%Lf` 当 `%f`。
4. **链接错误没有 `file:line:` 头**：`undefined reference to 'add'` 来自 `ld`，`diagnostics.rs` 把它合成为 `main.c` 的一条 error 诊断（原文保留在 `raw`，后面的 `collect2.exe: error: ld returned 1 exit status` 作为上下文），否则学生在界面上看不到失败原因。
5. **stdin 关闭语义**：`FlushFileBuffers` + 关闭服务端句柄 = EOF；`DisconnectNamedPipe` 不是 EOF。
6. **gcc 的绝对路径**：相对路径启动 gcc.exe 会找不到 `cc1`（探针的冷编译第一次就栽在这里）。
7. **展示与比较分离**：展示值保留 text 模式的 CRLF，比较用 SRS 7.5 规范化；夹具核对 `caseStdout` 时也按 `\n` 比较。
8. **`std::process::Command::spawn()` 不会自动 piped**：探针改用 `spawn()` 写 stdin 后，要显式 `stdout/stderr(Stdio::piped())`，否则子进程输出漏到控制台。

## 7. 与计划的偏差

| 计划 | 实际 | 原因 |
|---|---|---|
| 每个夹具 `cases.json` + 部分 `expected.json` | 合并为一个 `fixture.json`（场景 + 用例 + 期望 + `expectWithoutMemoryLimit`） | 期望与用例分两个文件容易不一致；一个文件也便于 `selftest --json` 原样回显 |
| `judge-cli` 未在架构 §6 列出 | 放在 `crates/judge-cli`（lib + bin） | `selftest`/`probe` 的逻辑要被 `tests/matrix.rs` 复用，需要 lib；阶段 1 决定保留为开发工具还是移到 `tools/` |
| TBD-03「评估 `JOB_OBJECT_LIMIT_PROCESS_MEMORY`」 | 进程级 + Job 级上限 + 完成端口消息，默认启用 | 峰值阈值实测不可靠（§4） |
| `judge-windows` 模块列表 | 增加 `process.rs`（`is_alive`）、`handle.rs`（`OwnedHandle`）、`wer.rs`、`command_line.rs` | `unsafe` 全部收在 `judge-windows`（workspace `unsafe_code = "forbid"`） |
| `judge-core` 模块列表 | 增加 `feedback.rs`（SRS 7.8 中文反馈） | 计划只在执行器里提到 RE 提示；反馈与平台无关，放 core 并单测 |
| spike 测试 | 增加内存上限默认开启/关闭对照、取消 ≤ 1 s、崩溃无 WER 三项 | 架构 §19 验收项 |
| CI Linux 侧 | 增加 `cargo check --workspace` | 证明 Windows 专用代码全部 `cfg(windows)`，不阻断 Linux 构建 |

## 8. 遗留与人工项

| 项 | 说明 | 何时 |
|---|---|---|
| Win10 干净 VM、标准账户 | 安装/运行、WER 目视确认（TBD-14）、E01/E13 | 样机 (b)/阶段 2 |
| 第三方杀软首扫（TBD-16） | 本机只有 Defender（首扫 +220 ms）；360/火绒策略不同，可能需要把编译超时放宽或安装后预热 | 干净 VM |
| WER 服务开启时的对话框 | 本机已证明进程不被挂住；需目视确认无弹窗 | 干净 VM |
| Job 嵌套 | CI runner 把进程放在 Job 内，Win8+ 支持嵌套；待 CI 首次运行确认 | CI 首次运行 |
| `repo.msys2.org` 可达性与 `windows-latest` 的 Defender 行为 | 影响 CI 时长；包缓存按 lock 哈希键控 | CI 首次运行 |
| GPL 对应源码 | 发布包附带源码地址/书面要约（`licenses.txt` 已含）；对应源码包存放位置 | 阶段 2 打包 |
| 默认内存上限 256 MiB | 机制已验证与数值无关；数值本身待产品确认 | 阶段 1 |
| TBD-08 WebView2 分发 | 需要真实安装包，属于样机 (b) | 阶段 2 |

## 9. 下一步

样机 (b)：Tauri 2 + React + CodeMirror 6 + 单实例 + SQLite 迁移的最小骨架，把 `judge-cli run` 的能力接进 `application` 层；`judge-core` 的协议与 `JudgeService` 直接复用，不再改动。
