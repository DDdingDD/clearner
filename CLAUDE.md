# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## 当前范围与文档

当前实现是 **阶段 0(a) Windows 判题命令行样机 + 阶段 0(b) 桌面最小骨架 + 阶段 1(a) 内容层与多题工作区 + 阶段 1(b) 学习路径 / 教程阅读进度 / 字号设置 + 阶段 1(c) 测验闭环 / 用户切换 / 清空学习进度 / 第三方许可 / Playwright E2E + 阶段 2(a) 档案重命名 / 删除、工具链三段自检、Rust / npm 许可清单、日志总大小上限 + 阶段 2(b) NSIS 安装包 / 固定版 WebView2 随包、数据目录改名、许可全文内嵌、release 工作流 + 阶段 2(c) 稳定性自动化 + TBD-12 方案 A 诊断 / 路径指引（D33；100 次混合提交已实测，人工实测项未做）**，并已补齐首版内容包（Tauri 2 + React + CodeMirror 6 + SQLite；只读内容包 `content/`：12 个大单元、24 个小单元、24 篇教程、36 道练习、12 份测验），不是完整产品。`quiz-core`、测验页 / 成绩历史、用户切换、`clear_progress`、`rename_user` / `delete_user`、`files.json` 三段自检（`Corrupt` 态 + 手动重新校验）、编译期内嵌的四组许可清单与按需许可全文、启动期日志清扫、`npm run desktop:bundle` 产出的 NSIS 安装包（`currentUser`、固定版 WebView2 + `content/` + `.toolchain/` 随包，数据目录 `%LOCALAPPDATA%\com.clearner.desktop`）都已是现有代码；`docs/system-architecture.md` 中的代码签名（TBD-19，2(b) 决定暂不签名）、稳定性与标准账户 / 干净 VM 实测（2(c)）、Linux 桌面仍是规划。不要把设计文档中的规划当作现有代码。

- `docs/software-requirements-specification.md`：需求、判题状态和错误码的规范来源。
- `docs/system-architecture.md`：协议、判题顺序、结果优先级、桌面分层与持久化设计；§13 内容架构；§16.1 安装布局。
- `docs/phase-0-report.md`：阶段 0(a) 已冻结的工具链参数、Windows 实测结论及未决人工项。
- `docs/phase-0b-report.md`：阶段 0(b) 冻结的桌面决策（目录、IPC 形状、revision 契约、关闭握手、单实例、SQLite 参数）、实测数据及未决人工项。
- `docs/phase-1-report.md`：阶段 1 决策与实测（1(a) 主体章节 + §11 子阶段 1(b) + §12 子阶段 1(c)）。
- `docs/phase-2-report.md`：阶段 2(a) 决策 D16–D22（§1–§9）+ 阶段 2(b) §10（决策 D23–D32、打包实测、安装 / 卸载走查与遗留项）+ 阶段 2(c) §11（稳定性 100 次实测、TBD-12 实验矩阵与 D33 轻量修法、剩余人工项）。
- `docs/content-outline.md`：首版 12 个大单元、24 个小单元、36 道编程练习与 12 份测验的最终清单及边界设计（TBD-06b）。
- `docs/content-sources.md`：外部主题参考、许可证核查与原创边界；不要把来源文件放进 `content/` 白名单目录。
- `tests/fixtures/README.md`：判题夹具格式与通用断言、内容包夹具 `content/valid-minimal`、Schema 反向夹具 `schema-negative/`、标题锚点双解析器夹具 `markdown-headings/`、工具链清单夹具 `toolchain-files/minimal/`（fetch-toolchain 与 application 同读）、许可清单夹具 `notices/`（四个 lock 快照 + `license-tree/`）。

修改行为时引用对应 SRS/架构编号。注释和提交信息使用中文，标识符使用英文；用户未要求时不要提交 commit。

## 常用命令

Rust 使用 `rust-toolchain.toml` 指定的 stable 工具链，并安装 rustfmt、clippy 和 Linux target。以下命令在仓库根目录执行。

### 获取内置 GCC

```powershell
cargo run --locked -p fetch-toolchain -- fetch
cargo run --locked -p fetch-toolchain -- probe
cargo run --locked -p fetch-toolchain -- verify
```

`fetch` 按已入库的 `packaging/toolchain.lock.json` 下载、校验 SHA-256、解包并裁剪到 `.toolchain/ucrt64/`，同时写出逐文件清单 `.toolchain/files.json`（大小 + SHA-256 + 指纹；与 `report.json` / `licenses.txt` 同层，`ucrt64/` 自身不含它）。`probe` 验证 GCC 及含空格、中文路径下的编译运行；它用 `reg.exe` 读系统 ANSI 代码页，代码页表示不了中文（en-US CI runner 的 ACP 1252）时编译期 TEMP/TMP 退到 ASCII 目录并打印「跳过（非 ASCII TEMP 未验证，跳过不等于验证通过）」——MSYS2 的 `cc1` / `as` 用 ANSI API 在 TEMP 下建临时文件，含中文的 TEMP 在那里必败（TBD-12 的前提，`judge-windows` spike 的临时根同样处理）。给这条逻辑写测试时注意：注入 ACP 只改变**我们**选哪个 TEMP，`as` 看的是真实代码页——非中文系统上模拟 ACP=936 必败，`fetch-toolchain` 的单测在那种系统上只验证回退路径、对严格路径断言 `Err` 并打印跳过（跳过不等于验证通过）。`verify` 按 `files.json` 逐文件核对磁盘（任一不符退出码 1）；桌面应用启动期用同一清单做 (b) 级校验（SRS INS-003），CI 在 `fetch` 后跑它。

只有需要更新依赖闭包和 lock 时才运行 `fetch-toolchain resolve`；它会重写 `packaging/toolchain.lock.json`，不是日常安装步骤。`fetch-toolchain info` 可查看当前 lock。

### 获取 WebView2 固定运行时（只有打包需要）

```powershell
cargo run --locked -p fetch-webview2 -- fetch            # 下载 .cab（约 417 MB）到 apps/desktop/src-tauri/.webview2/cache/，校验、expand.exe 解压到 .webview2/EBWebView/
cargo run --locked -p fetch-webview2 -- fetch --cab <本地 .cab>   # 离线 / 直链失效时喂本地文件
cargo run --locked -p fetch-webview2 -- verify           # marker exe + 文件数 / 字节数与 lock 一致
cargo run --locked -p fetch-webview2 -- info
cargo run --locked -p fetch-webview2 -- hash --cab <文件>  # 升级运行时：对新 .cab 算 sha256 / bytes，再手改 packaging/webview2.lock.json
```

lock `packaging/webview2.lock.json` 的 `sha256` / `bytes` / `installed` **只能填真实测量值**；`urls` 按序回退（微软直链无 SLA），`licenseFile` 指向 `packaging/webview2-license.txt`（官方条款原文，不许放占位）。`.webview2/` 已加入 `.gitignore`；日常 `cargo build` / 测试不需要它。

### 构建、格式、lint 和测试

```powershell
cargo build --workspace --locked
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run --locked -p judge-cli -- selftest
cargo test --locked -p application --test stability -- --ignored --nocapture   # 2(c) 稳定性：100 次混合提交 + 真实 GCC，本机约 1.5 分钟；实测见 phase-2-report §11
cargo run --locked -p content-lint -- --profile coverage      # 内容包全检（含真实 GCC 回归）；改 content/ 后必跑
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
cargo test --locked -p content --test content
cargo test --locked -p content-lint --test lint
cargo test --locked -p quiz-core                        # 纯评分 crate，无平台依赖
cargo test --locked -p storage --test quiz              # 迁移 0004 的两张表 + clear_user_progress 事务 + rename_user / delete_user
cargo test --locked -p application --test quiz          # application 集成测试按主题分文件：application / account / quiz / toolchain
cargo test --locked -p application --test toolchain     # INS-003 三段自检：首启校验 / 缓存 / 篡改 / 关闸中止（夹具工具链副本）
cargo test --locked -p fetch-toolchain                  # files.rs 清单 / 指纹 / verify 四类不符
cargo test --locked -p gen-notices                      # 解析三个 lock、确定性、覆盖文件
```

平台无关核心的 Linux 可移植性检查（与 Linux CI 同一集合）：

```powershell
cargo check --locked -p judge-core -p quiz-core --target x86_64-unknown-linux-gnu
cargo check --workspace --exclude clearner-desktop --locked   # Linux CI 的本地预演：桌面壳不参与
```

Linux CI 测试 `judge-core`、`quiz-core`、`storage`（自带 SQLite）、`content`、`content-lint`（`--skip regression`），并检查除 `clearner-desktop` 外的 workspace 能否编译；这不表示已有 Linux 判题执行器、Linux 桌面或发布支持。

### 内容包与 content-lint

`tools/content-lint` 按架构 §13.2 的十项检查内容包；默认 `--content content/`、`--schemas schemas/`（由 `CARGO_MANIFEST_DIR/../..` 推导）。

```powershell
cargo run --locked -p content-lint -- --profile coverage                   # ①–⑨，⑨ 用真实 GCC 跑 36 模板 + 36 解答 + 至少 24 个教程示例
cargo run --locked -p content-lint -- --profile coverage --skip regression # ⑨ 显示 SKIP，报告末尾写「跳过不等于验证通过」；Linux CI 用
cargo run --locked -p content-lint -- --profile release                    # ⑩ 绝对数量 12/24/24/12/12：首版完整内容应通过
cargo run --locked -p content-lint -- --json                               # 机器可读报告
```

退出码：`0` 通过，`1` 内容有问题，`2` 操作错误（内容目录缺 `manifest.json`、Schema 编译失败、`--toolchain` 不是 ucrt64 工具链）。`--toolchain`、`CLEARNER_TOOLCHAIN_DIR`、向上查找 `.toolchain/ucrt64` 的顺序与判题 CLI 相同。

### 第三方许可清单与全文（gen-notices）

`tools/gen-notices` 从 `Cargo.lock`（经 `cargo metadata --locked --filter-platform x86_64-pc-windows-msvc`，只取 `source` 非空的包）、`frontend/package-lock.json`、`packaging/toolchain.lock.json`、`packaging/webview2.lock.json` 生成两份确定性产物：`packaging/third-party-notices.json`（四组：工具链 / Rust / npm / webview2，每条 `name / version / license / source`，`generatedFrom` 记四个 lock 的 SHA-256）和 `packaging/license-texts.json`（四组每个包的许可全文：按内容 SHA-256 去重、`id = <slug>-<sha256 前 8 位>`，每包一条 `(name, version) → textId` 引用，`withoutText` 列出未收录的包与原因 `no-license-file | no-license-dir | not-utf8 | unreadable`；全文 = `license_file` 或包目录下 `LICENSE* / LICENCE* / COPYING*` 的拼接，工具链组读 `<ucrt64>/share/licenses/<包名>/`）。application 用 `include_str!` 把两份都内嵌进 exe，设置页按需展示清单与全文（SRS INS-006 / NFR-PKG-003；TBD-23 已关闭）。

```powershell
cargo run --locked -p gen-notices            # 重新生成两份文件（改依赖 / 工具链 / WebView2 版本后必跑）
cargo run --locked -p gen-notices -- --check # 重新生成后与入库文件逐字节比对；CI Windows job 与 release.yml 跑它
```

`--check` 退出码：`0` 一致，`1` 任一文件漂移或有 `license: null`（既无 `license` 也无 `license_file`）。它要读三处磁盘：`frontend/node_modules`（`npm ci`）、`.toolchain/ucrt64`（`fetch-toolchain fetch`）、cargo registry 里的包源码（`cargo fetch` / 任何 `cargo test`）——没有它们就会把大量包误判成 `no-license-file` 而漂移，所以 CI 里放在这几步之后。缺许可证只能通过 `packaging/license-overrides.json` 补（每条必须写 `reason`；指向不存在 / 重复的条目报错）。`cargo metadata` 的字段是 snake_case（`license_file`）；同一包不同版本是两条。元数据有许可证但包内没有文本文件的（npm 平台二进制包、`@tauri-apps/cli-win32-x64-msvc` 等）只记入 `withoutText`，不要手写文本塞进去。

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

### 桌面与前端

前端是 `frontend/` 下的 Vite root（`package.json` 在此，npm，无 pnpm）；桌面壳是 `apps/desktop/src-tauri/`（crate `clearner-desktop`，bin `clearner`）。

```powershell
cd frontend
npm ci
npm run typecheck          # tsc --noEmit（tsconfig.json + tsconfig.node.json + e2e/tsconfig.json）
npm run test               # vitest run（node 环境，只测纯逻辑）
npm run test:e2e           # playwright test：自起 vite --mode e2e（127.0.0.1:1421）+ MockGateway；不依赖 Tauri / GCC，CI 的 e2e 作业跑的就是它
npm run build              # typecheck + vite build → frontend/dist
npm run check:offline      # dist 不引用远程资源、不含 E2E mock 哨兵；改前端后与 build 一起跑
npm run desktop:dev        # tauri dev：beforeDevCommand 自动起 vite(1420)，dev 配置从 devUrl 加载，不读 dist
npm run desktop:bundle     # 打 NSIS 安装包（见下「构建安装包」）；前提：fetch-toolchain fetch、fetch-webview2 fetch、gen-notices 已跑
cd ..                      # 回到仓库根
cargo build --locked -p clearner-desktop                                      # 冒烟前置：target/debug/clearner.exe
cargo build --release --locked --features tauri/custom-protocol -p clearner-desktop   # 发布态 exe：内嵌 dist，改前端后必须先 npm run build
```

npm 脚本里调用 `tauri` 只写命令名（`cd ../apps/desktop && tauri build …`，靠 npm 注入的 `node_modules/.bin` PATH）：Windows cmd.exe 会把 `../../frontend/node_modules/.bin/tauri` 在第一个 `/` 处截断成命令 `..`。

#### 构建安装包（阶段 2(b)）

```powershell
cargo run --locked -p fetch-toolchain -- fetch        # .toolchain/ucrt64 + files.json / licenses.txt / report.json
cargo run --locked -p fetch-webview2 -- fetch         # apps/desktop/src-tauri/.webview2/EBWebView
cargo run --locked -p gen-notices                      # 清单 + 全文（--check 必须为 0）
cd frontend; npm run desktop:bundle; cd ..             # → target/release/bundle/nsis/Clearner_<version>_x64-setup.exe
```

`desktop:bundle` = `tauri build --config src-tauri/tauri.packaging.conf.json -- --locked`：打包配置只在 overlay `apps/desktop/src-tauri/tauri.packaging.conf.json`（基础 `tauri.conf.json` 保持 `bundle.active = false`，否则每次 `cargo build` 都把约 1 GB 资源复制到 `target/release/`）。安装布局（架构 §16.1）：`$INSTDIR = %LOCALAPPDATA%\Clearner\`（NSIS `currentUser`，免管理员）下 `clearner.exe`、`content/`、`.toolchain\ucrt64\ | files.json | licenses.txt | report.json`（`resources` 五条映射，**绝不**映射整个 `.toolchain/`——会带上 `cache/` 里的 100 MB 下载包；`ucrt64` 目标目录名不能改，`files.json` 的 `root` 是它）、`.webview2\EBWebView\`（`webviewInstallMode: fixedRuntime`，`path` 只能是纯相对名，Tauri 运行期 `exe_dir.join(path)`）。单语言简体中文 + `nsis/SimpChinese.nsh`（上游 tauri-cli 同名文件的整份复制，**只允许 `deleteAppData` 一处不同**；升级 `@tauri-apps/cli` 时与上游 diff）。不签名（TBD-19）：overlay 里没有任何签名键位，`apps/desktop/src-tauri/tests/packaging.rs` 钉住这一点。首次打包 tauri 会从 GitHub 下载 NSIS 3.13 与 `nsis_tauri_utils` 插件到 `%LOCALAPPDATA%\tauri\`（下载超时时可用镜像手动取，zip 与 DLL 的 SHA-256 / SHA-1 由 tauri 校验，放回同一目录即可）。CI 侧 `.github/workflows/release.yml`（`v*` tag 或手动）产出同一文件作为 artifact。

tauri-driver 冒烟（手动，不进 CI；结论写入 `docs/phase-2-report.md` §5.5（2(a)）与 §10（2(b)），历史记录在 `docs/phase-1-report.md` §5.5 与 `docs/phase-0b-report.md`）：

```powershell
cargo install tauri-driver                      # 2.x
# msedgedriver 与本机 WebView2 运行时同版本，解压到 target/msedgedriver/msedgedriver.exe（或设 MSEDGEDRIVER）
cd frontend; npm run smoke                      # 77 项：建档 → 学习路径 → 练习列表 → 进题 → 键入/自动保存 → 运行/提交 → 路径反映完成 → 教程目录/标记已读 → 测验作答/提交/历史 → 用户切换 / 重命名 / 删除档案 → 设置（许可四组 / gcc 许可全文 / 工具链校验记录与重新校验 / 字号）→ 关闭握手 → 重开恢复（历史摘要）→ 清空进度 → 单实例 → 再次关闭
$env:CLEARNER_SMOKE_EXE = "<repo>\target\release\clearner.exe"; $env:CLEARNER_SMOKE_EMBEDDED = "1"; npm run smoke   # 跑发布态 exe，不起 vite
$env:CLEARNER_SMOKE_EXE = "$env:LOCALAPPDATA\Clearner\clearner.exe"; $env:CLEARNER_SMOKE_EMBEDDED = "1"; npm run smoke   # 对已安装的 exe 跑 = 安装验收的自动化部分
```

冒烟把数据目录隔离到 `target/smoke-data`、driver 日志写到 `target/smoke-driver.log`；退出码 0 表示全部断言通过。应用数据目录由 `CLEARNER_DATA_DIR` 覆盖（测试、冒烟、开发态都用它），默认 `%LOCALAPPDATA%\com.clearner.desktop`（== `tauri.conf.json` 的 `identifier` == NSIS 卸载器的 `${BUNDLEID}`；与安装目录 `%LOCALAPPDATA%\Clearner` 分离）；日志在 `<数据目录>\logs\clearner.log.<日期>`（按天轮转、保留 7 份，启动期清扫到总量 ≤ 32 MiB，只认这个文件名形态），debug 构建或设置 `CLEARNER_TRACE` 时同时写 stderr。

## 核心架构与数据流

### 依赖边界

```text
judge-cli ─────→ judge-core ←───── judge-windows
    │                  ↑                  │
    └──────────────────┴── 组装 ToolchainConfig / WindowsExecutor

content ────────────────────────────────────→ judge-core（只复用 OperationError 做错误映射）
content-lint ──→ content / schemas/*.json + application::toolchain（回归段复用 judge-core / judge-windows）

clearner-desktop ──→ application ──→ storage ──→ judge-core（只复用 ResourceLimits）
                        │        └──────→ judge-core / judge-windows（组装 JudgeService，内存上限 256 MiB 由这里注入）
                        ├──→ quiz-core（只复用 score / canonical_answers；QuizMeta → QuizKey 与错误码映射在 application）
                        ├──→ content（只读索引；用例由 content_source 映射成 TestCase）
                        └──→ packaging/third-party-notices.json + packaging/license-texts.json（include_str! 编译期内嵌，不读磁盘）
                        └── 不依赖 Tauri；桌面层只做参数转换、事件转发与窗口生命周期

fetch-toolchain：独立工具，产出 .toolchain/ucrt64 + .toolchain/files.json，不参与判题流程
fetch-webview2：独立工具，产出 apps/desktop/src-tauri/.webview2/EBWebView（固定版运行时），只有 tauri build 用
gen-notices：独立工具，读 Cargo.lock / frontend/package-lock.json / packaging/toolchain.lock.json / packaging/webview2.lock.json，
             产出 packaging/third-party-notices.json + packaging/license-texts.json；只在开发期运行，应用只内嵌它的产物
```

- `judge-core` 是平台无关层，禁止依赖 Tauri、Windows API 或平台专用 crate。它也不读取内容仓库：源码、题目、用例和资源限制全部由调用方注入 `JudgeRequest`。
- `quiz-core` 同理是平台无关的纯评分 crate（只依赖 serde / serde_json / thiserror）：输入 `QuizKey` + `Answers`，输出 `ScoreResult`，不读内容目录、不碰数据库、不知道 user / session。QUIZ-004 的判分规则与 QUIZ-005 的防御性复查只在这里，application 不另写一套。
- `judge-windows` 实现 `judge-core::ProcessExecutor`，集中容纳 Win32 和 `unsafe`。workspace 默认 `unsafe_code = "forbid"`，不要为绕过该边界把 unsafe 扩散到其它 crate。
- `judge-cli` 负责参数与文件适配、工具链定位和依赖组装；判题决策仍属于 `judge-core`，不要在 CLI 中另写一套分类逻辑。
- `judge-core` 测试通过 mock executor 驱动编译/运行分支；`judge-windows` 和 CLI matrix 测试才执行真实 Windows 进程与 GCC。
- `storage` 是唯一写 SQL 的 crate（sqlx + 迁移 + 代码文件原子写 + 崩溃恢复）；`application` 负责用例编排、`(userId, problemId)` 临界区、Task Manager、关闭闸门、学习路径派生（`learning::derive_learning_path` 纯函数）、教程进度与每用户设置，以及 1(c) 的会话轮换（`session::SessionRing`）、应用级协调区、`QuizService`、`account::{switch_user, clear_progress}` 与 `notices`，以及 2(a) 的 `account::{rename_user, delete_user}`、工具链自检（`boot::{check_toolchain, verify_toolchain}` + `toolchain::ToolchainFiles`，校验记录存 `app_settings` KV）与内嵌许可清单（`notices::ThirdPartyNotices`），以及 2(b) 的 `notices::license_text`（编译期内嵌的许可全文，`OnceLock` 索引首次调用才建）；`clearner-desktop` 只有 Tauri 命令、事件转发和关闭握手，业务判断不要写在命令里。
- `content` 只读内容包（结构 + 语义校验，不依赖平台、Tauri 或 JSON Schema）；`application::content_source` 负责定位目录、把 `CaseSpec` 映射成 `judge_core::TestCase`。运行期不做 Schema 校验，Schema 只给 `content-lint`。
- 工具链定位逻辑同时存在于 `judge-cli` 与 `application::toolchain`（有意复制，避免 application 依赖 CLI）；改一处要同步另一处。`content-lint` 直接复用 `application::toolchain`，不要写第三份。`files.json` 的结构体同样有两份同形定义（`tools/fetch-toolchain/src/files.rs` 的 `FileManifest` 与 `crates/application/src/toolchain.rs` 的 `ToolchainFiles`，都 `deny_unknown_fields`），由共享夹具 `tests/fixtures/toolchain-files/minimal/` 钉死；改字段或指纹算法两侧一起改。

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

### 桌面骨架数据流

```text
前端 gateways/ipc.ts ──invoke──▶ clearner-desktop commands.rs（33 个命令）──▶ application（CodeService / JudgeManager / UserService / ProblemService / LearningService / TutorialService / SettingsService / QuizService + account::{switch_user, rename_user, delete_user, clear_progress} + boot::{check_toolchain, verify_toolchain} + notices::{third_party_notices, license_text}）──▶ storage / JudgeService / ContentPack / quiz-core
前端 gateways/events.ts ◀─listen── events.rs（judge-event / close-requested / toolchain-status；judge-core 事件原样透传）
```

前端唯一装配点是 `frontend/src/gateways/index.ts`（`createGateways(call)` + `createEventListeners(listen)` → `{ gateways, eventListeners }`），store 一律从 `../gateways` 导入；Playwright E2E 的 MockGateway 通过 `vite --mode e2e` 的别名换成 `e2e/mock/index.ts`，不在业务代码里留分支。

- 路由（`lib/router.tsx`，hash 路由，按路由 `lazy` 分包；路径常量在 `lib/routes.ts`，因为被 `router.tsx` 静态 import 的 `AppLayout` 也要用它们，放回 `router.tsx` 会循环 import）：`/profile` 建档页（`needsProfile` 时必经）→ `/` 学习路径（`get_learning_path`；`LearningPathPage` **不得 import react-markdown / ProblemPanel**，首屏体积）→ `/problems` 练习列表（`list_problems`，筛选透传后端，按 `(unitId, lessonId)` 分组）→ `/problems/:problemId` 工作区（`load_code` 与 `get_problem` 并行）→ `/tutorials/:tutorialId` 教程页 → `/quizzes/:quizId` 测验页（`get_quiz` 与 `get_quiz_history` 并行，打点 `quiz-ready`）→ `/settings` 设置页；`*` → `/`。`WorkspacePage` 用 `useBlocker` 在离开路由前 `flush(problemId)`，失败则阻止跳转。
- 启动：`main` 记 `Instant` → 单实例插件（第一个注册）→ `setup`：初始化日志（`WorkerGuard` 放进 `AppState`，先 `sweep_logs` 清扫）→ `application::bootstrap`（打开 DB、迁移、启动期清扫、读上次关闭标记、**严格加载内容包**，任一内容问题即 `CONTENT_CORRUPT` 不启动）→ 工具链自检在后台 `spawn`（`check_toolchain` → 发 `toolchain-status` → 仍为 `Checking` 则 `verify_toolchain`，进度按同一事件推送）→ 前端 `get_boot_context` 决定进建档页还是学习路径。前端打点 `boot-context` → `learning-path-ready`（首屏）→ `workspace-ready`（进题）。
- 保存：前端 `AutosaveController` 800 ms 去抖（组合态不入队）→ `saveStore.enqueue` 入队瞬间冻结 `{source, userContext, generation, revision}` → 每题串行 → `save_code` → 临界区内校验版本 → `storage.save_code`（写 tmp → fsync → rename → 事务推进 revision）。
- 判题：运行/提交前前端先 `flush`（SAV-004，失败则阻止）→ `start_judge`（临界区内校验并用请求 `source` 保存推进 revision，再用请求字节 + 内容包用例构造 `JudgeRequest`）→ 事件驱动 `judgeStore`（按 `taskId` 过滤、`sequence` 去重、终态取 `finalReport`）→ 两个终态收口（`finish` / `force_finish`）都写 `submission_summaries`，SUBMIT + AC 另写 `completed_at`；落库失败只置 `persisted=false`，结果照常下发。
- 关闭：`CloseRequested` → `prevent_close` → `close-requested{attemptId}` → 前端 `flushAll`（先 `await` `saveStore.registerFlushHook` 注册的异步钩子，如教程阅读位置、测验草稿；再等保存队列）→ 全部成功 `confirm_close`（关闸 → 取消任务 ≤5 s → 写 clean 标记 → 刷日志 → `exit(0)`）/ 任一失败 `cancel_close`（窗口保留）；前端 8 s 未响应按非 clean 退出。
- 切换 / 清空（1c）：前端先 `flushAll`（按旧会话写回去抖中的修改、阅读位置、测验草稿；失败则不切换 / 不清空）→ `switch_user` / `clear_progress`（关闸 → 协调区写锁 → 会话 → 判题必须 `Idle`，否则 `USER_SWITCH_BLOCKED`）→ 写库 → 轮换会话 → 返回完整 `BootContext` → `applyBootContext` → `Root` 按 `sessionId` 的 `useLayoutEffect` 清空用户范围 store（`stores/reset.ts`）→ 回学习路径页随新上下文重载。在途旧请求回来报 `SESSION_EXPIRED` 时由 `lib/session.ts` 集中通知 → `bootStore.refresh()`。
- 测验（1c）：`QuizPage` 并行 `get_quiz`（带当前版本草稿）+ `get_quiz_history`；作答变化 800 ms 去抖 `save_quiz_draft`，另注册 flush 钩子在 unmount / 关闭握手 / 切换前写回；提交 `submit_quiz{quizId, clientAttemptId, answers}` → 后端同事务插入成绩 + 删草稿 → 结果态渲染逐题解析；`Root` 随 `userContext` 拉 `judge.current`，`WorkspacePage` 在 `lastReport === null ∧ lastTaskId !== null` 时拉 `get_judge_result` 渲染历史摘要（`section[data-summary="history"]`，只有摘要没有逐用例表）。

## 不可破坏的判题契约

- 任务级状态与用例级状态是两套枚举，不能混用；`PUBLIC_PASSED` 是任务状态，`PASSED` 是用例状态。
- 非零退出码判 RE，即使 stdout 匹配也一样；但只要存在限制事件，就以限制事件为准，不用被终止进程的退出码判 RE/WA。
- 多个限制事件按首次观察时间排序；时间相同按 `OLE > MLE > TLE`。修改这里时同步 SRS 7.6 与架构 10.6。
- 隐藏用例的 DTO、事件和报告不得包含输入、期望输出、实际输出或首个差异。大输出在后端截断，而不是发送完整内容后由 UI 隐藏。
- 展示输出保留原始换行形态；比较时才执行 BOM 剥离、CRLF→LF、行尾空格/Tab 去除和末尾空行去除。不要忽略行首空白或做数值近似。
- 编译器使用绝对路径，不从用户 PATH 回退到系统 GCC/MSVC/WSL。编译环境从零构造并固定 `LC_ALL=C`、`LANG=C`；学生运行环境不含 PATH。
- 默认编译参数中的静态链接和 `-D__USE_MINGW_ANSI_STDIO=1` 是实测后的兼容要求，不是可随意删减的冗余参数；后者影响 UCRT 下 `long double` 的 `printf`/`scanf`。
- `SYSTEM_ERROR` 必须带 `systemErrorCode`，非系统错误不得携带。工具链/执行器故障不能归类为学生 CE。

## 桌面骨架契约

- 单实例插件必须是 `Builder` 上第一个注册的插件，`setup` 里才能打开数据库；第二实例在插件初始化阶段就 `exit(0)`，不会进 `setup`。
- 关闭决定权唯一在 Rust 侧（`window.rs`）；前端不要再接 `@tauri-apps/api/window` 的 `onCloseRequested`，否则会出现两个决策者。`confirm_close` 之后进程即退出，不返回。
- `frontend/src/gateways/types.ts` 是 `judge-core::protocol`、`application` DTO 与 `apps/desktop/src-tauri/src/dto.rs` 的手工镜像：改任一处必须同步改其它处；`apps/desktop/src-tauri/tests/dto.rs` 固定线上 JSON 形状（camelCase、`type` 判别名、隐藏用例 I/O 字段省略）。命令参数保持平铺，一个顶层键对应一个命令参数。
- `revision`/`generation` 是 If-Match 语义：前端传**它看到的**版本，后端与当前行比较，不一致 → `STALE_REVISION`/`STALE_GENERATION`，一致则写入 `revision + 1` 并在 `CodeRow` 返回；前端只用返回值推进本地版本，不要自己 `+1`。
- 前端只按 `OperationError.code` 分支，不解析 `message`（§8.5）；`STALE_*` → `needsReload`，不是系统故障。
- `get_judge_result` 返回 `JudgeResult | null`：最近任务带完整 `report`，重启后只有摘要的任务只带 `summary`，不存在或非本人 → `null`，不借用错误码。摘要（`SubmissionSummary`）与报告一样永不含用例 I/O。
- 前端只做展示与编排：判题分类、结果优先级、错误码全部来自后端；前端不要自己推断 AC/WA。
- 隐藏用例的 I/O 字段在 Rust 序列化时已省略；前端对隐藏用例永远不要读取 `input/expected/stdout/stderr/firstDiff`，日志同样不记用例内容。
- `CLEARNER_DATA_DIR` 用于测试、冒烟与开发态隔离；不设时写 `%LOCALAPPDATA%\com.clearner.desktop`（== `tauri.conf.json` 的 `identifier` == NSIS `${BUNDLEID}`，由 `apps/desktop/src-tauri/tests/data_dir.rs` 钉死；改名 = 换数据目录，没有迁移）。任何测试都不得碰真实数据目录。唯一不受它控制的是 WebView2 用户数据目录 `<identifier>\EBWebView\`（Tauri 按 `app_local_data_dir()` 放置，只是缓存；对安装后的 exe 跑冒烟也会写它）。
- 冒烟断言用 `data-judge`、`.display-name`、`.save-state-*`、`.toolchain-*`、`.cm-content`、`data-problem-id`（学习路径 / 列表 / 教程页的题目链接与题面面板都有，列表项另带 `data-completed`；跨页同名钩子用 `data-route="learning-path|problems|workspace|tutorial|quiz|settings"` 限定）、`data-recommended-type / data-recommended-id / data-all-completed`、`data-unit-id / data-unit-status`、`data-lesson-id / data-lesson-status / data-tutorial-read`、`data-tutorial-id`、`data-quiz-id / data-quiz-status`、`.toc button[data-anchor]`（当前项 `aria-current="location"`）、`[data-read]`、`button.mark-read`、`#font-size`、`pre[data-sample="input|expected"]`、测验页 `[data-route="quiz"][data-quiz-id][data-quiz-state="answering|result"]` / `data-quiz-score / -total / -passed / -history-count` / `fieldset[data-question-id] input[data-option-id]` / `button[data-quiz-submit]` / `[data-correct]` / `.outcome-explanation` / `[data-answered-count]` / `button[data-quiz-retake]`、用户菜单 `.workspace-header button[data-user-name]` / `.user-menu [role='menuitem'][data-menu-id$='-switch']`（antd 6 `Dropdown` 的 `classNames.root`）/ `[data-switch-user] li.user-item[data-user-id][data-current]` / `button[data-switch-to]` / `button[data-rename-user={id}]` / `form[data-rename-form={id}]` / `button[data-rename-submit]` / `button[data-rename-cancel]` / `[data-rename-error={code}]` / `button[data-delete-user={id}][data-delete-disabled-reason]` / `[data-delete-error={code}]` / `[data-switch-error]` / `.ant-modal.confirm-delete-user-step-1 / -2` / `#display-name`、设置页 `[data-settings-section="about|toolchain|notices|clear"]`（四个 `section` 各带一个值；「关于」与「工具链」区都有 `dl.settings-info`，选择器必须先限定 section）/ `[data-toolchain-state]` / `[data-toolchain-progress][data-done][data-total]` / `[data-toolchain-verified][data-verified-at][data-file-count]` / `ul[data-toolchain-detail] li[data-integrity-path]` / `[data-toolchain-repair]` / `button[data-toolchain-verify]` / `[data-notices-group="toolchain|rust|npm|webview2"][data-notice-count]` / `li[data-notice-name]` / `.notice-license-unknown` / `button[data-notices-expand]` / `button.notice-text-toggle[data-license-text][data-license-group][data-license-state="closed|loading|ready|missing|failed"][aria-expanded]` / `pre.license-text[data-license-text-body][data-text-id][data-file-name]` / `[data-license-text-missing]` / `[data-settings-section="notices"] button[data-notices-load]` / `pre.notices[data-notices-text]` / `[data-notices-unavailable]` / `[data-settings-section="clear"] [data-clear-user]` / `button[data-clear-start]` / `.ant-modal.confirm-clear-step-1 / -2`、工作区 `section[data-summary="history"] [data-summary-status]` 等稳定钩子，不依赖中文文案；改这些钩子要同步 `frontend/scripts/smoke.mjs`。WebDriver 的 `getText()` 会带上 CSS `::before` 的文字，比对前先剥掉标签。
- 布局高度链 `html/body/#root → .app-shell{height:100%} → .app-body{flex:1;min-height:0} → main{flex:1;min-height:0}` 是工作区三栏、教程正文滚动、阅读进度判定的前提：antd `<App>` 必须写 `component={false}`（默认包裹层 `div.ant-app` 没有高度，会把整条链打断成整页滚动）；页面里再包任何无高度的 wrapper 也会同样打断。

## 内容包契约（阶段 1a）

- 内容包是**只读磁盘目录** `content/`，不内嵌进 exe。定位顺序：`CLEARNER_CONTENT_DIR`（须绝对路径且含 `manifest.json`，否则 `CONTENT_NOT_FOUND{reason}`）→ `<exe_dir>/content` → 从 `current_exe()` 向上找 `content/manifest.json`（dev 下 `target/debug` → 仓库根）。安装包（2(b)）把 `content/` 放在 `<exe_dir>/content`，命中第二条候选，不需要再加定位逻辑（架构 §16.1）。
- `ContentPack::load` 是严格加载：任一问题 → `CONTENT_CORRUPT`（桌面 `setup` 不带半套内容启动）。`load_with_report` 一次返回全部 `Issue{kind, path, message}`，`IssueKind` 对应 content-lint 的检查项；新增校验时归到已有 kind，不要另起一套。
- ID 语法 `^[a-z0-9][a-z0-9-]{0,63}$`，且不能是 Windows 保留名（`con` `prn` `aux` `nul` `com1-9` `lpt1-9`）；目录名必须等于 `id` 字段。
- 编码规则分两层：运行期对 Markdown 剥 BOM、对 JSON 拒绝 BOM；`content-lint` ⑧ 对任何文件都拒绝 BOM 与 CRLF。写内容文件一律 UTF-8 无 BOM + LF（Write 工具默认输出 LF）。仓库根 `.gitattributes`（`* text=auto eol=lf`）让 checkout 在任何 `core.autocrlf` 下都是 LF：GitHub 托管的 Windows runner 系统级 `autocrlf=true`，没有它 CI 上 ⑧、`gen-notices --check`（lock 的 SHA-256）与 packaging 测试全挂（run 52891970826），不要删。
- 教程标题锚点写成 `## 标题 {#anchor-id}`：**正文禁止一级标题**（教程标题来自 `meta.json`），每个标题必须带合法且同教程内唯一的 `{#id}`，锚点 ID 同内容 ID 语法，记号必须在行尾；`parse_headings` 跳过 ```` ``` ```` 围栏（C 教程第一行就是 `#include`）。前端 `lib/remarkExplicitAnchors.ts` 必须与它得到同一锚点集合：`tests/fixtures/markdown-headings/`（`anchors.md` + `expected.json` + 24 篇真实教程快照 `repo-anchors.json`）由 Rust 与 Vitest 双向比对，改任何教程标题两侧测试同时失败，确认后重新生成快照。
- 可运行示例：```` ```c runnable ```` 围栏，其后可紧跟 ```` ```input ```` 与 ```` ```expected ````；无 `expected` 只要求能编译。lint ⑨ 用真实 GCC 跑它们。
- 公开样例**只在** `statement.md` 的成对 ```` ```sample-input ```` / ```` ```sample-expected ```` 围栏里（无输入题的输入围栏留空），lint ⑥ 保证与 `tests/public.json` 逐条一致；前端 `ProblemPanel` 只渲染围栏，不要再从 `publicCases` 另列一份。
- 用例规则：公开 1–2、隐藏 5–8、编号从 1 连续；`ProblemDetail` 只带 `publicCases`，永远没有 `hiddenCases` / `solution` / `explanation`；解答走 `get_solution`（用户请求后，RST-008）。
- 完成事实 `completed_at` 只由 SUBMIT + AC 写入（JDG-009）；`completed_content_version` ≠ 当前版本 → `contentUpdated=true`，只提示不撤销。
- `reset_code` 用 generation 守卫（`WHERE generation = old`）：成功后 `generation + 1`、`revision = 1`、文件 = 模板、`completed_at` 不动；不要改成复用 `save_code` 的 `revision >` 守卫。
- 内容测试策略：**非法内容包不单独入库**。把 `tests/fixtures/content/valid-minimal` 复制到临时目录后只改一处，期望紧跟变形写在一起（`crates/content/tests/content.rs` 与 `tools/content-lint/tests/lint.rs` 各有一个 `copy_fixture()`）。Schema 反向夹具放 `tests/fixtures/schema-negative/<schema>/`，文件名说明破坏了哪条规则，测试遍历目录逐个断言被拒绝。
- 修改 `content/` 后必跑：`cargo test --locked -p content --test content`、`cargo test --locked -p content-lint --test lint`、`cargo run --locked -p content-lint -- --profile coverage`；三者都过才算内容改动完成。改 `schemas/*.json` 时同步 `crates/content/src/models.rs` 的 serde 类型并补一个反向夹具。

## 学习路径与教程进度契约（阶段 1b）

- `derive_learning_path` 是纯函数（`crates/application/src/learning.rs`）：输入内容包 + 该用户的 `problem_progress` / `tutorial_progress` 行，输出状态树与推荐项。改 SRS LRN-012～014 或架构 §9.1 时同步这里和它的单元测试；完成状态永远是派生值，不落库。
- 推荐**按单元推进**（LRN-014）：manifest 顺序第一个未全部完成的大单元内依次「第一个未完成小单元 → 第一道未完成综合练习 → 未通过的测验」，不跨单元；全部完成 `recommendedItem: null ∧ allCompleted: true`。1(c) 起测验成绩来自 `quiz_attempts`（`learning::quiz_outcome_map`，语义见下文「阶段 1(c) 契约」），路径页测验节点是指向 `/quizzes/:id` 的 `Link`，DTO 形状与 1(b) 相同。
- `LearningService::path` 固定 3 条查询（`progress_rows` + `tutorial_progress_rows` + `quiz_outcome_rows`），不得按小单元 / 测验逐个查询（NFR-PERF-004）。
- 已读判定 (a)「到底 ∧ 累计停留 ≥ 30 s」只按本次访问计、只在页面可见时累计（纯逻辑在 `lib/readingProgress.ts`，`useReadingProgress` 只做接线）；(b)「标记为已读」。两者都走 `update_tutorial_progress{readState, anchorId}`。
- `tutorial_progress` upsert：`read_state = MAX(旧, 新)`（已读只升不降）、`last_anchor = COALESCE(新, 旧)`（`anchorId = null` 不动位置）。位置只在 unmount / 关闭握手（`saveStore.registerFlushHook`）时写，无周期写；「标记已读」发 `anchorId: null`，只升已读不动位置；与上次已写值相同不发；恢复滚动不触发写。
- `anchorId` 不在该教程锚点集合 → `CONTENT_CORRUPT{reason: unknown-anchor, tutorialId, anchorId}` 且不写入；关闸后 `update_tutorial_progress` 被拒（与 `save_code` 一致）。`TutorialService::get` 是唯一读教程 `index.md` 的地方。
- DTO `Option` 一律序列化为 `null`（`recommendedItem`、`lessonId`、`lastAnchor`、`lastScore`；`OperationError.detail` 例外）；枚举 `SCREAMING_SNAKE_CASE`，`recommendedItem` 用 `type` 判别名（`LESSON` / `COMPREHENSIVE_PROBLEM` / `QUIZ`）。改 `types.ts` / application DTO / `dto.rs` 三处同步。
- 每用户设置只有 `font_size`（12–28；常量在 `application::settings`，`settingsStore` 镜像）：白名单由 `SettingsPatch` 字段决定，其它键既不接收也不落库；越界到后端 → `INTERNAL_ERROR{reason: invalid-font-size}`。前端即时写、乐观更新、失败回滚；设置页 `InputNumber` 用本地草稿（失焦 / 回车 / 步进才提交，避免中间值 "2" 写库），编辑器 `Ctrl+=` / `Ctrl+-` 共用 `setFontSize`，CodeMirror 以 Compartment 重配置字号、不重建编辑器。
- tsconfig `exactOptionalPropertyTypes`：不给可选属性传 `undefined`，用条件展开 `{...(x ? { prop: v } : {})}`。
- hash 路由下目录跳转用按钮 + `scrollIntoView`（`<a href="#id">` 会被当成路由），标题 `id` 来自 remark 插件写入的 `node.data.id`；`.tutorial-body` 是滚动容器，标题 `scroll-margin-top` 要小于 `useReadingProgress` 的 8 px 提前量，跳转后当前项才会高亮。
- 教程 / 题面里的外链用 `MarkdownLink`：只显示「文本（地址）」的 `<span>`，不产生 `target` / `onclick`（架构 §13.3）。
- 改教程标题、派生规则或学习路径 DTO 后必跑：`cargo test --locked -p application`、`cargo test --locked -p content --test content`、`cargo test --locked -p clearner-desktop`、`cd frontend; npm run test`；冒烟第 5–10 / 30–36 / 46–49 项覆盖路径 / 教程 / 设置。

## 阶段 1(c) 契约：测验 / 会话 / 清空 / 许可 / E2E

- 会话没有表：`SessionRing`（`crates/application/src/session.rs`）是进程内一个随机 ID，`UserContext.sessionId` 与它比对；`switch_user` / `clear_progress` 成功后 `rotate()`，此前发出的所有 `UserContext` 立即 `SESSION_EXPIRED`。各 service 不再各存一份 `session_id`，统一经 `users.check_session(ctx)`。
- 应用级协调区 `coordination: Arc<tokio::sync::RwLock<()>>`：**所有写命令**（保存 / 重置 / 启动判题 / 提交测验 / 暂存草稿 / 教程进度 / 设置 / 建档）在 `gate.check()` 之后、`check_session` 之前取 `read()`，彼此互不阻塞；`switch_user` / `clear_progress` 取 `write()` 并要求 `judges.is_idle()`（`Active` / `Cancelling` 都算忙 → `USER_SWITCH_BLOCKED{reason: judge-active}`，旧上下文照常可用、不写任何数据）。锁顺序固定 `gate → coordination → session → 各服务内部锁`；`SessionRing` 用 std 锁、锁内不 await；`start_judge` 的读锁在 spawn 前释放，不跨任务。新增写命令必须照此取读锁，否则与切换 / 清空不再互斥（架构 §9.3）。
- `switch_user` 与 `clear_progress` 都返回完整 `BootContext`，轮换与组装在同一把写锁内完成；前端与 `SESSION_EXPIRED` 重引导共用 `applyBootContext` 一条路。两者都是 `account.rs` 的自由函数（与 `boot_context` 同构，避免服务间 `Arc` 循环）。
- `clear_user_progress` 是单事务：`problem_progress` 不删行，`generation + 1`、`revision + 1`、清完成事实与 `last_task_id`（代码文件保留）；再删 `submission_summaries` / `tutorial_progress` / `quiz_attempts` / `quiz_drafts`；不动 `user_settings`、不动其它用户。内存里的上一份判题报告同时丢弃（`forget_last_report`），否则 `get_judge_result` 仍能查到清空前的结果。
- `quiz-core` 只做纯评分：`QuizKey` 由 `content::QuizMeta` 映射而来，`score()` 按 QUIZ-004 判分、按 QUIZ-005 防御性复查（多选也要求 ≥ 2 个正确项，与 `content::validate` 一致）。错误映射固定：判分键矛盾 → `QUIZ_CONTENT_INVALID{stage: "key"}`；答案引用非法（未知题 / 未知选项 / 重复选项 / 单选多选）→ `{stage: "answers", field, reason}` 且**不建任何记录**；`client_attempt_id` 空 / > 64 字符 → `INTERNAL_ERROR{reason: invalid-client-attempt-id}`；存储故障 → `QUIZ_STORAGE_FAILED`（`Connect / Migration / Corrupt` 保留原码），绝不映射成判题 `SYSTEM_ERROR`。
- 幂等：`quiz_attempts` 以 `(user_id, client_attempt_id)` 唯一，`answer_digest` = `canonical_answers`（题 id 排序、选项排序去重）。同 id 同摘要 → 原样返回已存 `result_json`；quiz_id 或摘要不同 → `QUIZ_ATTEMPT_CONFLICT`。插入 + 回读 + 删草稿在一个事务。前端一次提交动作一个 `crypto.randomUUID()`，`QUIZ_STORAGE_FAILED` / `INTERNAL_ERROR` 重试复用同一 id（`quizStore` 的 `REUSE_ATTEMPT_ID_CODES`），其余错误换新 id。
- 成绩 append-only：`storage::quiz` 只有 insert / select，**唯一**的 `DELETE FROM quiz_attempts` 在 `clear_user_progress` 事务内（架构 §12.2）。`result_json` 只存提交后可展示的快照（每题得分 / 正确答案 / 解析），不含 user_id / sessionId。
- 学习路径成绩语义（`learning::quiz_outcome_map`）：`passed` = 任一版本曾通过；`lastScore` = 最新一条（任意版本）；`bestScore` = **仅当前 content_version** 内最高，无则 `null`。`get_quiz_history` 返回全部版本、`submitted_at DESC`；`get_quiz_result(attempt_id)` 不存在 / 非本人 → `null`。
- `QuizView` 永不带 `correct` / `explanation`（QUIZ-003），两者只在提交后的 `QuizAttemptDetail` 出现；草稿只在 `content_version == 当前` 时回传，提交消费草稿。前端 `quizStore.writeDraft` 在 `view === null` 时不写（空答案会覆盖已存草稿）。
- `get_third_party_notices` 不带 `user_context`，永远不返回错误：`available` / `text` 只描述 MSYS2 的 `licenses.txt`（工具链缺失 / 文件不存在 / 读失败一律 `available = false`，INS-003）；2(a) 起它还带编译期内嵌的 `toolchain / rust / npm` 三组结构化条目（见「阶段 2(a) 契约」），2(b) 起加 `webview2` 第四组；许可全文走另一条命令 `get_license_text`（见「阶段 2(b) 契约」）。清单路径由 `toolchain::locate()` 的父目录推出，不硬编码 `.toolchain`。
- `judgeStore.cancel` 与 `JudgeFinished` 有竞争：终态事件先到时不得再把 `phase` 置回 `cancelling`（`state.taskId === taskId && state.phase !== null` 才置）。
- Playwright E2E（`frontend/e2e/`，`npm run test:e2e`）跑的是 `vite --mode e2e` 下的浏览器页面 + MockGateway，不经过 Tauri IPC 与 GCC；真实 IPC 仍只有手动冒烟。别名正则必须锚定 `^(?:\.\.?\/)+gateways$`，否则 `gateways/types` / `gateways/ipc` 被劫持（表现为 `toIpcError` 为 undefined）。`baseURL` / `server.host` 用 `127.0.0.1`（本机 Vite 的 `localhost` 只听 `::1`）。用例一律用真实点击导航，`page.goto` 只用于刷新（hash 路由下直接改 `location.hash` 不触发路由重渲染）。故障 / 竞争场景由 `window.__clearnerMock.scenario(name)` 切换：`judge-active` / `switch-blocked` / `quiz-conflict` / `quiz-storage-fail` / `notices-unavailable` / `toolchain-corrupt`。mock 文件放 `e2e/`（`src/` 之外，生产包不可能包含），`check:offline` 再查一遍 dist 不含哨兵。
- `Root` 清空用户范围 store 的 effect 必须是 `useLayoutEffect`（按 `sessionId`）：页面载入数据的 `useEffect` 在被动 effect 阶段才跑，若在它们之后清空，载入结果会被当作旧序号丢弃、页面停在空白。
- 冒烟 / E2E 点 antd `Modal` 内的按钮前先等动画停稳（`waitForStill`：连续两次轮询的 `getElementRect` 相同），zoom-in 期间 `elementClick` 会落到遮罩上；`Dropdown` 浮层挂 body，菜单项在 `body` 下找。
- 改测验 / 会话 / 清空相关代码后必跑：`cargo test --locked -p quiz-core`、`cargo test --locked -p storage --test quiz`、`cargo test --locked -p application`、`cargo test --locked -p clearner-desktop`、`cd frontend; npm run test && npm run test:e2e`；冒烟第 37–45 / 54–65 项覆盖测验 / 切换 / 历史摘要 / 清空。

## 阶段 2(a) 契约：工具链自检 / 档案管理 / 许可清单 / 日志

- 工具链四态 `ToolchainState = Checking | Ready | Missing | Corrupt`，`ToolchainStatus{state, summary, dir, progress, verified, detail}`（`Option` 一律序列化为 `null`：`progress` 只在校验进行中有、`verified` 只在经真实 (b) 级通过的 `Ready` 有、`detail` 只在 `Corrupt` 有）。前端只认 `state === "ready"` 为可判题；`corrupt` 与 `missing` 都禁用运行 / 提交，提示「修复方法见设置 → 工具链」。
- 启动期 (a) 级 `check_toolchain`（`boot.rs`）：定位 → `ToolchainFiles::read`（读 `<工具链目录>/../files.json`，即 `.toolchain/files.json`）→ `check_key_files`（清单里 `bin/` 下全部 + 文件名以 `cc1` 开头的条目，只查存在与大小，不枚举磁盘）→ 与 `app_settings` KV 里的 `IntegrityRecord` 比对**三元组**（`appVersion` + `lockSha256` + 指纹）→ 全同则 `Ready`（缓存命中，约几毫秒），否则停在 `Checking` 等 (b)。定位失败才是 `Missing`；**清单缺失 / 损坏 / 根目录名不符是 `Corrupt{stage: manifest, reason: missing|invalid|root-mismatch}`**，不是 `Missing`——目录在但清单不对，要按损坏处理。
- (b) 级 `verify_toolchain`（`boot.rs`，`lib.rs` 在 `Checking` 时接着 `await`，设置页 `verify_toolchain` 命令手动触发）：全程持 `verify_lock`（同一时刻只有一次校验）；状态为 `Missing` 时先重跑一次 (a)（用户装好工具链后手动点）；`spawn_blocking` 跑 `verify_full` 全量 SHA-256（每 256 个文件查一次关闸），字节进度经 `on_progress` 推送整份状态、按 `PROGRESS_INTERVAL = 100 ms` 节流。`Intact` → 写 KV 缓存 + `Ready`（写失败只 warn，不影响本次可用）；`Damaged` → `Corrupt{stage: full}`；关闸 → `Aborted`，**不写缓存也不改状态**。debug 构建的 sha2 慢 ~7 倍（全量 10.7 s vs release 1.5 s），只是开发态现象。
- `start_judge` 的门禁 `ensure_toolchain_ready`（`judge.rs`）：`Ready` 先过 `precheck`（重读清单算指纹与缓存记录比对，不符 → 置 `Corrupt{stage: manifest-changed}` 并返回 `TOOLCHAIN_INTEGRITY_FAILED`）；`Corrupt` → `TOOLCHAIN_INTEGRITY_FAILED{detail}`（`detail` 就是整份明细）；`Checking` → `TOOLCHAIN_UNAVAILABLE{state: verifying}`；`Missing` → `TOOLCHAIN_UNAVAILABLE{state: missing}`。严格模式：(b) 没过之前绝不启动判题。测试注入的 mock 工厂 `verified = None`，跳过 `precheck`。
- `ToolchainIntegrityDetail{stage, reason, missing, unreadable, sizeMismatch[{path, expectedBytes, actualBytes}], hashMismatch, truncated}`：每个列表后端截到 `INTEGRITY_DETAIL_LIMIT = 50` 条、任一被截 `truncated = true`，前端只展示前 20 条。`stage ∈ manifest | manifest-changed | key-files | full | internal`。
- `files.json` 由 `fetch-toolchain fetch` 写在 `.toolchain/`（与 `report.json` / `licenses.txt` 同层，`ucrt64/` 不含自身清单）；指纹 = 对 `files` 按 key 字节序拼接 `"{path}\0{sha256}\n"` 做 SHA-256；`root` 必须等于工具链目录名。两份同形结构体（`fetch-toolchain::files::FileManifest` / `application::toolchain::ToolchainFiles`，都 `deny_unknown_fields`）由 `tests/fixtures/toolchain-files/minimal/` 钉死，改字段两侧一起改。清单外多出的文件忽略（只打印）。
- `rename_user`（`account.rs`）：协调区**读锁**，`gate.check → coordination.read → check_session → 存在 → validate_display_name → 落库`；不改 `userId` / `sessionId`，返回 `UserSummary`。前端 `bootStore.renameUser` 只在目标是当前用户时替换 `displayName`（sessionId 不变，不触发 `Root` reset）。
- `delete_user`（`account.rs`）：协调区**写锁**（与 `switch_user` 的 `exists → set_current` 互斥，且让 `ensure_judge_idle` 与 `start_judge` 的读锁原子）。顺序固定 `gate.check → coordination.write → check_session → 判题必须 Idle → 非当前（`USER_DELETE_BLOCKED{reason: current-user}`）→ 至少留一个（`{reason: last-profile}`）→ 存在（`CONTENT_NOT_FOUND{userId}`）→ storage.delete_user → 返回剩余列表`。**判题进行中复用 `USER_SWITCH_BLOCKED{reason: judge-active}`**（可重试），`USER_DELETE_BLOCKED` 只表示两条不可重试的限制。物理删除：单事务逐表删并计数（FK `ON DELETE CASCADE` 只是兜底），提交后尽力删 `<root>/users/<uid>` 与 `<root>/tmp/<uid>`，失败只 warn。不轮换会话（删的永远不是当前用户）。删除 / 重命名前不需要 `flushAll`。
- 许可清单（INS-006）：`packaging/third-party-notices.json` 由 `cargo run -p gen-notices` 对 lock 确定性生成（无时间戳，`generatedFrom` 记各 lock 的 SHA-256；条目按 `(name, version)` 去重、按 name 排序；`licenseFile` / `repository` 为 `None` 时省略键），`application::notices` 用 `include_str!` 编译期内嵌、`OnceLock` 解析一次——安装包不需要另带文件，改清单必须重新编译。`--check` 逐字节比对入库文件且遇 `license: null` 退出码 1，CI 每次都跑；**改任何依赖（Cargo.lock / package-lock.json / toolchain.lock.json）后必须重新生成**，否则 CI 失败。缺 `license` 的包走 `packaging/license-overrides.json`（必须有 `reason`），指向不存在条目的过期覆盖会报错。`cargo metadata` 的字段是 snake_case（`license_file`），夹具 `tests/fixtures/notices/` 同形。夹具有自己的 `license-tree/node_modules/`，所以 `.gitignore` 对 `node_modules` 的忽略锚定在 `/frontend/node_modules/`，不要改回无锚点写法（夹具会从 CI 的 checkout 里消失，只在 CI 上失败）。`get_third_party_notices` 的各组条目永远可用（内嵌），`available / text` 只描述 MSYS2 `licenses.txt`。许可**全文**自 2(b) 起见下节。
- 日志（`logging.rs`）：按天轮转 `clearner.log.YYYY-MM-DD`，`tracing-appender` 保留 7 份，另在 `init()` 建 appender 前 `sweep_logs` 清扫到 **≤ 7 份且总量 ≤ 32 MiB**（只认该命名的普通文件，从最旧删起；其它文件 / 子目录不碰；失败只 `eprintln!` 不阻止启动）。只在启动期清扫，运行中不再查总量；只有真的删了文件才记「日志清扫」。
- DTO 同步：`types.ts` 的 `ToolchainStatus` / `ToolchainProgress` / `IntegrityRecord` / `FileSizeMismatch` / `ToolchainIntegrityDetail` / `NoticeEntry` 是 `judge.rs` / `toolchain.rs` / `notices.rs` 与 `dto.rs` 的手工镜像；`apps/desktop/src-tauri/tests/dto.rs` 钉住线上形状。网关：`BootGateway.verifyToolchain()`、`UserGateway.rename / delete`。
- 2(a) 交付时冒烟 76 项（用户菜单多出重命名 / 删除，设置页多出三组许可计数、校验记录、手动校验）、E2E 24 个用例（`e2e/toolchain.spec.ts` / `e2e/notices.spec.ts` 用 `toolchain-corrupt` / `notices-unavailable` 场景）；2(b) 起各加 1，见下节。
- 改自检 / 档案 / 许可 / 日志相关代码后必跑：`cargo test --locked -p application --test toolchain`、`cargo test --locked -p application --test account`、`cargo test --locked -p fetch-toolchain`、`cargo test --locked -p gen-notices`、`cargo test --locked -p clearner-desktop`（含 `logging` 与 `dto`）、`cd frontend; npm run test && npm run test:e2e`；改依赖后 `cargo run -q -p gen-notices -- --check`。

## 阶段 2(b) 契约：安装包 / 固定运行时 / 数据目录 / 许可全文

- 数据目录 = `%LOCALAPPDATA%\com.clearner.desktop`（`application::paths::APP_DIR_NAME`，决策 D23）：== `tauri.conf.json` 的 `identifier` == NSIS 卸载器 `RmDir /r "$LOCALAPPDATA\${BUNDLEID}"` 的 `${BUNDLEID}`，三方相等由 `apps/desktop/src-tauri/tests/data_dir.rs` 钉死。改名 = 换数据目录、**没有迁移**（没有已发布用户）。它与安装目录 `%LOCALAPPDATA%\Clearner\`（`$INSTDIR` = `%LOCALAPPDATA%\<productName>`）分离；开发机上 1(b)–2(a) 留下的旧 `%LOCALAPPDATA%\Clearner\` 数据与 `$INSTDIR` 撞车，装安装包前先把它改名备份。
- 打包配置只放 `apps/desktop/src-tauri/tauri.packaging.conf.json`，`tauri build --config` 叠加；基础 `tauri.conf.json` 的 `bundle.active` 保持 `false`。`resources` 是 map（源相对 `src-tauri` → 目标相对 exe）：`content/`、`.toolchain/ucrt64/`（目标名**不能改**，`files.json` 的 `root` = `ucrt64`，否则装完即 `Corrupt{root-mismatch}`）、`.toolchain/files.json` / `licenses.txt` / `report.json` 三份兄弟文件各一条；**绝不**映射整个 `.toolchain/`（`cache/` 里有 100 MB 下载包）。`webviewInstallMode` 只能写进 overlay：`fixedRuntime` 的 `path` 被 tauri-build 原样当资源复制，写进基础配置 = 每次 `cargo build` 复制 1 GB；`path` 必须是纯相对名 `.webview2/EBWebView`（Tauri 运行期 `exe_dir.join(path)` 设 `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER`）。
- 不签名（决策 D26，TBD-19 开放）：overlay 里不出现 `certificateThumbprint` / `digestAlgorithm` / `timestampUrl` / `signCommand` / `tsp` / `installerHooks` 任何一个键，`tests/packaging.rs` 逐个断言；要签名时加 `certificateThumbprint` + `digestAlgorithm: "sha256"` + `timestampUrl` 三行并改那条测试，证书由用户提供。
- NSIS：`installMode: currentUser`（显式写出，D31）、`languages: ["SimpChinese"]` + `displayLanguageSelector: false`（英文系统也中文，已知取舍）、`customLanguageFiles.SimpChinese = nsis/SimpChinese.nsh`——`customLanguageFiles` 是**整份替换**语言文件，该文件是上游 tauri-cli 2.13.1 `crates/tauri-bundler/src/bundle/windows/nsis/languages/SimpChinese.nsh` 的复制，**只允许 `deleteAppData` 一行不同**（文案里不能有 `$`：NSIS 会当变量 / 转义展开）。升级 `@tauri-apps/cli` 时与上游 diff 后再合并；`tests/packaging.rs` 钉住 28 条 `LangString` 与唯一差异。`compression` 不写（默认 lzma；`none` 有 2 GB 数据块上限，太慢退路是 `zlib`）。卸载确认页的勾选框默认不勾选，勾选才删数据目录（DAT-006）。
- `fetch-webview2`（`tools/fetch-webview2`，与 `fetch-toolchain` 同形）：`packaging/webview2.lock.json` 的 `sha256` / `bytes` / `installed{fileCount,totalBytes}` **只填 `hash --cab` 与真实解压的测量值**，不许估算；`urls` 按序回退（微软直链无 SLA），`--cab` 喂本地文件；下载到 `<dest>/cache/<fileName>`（CI 按缓存复用）、`%SystemRoot%\System32\expand.exe -F:*` 解压到 `<dest>` 下临时 staging，**递归找 `markerExe` 所在目录**后整体 `rename` 到 `<dest>/EBWebView`（先删旧树），不假设 cab 的层级；`verify` 核对 marker exe + 文件数 / 字节数。`.webview2/` 在 `.gitignore`，`packaging/webview2-license.txt` 必须是官方条款原文（`gen-notices` 缺文件即 `bail!`）。
- 许可全文：`license_text(group, name, version) -> Option<LicenseText{textId, fileName, text}>`（`application::notices`），`OnceLock` 索引 `(NoticeGroup, name, version) → usize` **首次调用才解析** 2.6 MB 的 JSON（不在启动路径），`NoticeGroup::parse` 精确小写（`toolchain | rust | npm | webview2`），未知组 / 包 / 版本或 `withoutText` 的包一律 `None`，解析失败只记日志并返回空索引——`get_license_text` 是同步 `fn`、参数 `&str`、不带 `user_context`、**永不返回错误**。同文本的包共用 `textId`（按内容去重），`fileName` 是多文件拼接时的首文件名（gcc 的 `COPYING.RUNTIME` 段首有 `===== COPYING3 =====`）。前端 `NoticeTextToggle` 只有组件内 `useState`（不建 store），首次展开才调用，`null` → 「未收录」说明；E2E mock 的 `licenseTextFor` 对 tokio 返回 `null`。
- CI：`ci.yml` Windows job 里 `gen-notices --check` 必须排在 `npm ci`、`fetch-toolchain fetch`、`cargo test`（取齐 registry 源码）之后；`release.yml`（`v*` tag / 手动）先 `cargo fetch --locked` 再 `--check`，然后 `content-lint --profile release`、`fetch-webview2`、Vitest、`desktop:bundle`、`check:offline`、形状检查（恰好一个 `*-setup.exe`、`target/release` 无 `.toolchain/cache`、ucrt64 文件数 = `files.json.fileCount`）、SHA-256 旁车 + `build-info.txt`（含安装包 / 安装后体积；超过 SRS NFR-PKG-005 复核阈值 500 MiB / 2 GiB 时 `::warning::` 告警但不失败——体积是「基线 + 复核阈值」，不是硬性承诺，D32）、artifact 14 天，最后删掉 `target/release` 下的资源副本再让 rust-cache 存缓存。不签名、不建 Release。
- 本机打包的坑：npm 脚本里调 `tauri` 只写命令名（见上）；首次打包 tauri 从 GitHub 下载 NSIS 3.13（`%LOCALAPPDATA%\tauri\NSIS-3.13\`，磁盘上显示为小写 `nsis-3.13`，校验 `NSIS.exe` SHA-1）和 `nsis_tauri_utils` 0.6.1 插件（`%LOCALAPPDATA%\tauri\NSIS-plugins\nsis_tauri_utils-0.6.1\Plugins\{x86-unicode,x86-ansi}\`，校验 DLL SHA-256），直连超时时用镜像取 zip、手算哈希一致再解压到同一目录——**`NSIS-3.13` 不是临时目录，别删**（旁边的 `NSIS\` 是旧版 NSIS，tauri 2 不用它）。开发机上若残留旧数据目录 `%LOCALAPPDATA%\Clearner`（1(b)/1(c) 的数据），安装前先改名备份：它和 `$INSTDIR` 同名。卸载器从 `%TEMP%\~nsu*.tmp\Un.exe` 运行，原进程立即退出，按进程找窗口要找自复制后的那个。
- 对已安装的 exe 跑冒烟：`CLEARNER_SMOKE_EXE = %LOCALAPPDATA%\Clearner\clearner.exe` + `CLEARNER_SMOKE_EMBEDDED = 1`；此时 WebView2 用随包的固定运行时（159.0.4402.78），msedgedriver 必须与**它**同版本（不是系统 Evergreen 的版本）。数据目录仍被冒烟隔离到 `target/smoke-data`，但 WebView2 用户数据 `<identifier>\EBWebView\` 会写真实位置。
- 冒烟 77 项（2(a) 的 76 + 「gcc 许可全文可用、可收起」）；E2E 25 个用例（`notices.spec.ts` 四组 + 全文按需 / 收起 / 未收录 / 共用 textId）；桌面 crate 测试 38 个（`data_dir` 2 + `dto` 27 + `packaging` 5 + `logging` 4）。
- 改打包 / 许可全文 / 数据目录相关代码后必跑：`cargo test --locked -p clearner-desktop`（含 `packaging` / `data_dir` / `dto`）、`cargo test --locked -p application --lib notices`、`cargo test --locked -p fetch-webview2`、`cargo run -q -p gen-notices -- --check`、`cd frontend; npm run test && npm run test:e2e`；改 overlay / 语言文件 / `.webview2` 版本后再打一次包并重跑已安装 exe 的冒烟。

## 阶段 2(c) 契约：稳定性测试

- `crates/application/tests/stability.rs`（`#![cfg(windows)]` + `#[ignore]`）是 SRS **NFR-REL-003 / E10** 的自动化部分：同一进程内 `bootstrap` 一次（主应用不重启）、3 个用户轮转、10 个固定场景一轮 × 10 轮 = 100 次混合提交，真实 GCC + 真实 Windows 进程，不经 Tauri / WebView2（那部分靠人工实测）。数据目录用 `tempfile` 隔离，绝不碰真实数据目录。
- 运行：`cargo test --locked -p application --test stability -- --ignored --nocapture`。`CLEARNER_STABILITY_ITERATIONS` 改次数（按 10 取整；< 100 末尾打印「跳过不等于验证通过」）；缺工具链打印跳过原因直接返回——跳过不等于通过。
- 10 个场景：正确 SUBMIT（`Ac`）/ 正确 RUN（`PublicPassed`）/ WA / CE / TLE / MLE / RE / OLE / 派生子进程 / 取消（偶数轮 `cancel`，奇数轮 `begin_shutdown` → `abort_shutdown`，不真退出进程）。场景 9 的子进程**直接以自身镜像启动、不复制 exe**（杀毒软件扫描新复制的 exe 曾把父进程拖过 2 s 用例限时，状态在 `PublicPassed` / `Tle` 间抖动），`bInheritHandles = FALSE`：判题只等主进程退出 + 两路管道 EOF（`judge-core` 的 DRAIN_GRACE 兜底），**不等整棵树**；空转的子进程由 Job `KILL_ON_JOB_CLOSE` 回收。
- 每次提交后的不变量：状态与 `persisted`、事件 `sequence` 严格递增、`revision` 恰好 +1、`running_images_under([工具链, 数据根/tmp])` 轮询 ≤ 2 s 后为空、所有用户 `tmp/<uid>/` 下无 `judge-*` 目录。取消 ≤ 3 s、关闭握手 ≤ 8 s（NFR-REL-008）。
- 内存阈值是「实测基线 + 复核阈值」（同 D32 思路）：第 3 个采样点到末点的自身工作集总增长、后半段最小二乘斜率，数值与实测见 `docs/phase-2-report.md` §11。测的是**测试进程自身**（含 `AppServices` / SQLite / tokio），不是学生进程（学生上限 256 MiB 由 Job 保证）。
- 测量原语在 `judge_windows::process`：`running_images_under`（ToolHelp 快照 + `QueryFullProcessImageNameW`，只读、打不开的进程跳过）与 `own_working_set_bytes`（`GetProcessMemoryInfo`）；对应 windows feature `Win32_System_Diagnostics_ToolHelp` / `Win32_System_ProcessStatus`。判题流程本身不做进程枚举（只按 Job 回收，避免 PID 复用误杀），这些只给测试用。
- 真实工具链定位共用 `application/tests/common/mod.rs::real_toolchain_dir`（`CLEARNER_TOOLCHAIN_DIR` → 仓库 `.toolchain/ucrt64`），与 `application.rs` 的真实工具链用例同一份。
- CI：`ci.yml` Windows job 在 `cargo test --workspace` 之后跑同一条命令（本机连续 3 次全绿后才加入）；runner 的数据目录走 tempfile（`%TEMP%` 为 ASCII），不触发 TBD-12。排障用 `CLEARNER_TRACE=1` + `RUST_LOG=application=debug,judge_core=debug`（dev-dependency `tracing-subscriber`）把 tracing 打到 stderr。
- **TBD-12 / D33（方案 A）**：工具链路径、编译期 TEMP/TMP、`-o` 输出目录都受系统 ANSI 代码页限制；8.3 短路径已被实验否定，不实施硬链接树或 ASCII 任务根。`judge-core::diagnostics::looks_like_ansi_path_failure` 只识别实测的 `as` / `ld` 失败形态（`can't create` / `cannot open output file` + `Invalid argument`，或 `cannot find 'ld'`），命中时只把 `SYSTEM_ERROR{TOOLCHAIN_UNAVAILABLE}` 的 message 改成 TBD-12 与修复指引，**不改学生 CE / 系统错误分类**；`Permission denied` 不匹配。设置页工具链区的 `[data-toolchain-path-limit]` 常驻说明纯 ASCII 用户名 / 安装路径与系统区域设置两种修复方向（Ready 也显示，完整性校验不覆盖路径限制）。

## 真实工具链回归

`tests/fixtures/<name>/` 中的源码和 `fixture.json` 同时驱动 `judge-cli selftest` 与 `cargo test -p judge-cli --test matrix`。新增场景时按 `tests/fixtures/README.md` 声明期望；除任务状态外，还可断言用例状态、限幅时间、退出码、诊断、输出截断和子进程清理。

没有 `.toolchain/ucrt64` 且未设置 `CLEARNER_TOOLCHAIN_DIR` 时，matrix 测试会跳过，而 selftest 会报操作错误。不要把 matrix 的跳过当成真实 Windows/GCC 验证通过；完整回归应同时确认 `cargo test --workspace --locked` 与 `judge-cli selftest` 实际执行成功。

`crates/application/tests/application.rs` 里的 `real_toolchain_judges_sum_two_numbers` 同样在缺工具链时跳过并打印「跳过不等于通过」；其余 application 测试用 mock 工具链（`MockProgram`）。`judge-windows` 的 spike 测试把临时根放在「判题 temp」下（TBD-12），系统 ANSI 代码页表示不了中文时改用 ASCII 根并打印跳过——中文 Windows 的开发机仍是严格路径。`content-lint` 测试里的 `*_with_toolchain` 用例同理，`toolchain_available()` 返回 `None` 时会打印跳过原因；`notices_text_lists_gcc_package` 缺工具链时同样跳过。桌面壳（Tauri WebView + 真实 IPC）没有自动化 UI 测试进 CI——Playwright E2E 跑的是 MockGateway 的浏览器版，`tauri-driver` 冒烟是手动回归，跑完把结论写进 `docs/phase-1-report.md`。

内容回归还有一条：`content-lint --profile coverage` 的 ⑨ 用真实 GCC 编译全部 `template.c`、跑全部 `solution.c` 与教程可运行示例。`--skip regression` 只给没有工具链的 Linux CI 用，本地不要加。
