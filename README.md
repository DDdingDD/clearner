# Clearner

Clearner 是面向中文初学者的离线 C 语言学习桌面应用，目标是在同一程序内完成教程阅读、代码编辑、本地编译判题和学习记录保存，让初学者无需自行配置编译器与 PATH。

> **当前状态：开发中，尚非完整产品。** 仓库已完成阶段 0（Windows 判题样机 + 桌面骨架）、阶段 1（内容层与多题工作区、学习路径 / 教程阅读进度、测验闭环 / 用户切换）与阶段 2(a)（档案管理、工具链自检、第三方许可清单），并补齐首版 12 个大单元的内容包；阶段 2(b) 产出免管理员、离线可用的 NSIS 安装包（固定版 WebView2 随包、许可全文）。代码签名、≥100 次提交稳定性与标准账户 / 干净 VM 实测仍是后续阶段。

## 已实现

- Windows 本地 C 语言编译与判题，支持公开用例运行、全部用例提交和任务取消。
- CE、WA、RE、TLE、OLE、MLE 等判题结果，以及编译诊断和首个输出差异。
- 基于 Windows Job Object 的进程树回收、时间限制和内存限制。
- Tauri 2 桌面应用：React、CodeMirror 6、SQLite、本地用户建档和单实例运行。
- 多题练习列表、题面与公开样例、代码模板、自动保存、重置代码和参考解答。
- 提交摘要与完成进度持久化，关闭前保存握手及重启恢复。
- 学习路径页：按大单元 / 小单元派生完成状态并推荐下一项；教程阅读页带目录跳转、阅读位置与已读状态恢复；编辑器字号设置（12–28）。
- 只读首版内容包：12 个大单元、24 个小单元、24 篇教程、36 道练习和 12 份测验；测验作答 / 提交 / 成绩历史、多档案切换 / 重命名 / 删除、清空学习进度。
- 启动期工具链完整性自检（`files.json` 逐文件 SHA-256，缓存命中毫秒级）与设置页手动重新校验；第三方许可清单（GCC 工具链 / Rust / npm / WebView2 四组）及按需查看许可全文。
- 阶段 2(b)：`tauri build` 产出 NSIS 安装包——免管理员、简体中文单语言、固定版 WebView2 运行时 + 内容包 + 内置 GCC 随包，安装后不联网可用。
- 内容 Schema、结构检查，以及使用真实 GCC 回归模板、参考解答和教程示例的 `content-lint`。

首版只面向单文件 C 语言入门练习，不是通用 IDE、算法竞赛平台或安全沙箱，不应用于执行不可信代码。

## 环境要求

当前完整开发与判题环境为 **Windows 10 22H2 / Windows 11 x64**：

- Rust stable（版本由 `rust-toolchain.toml` 管理，workspace 最低版本为 1.94）及 rustup；
- Node.js 24 与 npm；
- Microsoft C++ Build Tools；
- Microsoft WebView2 Runtime（开发态 `tauri dev` 用系统运行时，Windows 11 通常已预装；安装包内嵌固定版运行时，终端用户不需要另装）。

Linux CI 只验证平台无关核心、存储层和非桌面 workspace 的编译，不代表已有 Linux 判题执行器或 Linux 桌面版本。首次获取 Rust/npm 依赖和内置 GCC 需要网络。

## 快速开始

以下命令除特别说明外均在仓库根目录执行，使用 PowerShell。

### 1. 获取并验证内置 GCC

```powershell
cargo run --locked -p fetch-toolchain -- fetch
cargo run --locked -p fetch-toolchain -- probe
```

`fetch` 按 `packaging/toolchain.lock.json` 下载工具链，校验 SHA-256 并安装到 `.toolchain/ucrt64/`。判题只使用该工具链，不会回退到 PATH 中的 GCC、MSVC 或 WSL。

### 2. 启动桌面开发环境

```powershell
cd frontend
npm ci
npm run desktop:dev
```

`desktop:dev` 会自动启动 Vite 和 Tauri。开发态会从仓库读取 `content/`，无需单独复制内容包。

应用数据默认写入 `%LOCALAPPDATA%\com.clearner.desktop`（与应用标识符同名，和安装目录 `%LOCALAPPDATA%\Clearner` 分离）。需要隔离开发或测试数据时，可在启动前设置：

```powershell
$env:CLEARNER_DATA_DIR = "C:\path\to\clearner-dev-data"
```

内容目录和工具链目录也可分别通过 `CLEARNER_CONTENT_DIR`、`CLEARNER_TOOLCHAIN_DIR` 指定。

### 3. 使用判题 CLI

准备 `main.c` 和 `cases.json`：

```c
#include <stdio.h>

int main(void) {
    int a, b;
    if (scanf("%d %d", &a, &b) != 2) {
        return 1;
    }
    printf("%d\n", a + b);
    return 0;
}
```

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

运行判题：

```powershell
cargo run --locked -p judge-cli -- run --source main.c --cases cases.json --pretty
```

使用真实 GCC 执行全部判题夹具：

```powershell
cargo run --locked -p judge-cli -- selftest
```

## 构建与验证

### Rust

```powershell
cargo build --workspace --locked
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run --locked -p judge-cli -- selftest
```

修改格式可运行 `cargo fmt --all`。

### 前端

```powershell
cd frontend
npm run typecheck
npm run test
npm run build
```

### 内容包

修改 `content/` 后，以下三项都必须通过：

```powershell
cargo test --locked -p content --test content
cargo test --locked -p content-lint --test lint
cargo run --locked -p content-lint -- --profile coverage
```

`coverage` 会使用真实 GCC 编译全部练习模板，并运行参考解答和教程可运行示例。不要在本地验证时使用 `--skip regression` 代替完整回归。

构建内嵌前端资产的发布态 exe（不是安装包）：

```powershell
cd frontend
npm run build
cd ..
cargo build --release --locked --features tauri/custom-protocol -p clearner-desktop
```

产物为 `target/release/clearner.exe`，运行时仍需能定位 `content/` 和内置工具链。

### 构建安装包（阶段 2(b)）

安装包把 `content/`、内置工具链（`ucrt64/` + `files.json` / `licenses.txt` / `report.json`）和固定版 WebView2 运行时一起打进 `%LOCALAPPDATA%\Clearner`，安装后不依赖系统 WebView2、不联网。前提是工具链、WebView2 运行时与许可清单都已就位：

```powershell
cargo run --locked -p fetch-toolchain -- fetch
cargo run --locked -p fetch-toolchain -- verify
cargo run --locked -p fetch-webview2 -- fetch
cargo run --locked -p fetch-webview2 -- verify
cargo run --locked -p gen-notices
cd frontend
npm run desktop:bundle
```

产物为 `target/release/bundle/nsis/Clearner_<version>_x64-setup.exe`（当前未签名，见 SRS TBD-19）。`desktop:bundle` 用 `apps/desktop/src-tauri/tauri.packaging.conf.json` 叠加在基础 `tauri.conf.json` 上，只开 NSIS、`currentUser` 安装（无 UAC）、简体中文单语言；首次运行 tauri 会下载 NSIS 3.13 与插件到 `%LOCALAPPDATA%\tauri`。每次打包还会把约 1 GB 资源复制到 `target/release/`，磁盘要留余量。CI 的 `.github/workflows/release.yml` 在 `v*` tag 或手动触发时走同一条流水线并上传 artifact。

## 仓库结构

```text
clearner/
├─ apps/desktop/src-tauri/   # Tauri 壳、IPC 命令、事件转发与窗口生命周期
│  ├─ tauri.conf.json        # 基础配置（identifier = 数据目录名）；日常 cargo build 用它
│  ├─ tauri.packaging.conf.json  # 打包 overlay：资源映射、固定版 WebView2、NSIS（只在 tauri build 时叠加）
│  └─ nsis/SimpChinese.nsh   # 安装器简体中文文案（上游整份复制，只改「删除应用数据」）
├─ crates/
│  ├─ judge-core/            # 平台无关判题协议、流程、状态与结果优先级
│  ├─ judge-windows/         # Windows 进程执行器与 Job Object
│  ├─ judge-cli/             # 命令行适配、工具链定位与夹具自检
│  ├─ content/               # 只读内容包加载与语义校验
│  ├─ storage/               # SQLite、迁移、代码原子写与恢复
│  ├─ quiz-core/             # 平台无关测验评分
│  └─ application/           # 用例编排、保存版本、判题任务、学习路径、测验、档案、工具链自检与许可清单
├─ frontend/                 # Vite + React + CodeMirror 前端（含 Playwright E2E 与 tauri-driver 冒烟脚本）
├─ content/                  # 教程、练习、用例、参考解答与测验数据
├─ schemas/                  # 内容包 JSON Schema（供 content-lint 使用）
├─ tools/
│  ├─ fetch-toolchain/       # 内置 GCC 获取、files.json 清单与验证
│  ├─ fetch-webview2/        # 固定版 WebView2 运行时获取与验证（只有打包需要）
│  ├─ gen-notices/           # 从四个 lock 生成第三方许可清单与许可全文
│  └─ content-lint/          # 内容检查与真实工具链回归
├─ tests/fixtures/           # 判题、内容、Schema、工具链清单与许可清单测试夹具
├─ packaging/                # 工具链 / WebView2 版本及哈希锁定、许可清单与全文（入库产物）
└─ docs/                     # SRS、架构与阶段实施报告
```

核心依赖方向为：

```text
frontend → clearner-desktop → application → storage
                                  ├──────→ content
                                  ├──────→ quiz-core
                                  └──────→ judge-core ← judge-windows

judge-cli ────────────────────────────────→ judge-core ← judge-windows
content-lint ───────────────→ content / schemas / application::toolchain

fetch-toolchain / fetch-webview2 / gen-notices：独立工具，产出 .toolchain/、.webview2/ 与
             packaging/third-party-notices.json + license-texts.json，不参与运行期判题流程
```

`judge-core` 与 `quiz-core` 不依赖 Tauri、Windows API 或内容仓库；`storage` 是唯一写 SQL 的 crate；桌面壳只负责参数转换、事件转发和窗口生命周期。

## 文档

- [软件需求规格说明书](docs/software-requirements-specification.md)：需求、判题状态与错误码的规范来源。
- [系统架构说明书](docs/system-architecture.md)：协议、执行器、桌面分层、持久化与内容架构。
- [阶段 0(a) 报告](docs/phase-0-report.md)：判题样机的冻结参数与 Windows 实测。
- [阶段 0(b) 报告](docs/phase-0b-report.md)：桌面骨架决策与验证记录。
- [阶段 1 报告](docs/phase-1-report.md)：阶段 1 决策与实测（1(a) 内容层与多题工作区、1(b) 学习路径 / 教程阅读进度 / 字号设置、1(c) 测验 / 用户切换 / 清空进度）。
- [阶段 2 报告](docs/phase-2-report.md)：阶段 2(a) 档案管理 / 工具链自检 / 许可清单与 2(b) 安装包 / 固定版 WebView2 / 许可全文的决策与实测。
- [首版内容目录](docs/content-outline.md)：12 个大单元、36 道编程练习的学习顺序与边界设计。
- [内容主题来源](docs/content-sources.md)：learn-c.org 主题参考、Apache-2.0 核查与原创边界。
- [判题夹具说明](tests/fixtures/README.md)：夹具格式、断言和场景列表。
- [贡献与开发指南](CLAUDE.md)：常用命令、依赖边界及不可破坏的判题与桌面契约。
