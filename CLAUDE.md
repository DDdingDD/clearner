# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## 当前范围与文档

当前实现是 **阶段 0(a)：Windows 判题命令行样机**，不是完整桌面应用。`docs/system-architecture.md` 中的 Tauri、React、SQLite、`application` 等描述了目标架构，其中许多目录尚未实现；不要把设计文档中的规划当作现有代码。

- `docs/software-requirements-specification.md`：需求、判题状态和错误码的规范来源。
- `docs/system-architecture.md`：协议、判题顺序、结果优先级和平台执行器设计。
- `docs/phase-0-report.md`：阶段 0 已冻结的工具链参数、Windows 实测结论及未决人工项。
- `tests/fixtures/README.md`：端到端夹具格式与通用断言。

修改行为时引用对应 SRS/架构编号。注释和提交信息使用中文，标识符使用英文；用户未要求时不要提交 commit。

## 常用命令

Rust 使用 `rust-toolchain.toml` 指定的 stable 工具链，并安装 rustfmt、clippy 和 Linux target。以下命令在仓库根目录执行。

### 获取内置 GCC

```powershell
cargo run --locked -p fetch-toolchain -- fetch
cargo run --locked -p fetch-toolchain -- probe
```

`fetch` 按已入库的 `packaging/toolchain.lock.json` 下载、校验 SHA-256、解包并裁剪到 `.toolchain/ucrt64/`。`probe` 验证 GCC 及含空格、中文路径下的编译运行。

只有需要更新依赖闭包和 lock 时才运行 `fetch-toolchain resolve`；它会重写 `packaging/toolchain.lock.json`，不是日常安装步骤。`fetch-toolchain info` 可查看当前 lock。

### 构建、格式、lint 和测试

```powershell
cargo build --workspace --locked
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run --locked -p judge-cli -- selftest
```

修改格式：

```powershell
cargo fmt --all
```

运行单个测试（过滤器使用完整测试路径，`--exact` 避免匹配其它测试）：

```powershell
cargo test --locked -p judge-core --lib diagnostics::tests::parses_headers_context_and_counts -- --exact
cargo test --locked -p judge-windows --test executor_cmd exit_code_259_is_preserved -- --exact
```

运行某个 crate 或测试目标：

```powershell
cargo test --locked -p judge-core
cargo test --locked -p judge-core --test service
cargo test --locked -p judge-windows --test executor_cmd
cargo test --locked -p judge-cli --test matrix
```

平台无关核心的 Linux 可移植性检查：

```powershell
cargo check --locked -p judge-core --target x86_64-unknown-linux-gnu
```

Linux CI 只测试 `judge-core`，并检查整个 workspace 能否编译；这不表示已有 Linux 判题执行器或发布支持。

### CLI

单次判题：

```powershell
cargo run --locked -p judge-cli -- run --source main.c --cases cases.json --pretty
```

`cases.json` 的最小形状：

```json
{
  "problemId": "sum",
  "mode": "SUBMIT",
  "cases": [
    { "number": 1, "isPublic": true, "input": "1 2\n", "expectedStdout": "3\n" }
  ],
  "limits": { "caseTimeoutMs": 2000 }
}
```

工具链按 `--toolchain`、`CLEARNER_TOOLCHAIN_DIR`、从当前目录向上查找 `.toolchain/ucrt64` 的顺序定位。替换全部默认编译参数时，每个 GCC 参数单独写一个 `--flag`：

```powershell
cargo run --locked -p judge-cli -- run --source main.c --cases cases.json --flag -std=gnu17 --flag -O0 --events
```

其它常用命令：

```powershell
cargo run --locked -p judge-cli -- selftest --filter memory_ --json
cargo run --locked -p judge-cli -- probe --cold-dir target/cold --out target/probe.md
cargo run --locked -p fetch-toolchain -- info
```

CLI 退出码：`0` 表示得到判题报告或 selftest/probe 通过，`1` 表示报告为 `SYSTEM_ERROR`，`2` 表示进入判题前的操作错误，`3` 表示 selftest 有夹具不符。`--verbose` 或 `CLEARNER_TRACE=1` 将 tracing 日志写到 stderr。

## 核心架构与数据流

### 依赖边界

```text
judge-cli ─────→ judge-core ←───── judge-windows
    │                  ↑                  │
    └──────────────────┴── 组装 ToolchainConfig / WindowsExecutor

fetch-toolchain：独立工具，产出 .toolchain/ucrt64，不参与判题流程
```

- `judge-core` 是平台无关层，禁止依赖 Tauri、Windows API 或平台专用 crate。它也不读取内容仓库：源码、题目、用例和资源限制全部由调用方注入 `JudgeRequest`。
- `judge-windows` 实现 `judge-core::ProcessExecutor`，集中容纳 Win32 和 `unsafe`。workspace 默认 `unsafe_code = "forbid"`，不要为绕过该边界把 unsafe 扩散到其它 crate。
- `judge-cli` 负责参数与文件适配、工具链定位和依赖组装；判题决策仍属于 `judge-core`，不要在 CLI 中另写一套分类逻辑。
- `judge-core` 测试通过 mock executor 驱动编译/运行分支；`judge-windows` 和 CLI matrix 测试才执行真实 Windows 进程与 GCC。

### 一次判题

`JudgeService::run` 先校验请求。校验失败返回 `OperationError`，此时没有 `JudgeReport`；任务一旦开始，包括内部故障在内的结论都通过 `JudgeReport.status` 表达。

任务开始后，服务创建独立临时目录，将请求中的源码字节写成 `main.c`，编译为 `main.exe`，再按顺序执行所选公开用例：`RUN` 执行全部公开用例，`SUBMIT` 首个失败即停。所有路径最终汇合到同一清理和报告收尾流程。

`EventSink` 把核心流程与 UI/CLI 解耦。事件序号单调递增；`SYSTEM_ERROR` 路径必须先发 `JudgeFailed`，随后仍发携带最终报告的 `JudgeFinished`，包括任务目录创建失败等早期故障。

单用例运行同时推进 stdin 写入、stdout/stderr 读取、进程等待、deadline 和取消。stdout 与 stderr 分通道保留，但共享输出字节上限。只有规范化后的 stdout 与期望输出比较；stderr 仅参与 OLE 统计和反馈。

### Windows 执行器

Windows 实现不能替换成普通的 `std::process::Command` / `tokio::process::Command`：必须在主线程恢复前完成 Job 分配。

```text
CreateProcessW(CREATE_SUSPENDED)
  → 只继承白名单标准句柄
  → AssignProcessToJobObject
  → ResumeThread
  → overlapped 命名管道交给 tokio
```

Job Object 负责进程树回收和内存限制；`KILL_ON_JOB_CLOSE` 与 `TerminateJobObject` 覆盖编译器及学生程序的子孙进程。Job 分配失败时绝不能恢复主线程。

`ProcessHandle::wait()` 会被上层 `select!` 取消并重新调用，因此退出结果和首次 MLE 观察时间必须保存在句柄中。MLE 来自 Job 完成端口的内存超限消息，不用峰值内存阈值推断。

stdin EOF 依赖自定义 `StdinWriter`：先 `FlushFileBuffers`，再关闭服务端句柄。不要用 `DisconnectNamedPipe` 替代，否则 `scanf` 等程序会得到管道错误而非 EOF。

## 不可破坏的判题契约

- 任务级状态与用例级状态是两套枚举，不能混用；`PUBLIC_PASSED` 是任务状态，`PASSED` 是用例状态。
- 非零退出码判 RE，即使 stdout 匹配也一样；但只要存在限制事件，就以限制事件为准，不用被终止进程的退出码判 RE/WA。
- 多个限制事件按首次观察时间排序；时间相同按 `OLE > MLE > TLE`。修改这里时同步 SRS 7.6 与架构 10.6。
- 隐藏用例的 DTO、事件和报告不得包含输入、期望输出、实际输出或首个差异。大输出在后端截断，而不是发送完整内容后由 UI 隐藏。
- 展示输出保留原始换行形态；比较时才执行 BOM 剥离、CRLF→LF、行尾空格/Tab 去除和末尾空行去除。不要忽略行首空白或做数值近似。
- 编译器使用绝对路径，不从用户 PATH 回退到系统 GCC/MSVC/WSL。编译环境从零构造并固定 `LC_ALL=C`、`LANG=C`；学生运行环境不含 PATH。
- 默认编译参数中的静态链接和 `-D__USE_MINGW_ANSI_STDIO=1` 是实测后的兼容要求，不是可随意删减的冗余参数；后者影响 UCRT 下 `long double` 的 `printf`/`scanf`。
- `SYSTEM_ERROR` 必须带 `systemErrorCode`，非系统错误不得携带。工具链/执行器故障不能归类为学生 CE。

## 真实工具链回归

`tests/fixtures/<name>/` 中的源码和 `fixture.json` 同时驱动 `judge-cli selftest` 与 `cargo test -p judge-cli --test matrix`。新增场景时按 `tests/fixtures/README.md` 声明期望；除任务状态外，还可断言用例状态、限幅时间、退出码、诊断、输出截断和子进程清理。

没有 `.toolchain/ucrt64` 且未设置 `CLEARNER_TOOLCHAIN_DIR` 时，matrix 测试会跳过，而 selftest 会报操作错误。不要把 matrix 的跳过当成真实 Windows/GCC 验证通过；完整回归应同时确认 `cargo test --workspace --locked` 与 `judge-cli selftest` 实际执行成功。
