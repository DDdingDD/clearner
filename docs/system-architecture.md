# Clearner 系统架构说明书

| 项目 | 内容 |
|---|---|
| 文档编号 | CLR-SAD-001 |
| 文档版本 | V1.4（草案） |
| 产品名称 | Clearner C 语言学习助手 |
| 文档状态 | 待评审 |
| 编制日期 | 2026-12-25 |
| 上游需求 | CLR-SRS-001 V1.6 |
| 架构范围 | Windows MVP、后续 Linux 适配、未来 Web 版复用边界 |

---

## 1. 文档目的与范围

本文档描述 Clearner 的系统上下文、技术选型、模块边界、关键流程、数据与内容模型、跨平台判题、部署方式、安全边界和测试策略，作为详细设计与实施的依据。

首版交付范围仍为 **Windows 10 22H2 / Windows 11 x64 离线桌面应用**。本文档对 Linux 和 Web 的描述用于约束模块边界和保留复用能力，不代表首版需要发布 Linux 安装包、部署服务器或实现账号系统。

上游功能与判题规则以[《软件需求规格说明书》](./software-requirements-specification.md)为准。本文档与其不一致时，应先评审并同步修订，不能在实现中静默改变需求。

---

## 2. 架构目标与约束

### 2.1 架构目标

1. **离线可用**：教程、题库、编译和判题不依赖网络。
2. **学习闭环**：阅读、编辑、运行、提交、反馈和进度保存形成完整流程。
3. **判题独立**：判题核心不依赖桌面 UI，可自动测试并被本地桌面和未来服务复用。
4. **平台隔离**：Windows/Linux 差异集中在工具链和进程执行器，不扩散到题库及输出比较。
5. **前端复用**：主要 React 组件可在 Tauri 和未来浏览器入口中使用。
6. **数据可靠**：自动保存、原子替换和事务更新避免损坏用户代码与进度。
7. **最小权限**：前端不能任意执行 Shell、选择编译器或访问任意文件。
8. **不过度建设**：首版不引入在线账号、云服务、消息队列、微服务或复杂插件系统。
9. **逐级学练**：每个小单元关联练习，每个大单元关联综合练习和测验。
10. **按用户记录**：本地用户档案隔离代码、进度和判题结果，每次测验成绩追加保存。

### 2.2 固定约束

- C 语言标准为 C17；编译器版本及参数冻结后可审计。
- 每次提交编译一次，逐用例启动独立学生进程。
- 同时最多一个判题任务；该约束是进程内的，由应用单实例保证跨进程同样成立。
- 应用为单实例，单实例锁在数据库打开与迁移之前获取。
- 判题使用的源码来自本次请求携带的编辑器文本；后端在同一 `(userId, problemId)` 临界区内校验并保存成功后才建立快照，绝不改用磁盘上的旧文件。
- 默认源码判题上限 64 KiB、保存硬上限 2 MiB、编译时间 10 秒、单用例运行时间 2 秒、stdout + stderr 捕获上限 1 MiB、任务总墙钟 60 秒、关闭流程总预算 8 秒。
- 只比较规范化后的 stdout；stderr 仅用于诊断。
- 判题状态（学生代码的结论）与操作错误码（请求为何不成立）分离定义，见 SRS 7.6 与 7.9。
- 用户代码是普通本地 `.c` 文件，进度与设置使用本地 SQLite。
- 首版无业务网络请求、遥测、崩溃上传或自动更新。
- 本地用户档案无密码，不是安全认证；所有学习数据必须以用户 ID 归属。
- 测验采用确定性客观题评分，每次有效提交生成不可变成绩记录。
- 本地判题的资源限制不等于恶意代码安全沙箱。

---

## 3. 架构决策摘要

| 决策编号 | 决策 | 原因 |
|---|---|---|
| ADR-001 | 使用 Tauri 2 作为桌面壳 | 支持 Web 前端、本地 Rust 后端及后续 Linux 适配，避免 WPF 的 Windows 限定 |
| ADR-002 | 使用 React + TypeScript + Vite | 组件化、类型安全，并可复用到未来浏览器入口 |
| ADR-003 | 使用 CodeMirror 6，而非首版引入 Monaco | 满足单文件 C 编辑需求，降低包体和集成复杂度 |
| ADR-004 | 判题核心使用 Rust，UI 不直接操作进程 | 统一异步任务、错误模型和跨平台进程控制 |
| ADR-005 | 拆分平台无关 `judge-core` 与平台执行器 | 复用判题协议，隔离 Job Objects、cgroups 等系统差异 |
| ADR-006 | 使用普通代码文件 + SQLite | 代码易备份，结构化进度易查询，不需要本地服务器 |
| ADR-007 | 使用版本化 Markdown/JSON 内容包 | 教程和题目数据化，新增题目不修改判题核心 |
| ADR-008 | 首版只实现本地网关，定义未来 HTTP 网关边界 | 保留 Web 复用，不提前建设服务端 |
| ADR-009 | 所有前端资源本地打包，限制 Tauri Capabilities | 满足离线与隐私要求，降低前端被利用后的系统权限 |
| ADR-010 | 首版使用应用内置的 Windows 原生 GCC 工具链，禁止 PATH 回退 | 保证干净机器行为可重复，避免误用开发机环境 |
| ADR-011 | 使用无密码的本地用户档案，而非在线账号 | 在保持离线的前提下分别记录多用户代码、进度和测验成绩 |
| ADR-012 | 使用独立 `quiz-core` 纯函数评分，成绩追加写入 SQLite | 保证评分可测试、历史不可覆盖，并可在未来 Web 后端复用 |
| ADR-013 | 内容采用 Unit → Lesson 层级，构建时强制检查练习和测验覆盖 | 防止内容遗漏，避免仅靠人工约定每个单元都有练习和测验 |
| ADR-014 | 应用强制单实例，锁在数据库初始化之前获取 | 单任务约束与 generation/revision 去重都是进程内机制，双开直接导致并行判题、丢失更新与 `current_user_id` 争抢 |
| ADR-015 | 判题状态与操作错误码分离，错误用统一 `OperationError` 结构 | 前端需要确定性错误分支；系统错误必须给出差异化修复建议，且不得被表达为学生失败 |
| ADR-016 | Windows 执行器直接使用 `CreateProcessW` + Job Object，而非 `tokio::process::Command` | 只有 `CREATE_SUSPENDED` + 先分配 Job 再 `ResumeThread` 才能保证学生代码不会在受管之前执行；同时需要 `CREATE_NO_WINDOW` 与 WER 抑制 |
| ADR-017 | 判题源码取自本次请求的编辑器文本，题目与测试由 Application Service 注入 `JudgeRequest` | 使"保存失败不得提交旧代码"可实现；`judge-core` 不访问内容仓库，便于未来远程 Worker 复用 |
| ADR-018 | 内容校验分 `coverage` 与 `release` 两个 profile | 覆盖规则任何阶段都必须通过；绝对数量校验只在发布前执行，避免阶段 1 的缩小内容包永远构建失败 |

---

## 4. 总体架构

### 4.1 系统上下文

```mermaid
flowchart LR
    U[初学者] --> APP[Clearner Windows 桌面应用]
    APP --> LOCAL[本地教程与题库]
    APP --> CODE[本地用户代码与 SQLite]
    APP --> TC[内置 C 编译工具链]
    APP --> PROC[本地学生程序进程]
    CONTENT[内容维护人员] --> LOCAL
    CI[构建与发布流程] --> APP
    APP -. 首版无业务网络请求 .-x NET[远程服务]
```

首版没有运行时外部服务。应用所需内容、前端静态资源、字体、图标和编译工具链均随安装包提供。

### 4.2 桌面逻辑架构

```mermaid
flowchart TB
    subgraph UI[Web 前端]
        PAGES[React 页面与组件]
        STORE[Zustand 状态]
        EDITOR[CodeMirror 6]
        GATEWAY[LocalGateway]
        PAGES --> STORE
        PAGES --> EDITOR
        PAGES --> GATEWAY
    end

    subgraph DESKTOP[Tauri 桌面进程]
        COMMANDS[受控 Tauri Commands]
        APP[Application Services]
        USER[User Service]
        QS[Quiz Service]
        SCORER[quiz-core]
        TASK[Task Manager]
        CONTENT[Content Repository]
        STORAGE[Storage Repository]
        JUDGE[judge-core]
        WIN[Windows Process Executor]
        TOOL[Toolchain Resolver]
    end

    GATEWAY -->|IPC / Events| COMMANDS
    COMMANDS --> APP
    APP --> USER
    APP --> QS
    USER --> STORAGE
    QS --> CONTENT
    QS --> SCORER
    QS --> STORAGE
    APP --> CONTENT
    APP --> STORAGE
    APP --> TASK
    TASK --> JUDGE
    JUDGE --> WIN
    JUDGE --> TOOL
    STORAGE --> DB[(SQLite)]
    STORAGE --> FILES[用户 .c 文件]
    CONTENT --> RES[只读 Markdown / JSON]
    TOOL --> GCC[内置 GCC]
    WIN --> STUDENT[学生程序]
```

### 4.3 分层职责

| 层 | 职责 | 不应承担的职责 |
|---|---|---|
| React 表现层 | 展示内容、编辑代码、发起操作、显示保存及判题状态 | 拼接编译命令、直接访问任意文件、决定 WA/TLE 等结果 |
| 前端网关层 | 定义 UI 所需接口，将本地 IPC 与未来 HTTP 适配隔离 | 实现具体判题算法 |
| Tauri 接口层 | 参数校验、能力授权、命令路由、事件转发 | 编写业务流程或平台进程细节 |
| Application Services | 协调当前用户、内容、保存、任务、进度、学习状态派生、测验评分和成绩记录；构造 `JudgeRequest` 并注入题目与用例 | 直接依赖 React 或浏览器 API |
| quiz-core | 客观题答案校验、确定性评分和通过状态计算 | 访问数据库、读取当前用户或依赖 UI |
| judge-core | 编译/运行编排、输出比较、状态归类和结果契约 | 依赖 Tauri、React、Windows API；**直接访问内容仓库**（题目与用例由 Application Service 注入） |
| 平台执行器 | 创建进程、管道、终止进程树和平台资源控制 | 解析教程、更新学习进度 |
| 存储与内容层 | 数据读写、迁移、原子保存、内容校验 | 控制 UI 或学生进程 |

### 4.4 依赖规则

1. 外层可以依赖内层领域契约，内层不得反向依赖 UI。
2. `judge-core` 不得引用 `tauri`、React、Tauri 窗口类型或 Windows 专用 crate。
3. Windows 专用实现只能位于桌面适配层和 `judge-windows`。
4. 内容数据不得包含可执行 Rust/JavaScript 代码。
5. 前端只能获得当前操作所需 DTO，不能通过通用文件接口读取整个安装目录。
6. 未来 Linux 通过新增执行器和打包适配实现，不复制一份判题核心。
7. `judge-core` 和 `quiz-core` 均不得自行读取“当前用户”；用户 ID 必须由 Application Service 明确传入持久化流程。
8. `judge-core` 不得访问内容仓库：题目、测试用例和资源限制由 Application Service 加载后注入 `JudgeRequest`（ADR-017）。这既让隐藏用例的读取路径唯一，也让未来 Web Worker 可以只接收请求而不挂载内容包。
9. 前端显示名称不能作为数据主键，所有学习和成绩记录使用不可变用户 ID。

---

## 5. 技术栈与主要库

| 领域 | 选型 | 说明 |
|---|---|---|
| 桌面框架 | Tauri 2 | 本地资源加载、IPC、窗口、事件及安装包 |
| 单实例 | `tauri-plugin-single-instance` | 必须是第一个注册的插件；Windows 使用命名互斥量 |
| 前端语言 | React、TypeScript、Vite | 严格 TypeScript，静态资源本地构建 |
| UI 组件 | Ant Design | 中文界面和常用桌面组件；主题及字体本地化 |
| 状态管理 | Zustand | 当前内容、编辑器状态、保存状态、任务状态 |
| 前端路由 | React Router | 页面与导航状态；不作为长期数据源 |
| 编辑器 | CodeMirror 6、`@codemirror/lang-cpp` | C 语法、高亮、行号、括号匹配和诊断定位 |
| Markdown | `react-markdown`、`remark-gfm` | 教程和题面渲染；默认不允许原始 HTML |
| Rust 异步 | Tokio | 进程、管道、计时、取消和后台任务 |
| 数据契约 | `serde`、`serde_json` | IPC、内容文件和未来 HTTP 复用 |
| 数据校验 | JSON Schema、`jsonschema` | 构建期全量校验；加载期只校验 manifest 内容哈希与 ID 唯一性，避免拖慢启动 |
| 数据库 | SQLite、`sqlx` | 本地事务、迁移及查询；首版不引入 ORM 层。使用 `sqlx::migrate!` 管理迁移，**不再**另建 `schema_migrations` 表 |
| 错误模型 | `thiserror` | 稳定的领域错误、`OperationError` 与系统错误分类 |
| 日志 | `tracing`、`tracing-subscriber`、`tracing-appender` | 有界本地诊断日志与文件轮转 |
| Windows 集成 | `windows` crate | `CreateProcessW`、Job Objects 等 Win32 能力 |
| Linux 集成（后续） | `rustix` 或 `nix` | 进程组、`rlimit`、资源统计；cgroups v2 单独适配 |
| 前端测试 | Vitest、Testing Library | 组件、状态及输出差异展示 |
| Rust 测试 | `cargo test`、`tempfile` | 核心单元测试、进程集成测试和临时目录 |
| Web 侧 E2E | Playwright + `MockGateway` | 覆盖全部 UI 流程、结果展示、测验、筛选与错误分支 |
| 跨重启恢复 | Rust 集成测试 | 直接调用 Application Service 并重新打开同一数据目录，覆盖"重启后恢复" |
| 桌面冒烟 | `tauri-driver` | 只保留 1–2 条（启动 → 选用户 → 读教程），CI 中锁定 WebView2 与 msedgedriver 版本 |

依赖版本在实施时通过 lockfile 固定。升级 Tauri、WebView、编辑器、编译器或数据库库后应执行对应回归测试。

---

## 6. 建议代码结构

```text
clearner/
├─ apps/
│  └─ desktop/
│     ├─ tauri.conf.json
│     ├─ capabilities/             # 最小权限声明
│     └─ src-tauri/
│        ├─ Cargo.toml
│        └─ src/
│           ├─ main.rs
│           ├─ commands.rs         # IPC 参数与返回 DTO
│           └─ events.rs           # 判题与保存事件转发
├─ frontend/
│  ├─ src/
│  │  ├─ components/
│  │  │  ├─ common/
│  │  │  ├─ editor/
│  │  │  ├─ layout/
│  │  │  ├─ markdown/
│  │  │  ├─ problem/
│  │  │  ├─ user/                  # 头部用户菜单（切换 / 新建 / 清空入口）
│  │  │  └─ result/
│  │  ├─ pages/                    # 含 QuizPage（测验作答 / 结果 / 历史）
│  │  ├─ gateways/
│  │  │  ├─ index.ts               # 唯一装配点（E2E 用别名替换它）
│  │  │  ├─ types.ts               # UI 使用的接口契约（与 Rust DTO 手工镜像）
│  │  │  ├─ ipc.ts                 # Tauri invoke
│  │  │  └─ local-gateway.ts       # 本地网关
│  │  ├─ stores/
│  │  └─ styles/
│  ├─ e2e/                         # Playwright 用例 + MockGateway（阶段 1c，见 18.1）
│  ├─ scripts/                     # smoke.mjs（tauri-driver 冒烟）、check-offline-assets.mjs
│  ├─ playwright.config.ts
│  ├─ package.json
│  └─ vite.config.ts
├─ crates/
│  ├─ application/                 # 用户、学习、保存、提交、进度、测验、用户切换与清空
│  ├─ judge-core/                  # 平台无关判题协议与流程
│  ├─ judge-cli/                   # 判题命令行样机与回归
│  ├─ quiz-core/                   # 客观题评分纯逻辑
│  ├─ judge-windows/               # Windows 进程执行器
│  ├─ storage/                     # SQLite、迁移和代码文件
│  └─ content/                     # 内容读取、Schema 和版本
├─ content/
│  ├─ manifest.json
│  ├─ units/
│  ├─ lessons/
│  ├─ tutorials/
│  ├─ problems/
│  └─ quizzes/
├─ schemas/
│  ├─ manifest.json                # JSON Schema 2020-12：只给 content-lint
│  ├─ unit.json
│  ├─ lesson.json
│  ├─ tutorial.json
│  ├─ problem.json
│  └─ quiz.json
├─ tests/
│  └─ fixtures/                    # CE/WA/TLE/RE/OLE 测试程序、内容包与 Schema 夹具
├─ packaging/
│  ├─ windows/
│  ├─ toolchain-manifest.json
│  └─ toolchain.lock.json          # 已入库的依赖闭包与 SHA-256
├─ tools/
│  ├─ content-lint/                # Schema 校验、覆盖检查、教程示例与参考解答回归
│  └─ fetch-toolchain/             # 按 lock 下载并校验工具链
└─ docs/
```

后续结构扩展，不在首版创建空实现：

```text
apps/web/                  # 浏览器入口
crates/web-api/            # Axum API
crates/judge-linux/        # Linux 本地或 Worker 执行器
crates/judge-worker/       # 远程判题 Worker
```

---

## 7. 前端架构

### 7.1 页面与组件

首版页面或等效导航区域：

1. 学习路径页；
2. 教程阅读页；
3. 练习列表页；
4. 练习工作区；
5. 单元测验作答页；
6. 测验结果与成绩历史页；
7. 设置与本地用户管理页。

练习工作区由题面、编辑器、操作区、保存状态、结果面板和提示/解析组成。结果面板只接收结构化 `JudgeReport`，不通过解析终端文本推断结果。

教程阅读页除正文外还需提供：阅读进度已读标识、「标记为已读」按钮、锚点目录（用于跳转与恢复位置）。已读置位规则见 9.1 的派生表 —— 前端负责检测「滚动到正文末尾且累计停留 ≥ 30 秒」并调用 `saveReadingPosition`，**判定逻辑不应散落在组件里**，宜封装成单个 `useReadingProgress` 一类的 hook，便于单测。

### 7.2 状态划分

| 状态 | 所属位置 | 说明 |
|---|---|---|
| 当前本地用户 | Application Service + Zustand 镜像 | 后端为数据归属依据，前端只展示和发起切换 |
| 当前路由和选中内容 | React Router / 页面状态 | 不作为长期数据源 |
| 教程、题面和公开样例 | 前端缓存 | 来源于后端 DTO，不直接加载隐藏测试 |
| 教程已读状态与阅读位置 | SQLite（`tutorial_progress`） | 按 `(userId, tutorialId)` 归属；重启恢复到锚点 |
| 测验题目与草稿答案 | 前端页面状态（草稿宜按用户持久化） | 题目 DTO 不含答案；草稿处理遵循 SRS QUIZ-011：若不持久化，离开页面、切换用户或关闭应用前必须二次确认并提示作答将丢失 |
| 测验成绩与历史 | SQLite + 前端展示缓存 | 每次提交追加，历史不覆盖 |
| 当前编辑器文本 | CodeMirror | 编辑期间唯一最新文本来源 |
| 每题已保存 revision | Zustand + 后端返回值 | 用于 UI 状态及保存队列控制 |
| 当前判题任务 | Zustand | 任务 ID、阶段、取消状态、已收到事件序号 |
| 持久化进度 | SQLite | 前端不将其当作可任意写本地存储 |
| 编辑器字号等设置 | SQLite | 重启恢复 |

隐藏测试、测验正确答案、参考答案和完整内容包不应被打包进前端 JavaScript。前端通过后端命令按操作获取允许展示的数据；测验提交后才返回正确答案和解析。

### 7.3 编辑器与自动保存

1. `load_code` 返回该题持久化的 `generation` 和最新已接受 revision；编辑器后续变化在此基础上递增 revision。
2. 停止输入约 800 ms 后，将最新 `generation + revision` 加入该题前端串行保存队列。
3. 后端另设每题串行临界区，统一处理保存和模板恢复，不能仅依赖前端队列保证写入顺序。
4. 后端只接受 generation 匹配且 revision 大于该 generation 最近已接受值的保存；迟到旧 generation 返回 `STALE_GENERATION`、旧 revision 返回 `STALE_REVISION`，均不得覆盖新代码。前端把这两个码当作「别人已经改过，需要重新加载」处理，不提示为系统故障。
5. 同一题较旧请求返回时不得覆盖较新的 UI 保存状态；失焦、`Ctrl+S`、运行和提交时刷新队列。
6. 恢复模板前由 UI 二次确认。后端在同一临界区内递增 generation、重置 revision 并写入模板，使重置前已排队或迟到的保存全部失效。
7. 运行或提交必须使用**编辑器当前文本**作为判题源码，并在同一临界区内校验、保存、取本次请求字节生成快照（见 8.2）。不读取磁盘上的旧 `.c` 文件。
8. 正常关闭时等待队列落盘；保存失败应提示并允许用户取消关闭或复制代码。
9. 后端使用同目录临时文件和原子替换；原子替换只防止部分写入，陈旧写防护由 generation/revision 规则负责。
10. 离开练习工作区（路由跳转、切换题目、关闭标签）前必须等待该题保存队列落盘；保存失败应阻止跳转并提示，不得静默丢弃未保存内容（对应 EDT-005）。
11. 编辑器处于输入法组合态期间不得触发自动保存，避免 800 ms 去抖把半成品拼音写入磁盘；组合结束后重新计时。
12. 自动保存有 2 MiB 硬上限；超出时后端返回 `SOURCE_TOO_LARGE`，前端保留编辑器内容并提示，不视为判题错误。

保存队列、后端临界区及 generation/revision 均以 `(userId, problemId)` 为键。`switch_user` 前必须刷新旧用户保存队列、使旧 `sessionId` 失效并销毁旧编辑器会话；迟到请求不得作为新用户保存。

**UserContext 的捕获时机必须是入队时**：网关在请求进入串行队列的瞬间捕获并冻结 `UserContext{userId, sessionId}` 快照，随请求一并保存，发送时使用该快照。禁止网关在发送时读取全局可变上下文 —— 否则切换用户后队列中残留的旧用户保存会被归到新用户。后端一律用 `sessionId` 校验，不匹配返回 `SESSION_EXPIRED` 且不写入任何数据。集成测试必须包含"切换用户后触发旧队列保存"的夹具。

### 7.4 网关接口

前端定义本地与远程可共同实现的窄接口。所有用户相关调用由网关在**入队时捕获并冻结** `UserContext{userId, sessionId}`（见 7.3）；后端校验其仍为当前活动会话，拒绝切换前会话的迟到请求。该机制用于保证数据完整性，不构成身份认证。

```text
BootGateway
  getBootContext() → {userId, sessionId, displayName, appVersion, contentVersion, toolchainStatus}
                                    # 应用启动与会话失效后重新引导的唯一入口

LearningGateway
  getLearningPath()                 # 含 unitStatus / lessonStatus / recommendedItem
  getTutorial(tutorialId)
  saveReadingPosition(tutorialId, anchorId, readState)   # 已读状态与阅读位置持久化
  listProblems(filter)              # filter: unitId? lessonId? type? difficulty? status?
  getProblem(problemId)
  getSolution(problemId)            # 参考解答与解析，仅在用户请求后返回

UserGateway
  listUsers()
  createUser(displayName)
  switchUser(userId) → new UserContext
  renameUser(userId, displayName)   # P1 可选能力
  deleteUser(userId)                # P1 可选能力；仅非当前用户，至少保留一个档案

QuizGateway
  getQuiz(quizId)                  # 不含正确答案和解析；带当前内容版本的草稿（可能为 null）
  saveQuizDraft(quizId, answers)   # 去抖写入 + 关闭握手 / 切换前 flushAll 刷盘
  submitQuiz(quizId, answers, clientAttemptId)
  getQuizResult(attemptId)
  getQuizHistory(quizId)

CodeGateway
  loadCode(problemId) → source + generation + revision
  saveCode(problemId, source, generation, revision)
  resetCode(problemId, generation) → newGeneration + template

JudgeGateway
  run(problemId, source, generation, revision)
  submit(problemId, source, generation, revision)
  cancel(taskId)
  getCurrentJudge()
  getResult(taskId)

ProgressGateway
  getSettings()
  updateSettings(settings)
  clearLearningProgress() → BootContext
  getThirdPartyNotices()           # 不带 UserContext；四组结构化清单（工具链 / Rust / npm / WebView2）编译期内嵌，永远可用
  getLicenseText(group, name, version) → LicenseText | null   # 不带 UserContext；按需取一条许可全文，未收录返回 null，不返回错误
```

`UserGateway.switchUser` 与 `ProgressGateway.clearLearningProgress` 返回完整 `BootContext`（新 sessionId 在内），前端与首次启动、`SESSION_EXPIRED` 后的重新引导共用一条 `applyBootContext` 路径；调用前先 `flushAll`（见 7.3 的刷盘钩子）。

每个网关方法的错误返回统一使用 `OperationError{code, message, retryable, detail}`，`code` 取值见 SRS 7.9。

网关方法与第 8.1 节命令表**双向一一对应**，唯一的例外是 `JudgeGateway.run` 与 `JudgeGateway.submit` 共同映射到 `start_judge`（用 `mode` 参数区分）—— 前端保留两个方法是为了让调用点自解释，不必让每个调用点手写 `mode: "SUBMIT"`。除此之外，新增任一侧都必须同步另一侧。

首版只实现 Tauri 本地网关。接口存在不代表需要提前实现 HTTP 客户端或抽象所有可能的远程功能。

---

## 8. IPC 与数据契约

### 8.1 Tauri 命令

建议命令如下，名称可在详细设计时调整：

| 命令 | 作用 | 关键限制 |
|---|---|---|
| `get_boot_context` | 返回当前会话、用户、内容版本与工具链自检状态 | 应用启动与 `SESSION_EXPIRED` 后重新引导的唯一入口；无档案时返回 `needsProfile` 标志 |
| `get_learning_path` | 获取当前用户的大/小单元、练习、测验和进度 | 含按确定性规则派生的 `unitStatus` / `lessonStatus` / `recommendedItem`；不返回隐藏测试或测验答案 |
| `get_tutorial` | 获取单篇小单元教程 Markdown 及元数据 | 仅允许有效内容 ID，返回对应练习入口 |
| `update_tutorial_progress` | 保存教程已读状态与最近阅读锚点 | 按 `(userId, tutorialId)` 落库；`anchorId` 必须是该教程内已存在的锚点，否则返回 `CONTENT_CORRUPT` 且不写入 |
| `list_problems` | 获取练习列表和当前用户完成状态 | 同时支持大单元 `unitId` 与小单元 `lessonId` 筛选，以及练习类型、难度和完成状态 |
| `get_problem` | 获取题面、模板、公开样例和提示 | 默认不返回答案；绝不返回隐藏用例 |
| `list_users` / `create_user` | 查询或创建本地用户档案 | `list_users` 返回 `UserSummary{userId, displayName}`（按创建时间）；使用不可变用户 ID，显示名称可重复；`create_user` 把新档案设为当前用户但**不轮换会话**，前端紧接着调用 `switch_user` |
| `switch_user` | 切换活动用户会话并返回完整 `BootContext` | 前端先按旧会话 `flushAll`（去抖中的修改、阅读位置、测验草稿），失败则不切换；有活动判题（含取消中）时返回 `USER_SWITCH_BLOCKED` 且不写任何数据；成功后旧 sessionId 立即失效 |
| `rename_user` | 重命名本地用户档案，返回 `UserSummary` | 不改变用户 ID、数据归属、当前用户与会话（不轮换）；名称规则与建档共用（去空白后 1–32 字符）；目标不存在 → `CONTENT_NOT_FOUND{userId}` |
| `delete_user` | 删除非当前本地用户及其代码、进度、设置和成绩，返回剩余档案 | 两次确认并明确范围；只能删非当前档案且至少保留一个（否则 `USER_DELETE_BLOCKED{reason: current-user \| last-profile}`，不可重试）；活动判题（含取消中）返回 `USER_SWITCH_BLOCKED{reason: judge-active}`，取消后可重试；单事务级联删除 + 尽力清磁盘目录；不轮换会话 |
| `get_quiz` | 获取大单元测验题目、分值与当前内容版本的草稿 | 不返回正确答案和解析；草稿只在 `contentVersion` 与当前一致时返回 |
| `save_quiz_draft` | 保存测验作答草稿 | 按 `(userId, quizId)` upsert；答案引用非法（未知题 / 未知选项 / 单选多选）返回 `QUIZ_CONTENT_INVALID` 且不写；提交在同一事务消费草稿 |
| `submit_quiz` | 评分并追加当前用户成绩 | clientAttemptId 幂等；系统错误不生成 0 分 |
| `get_quiz_history` | 获取当前用户最近、最佳和历史成绩 | 不读取其他用户记录；最佳成绩只在同一 `contentVersion` 内比较 |
| `get_quiz_result` | 获取当前用户指定提交的成绩及提交后解析 | attemptId 必须归属当前用户，不返回其他用户记录 |
| `get_solution` | 用户请求后返回参考解答和解析 | 不改变完成状态 |
| `load_code` | 加载用户代码或初始模板 | 路径由后端根据题目 ID 决定，返回 generation 和最新 revision |
| `save_code` | 串行、原子保存代码 | 校验 generation/revision 并拒绝陈旧写；源码硬上限 2 MiB，超出返回 `SOURCE_TOO_LARGE`；不接受任意目标路径 |
| `reset_code` | 恢复指定题模板 | 与保存共用临界区并递增 generation，不影响其他题目 |
| `start_judge` | 启动运行或正式提交 | 全局单任务；源码取请求中的编辑器文本并在同一临界区内校验保存；源码超过 64 KiB 时返回 `SOURCE_JUDGE_LIMIT` 且不启动任务 |
| `cancel_judge` | 取消任务 | 只能取消现有本地任务 |
| `get_current_judge` | 获取当前活动或最近完成任务 ID | 用于组件重挂载和事件订阅恢复 |
| `get_judge_result` | 查询活动或最近完成任务的完整报告 | 较早任务只保证查询 SQLite 摘要；应用进程重启后不承诺恢复完整报告 |
| `clear_progress` | 清空当前用户学习状态、判题结果、测验成绩与草稿，返回完整 `BootContext` | 保留该用户代码与设置且**递增 generation / revision**（不得回到初值）；与 `switch_user` 同一应用级协调区，活动任务中返回 `USER_SWITCH_BLOCKED`；成功后轮换会话，不影响其他用户 |
| `get_settings` / `set_settings` | 读取和更新允许项 | 使用字段白名单 |
| `get_third_party_notices` | 第三方许可：内置 GCC 工具链的许可全文（`licenses.txt`）+ 编译期内嵌的四组结构化清单（工具链 / Rust / npm / WebView2，§16.1） | 不带用户上下文；工具链缺失、文件不存在或读取失败一律返回 `available=false` / `text=null`，**不返回错误**（INS-006）；四组清单与工具链是否安装无关 |
| `get_license_text` | 返回一条许可全文 `LicenseText{textId, fileName, text}`（§16.1；`textId` 同文本共用，按内容去重） | 不带用户上下文；`group` 取 `toolchain` / `rust` / `npm` / `webview2`（精确小写）；包不存在、版本不符或该包未收录全文一律返回 `null`，**不返回错误**；全文编译期内嵌，首次调用时解析索引，不在启动路径 |

不向前端提供通用 `execute(command)`、`read_file(path)`、`write_file(path, content)` 或 `query_as_user(userId)` 命令。除创建、切换、重命名和删除档案这些明确的用户管理命令外，用户相关命令必须携带并校验当前 `UserContext`，用户 ID 由后端会话解析后作为存储归属。

本表与 7.4 节网关接口**双向一一对应**：每个网关方法在此有唯一一行，每行也必须有一个网关方法。新增任一侧都必须同步另一侧。所有命令的失败返回统一使用 8.5 节的错误 DTO。

### 8.2 核心请求模型

```json
{
  "protocolVersion": 1,
  "userId": "local-user-uuid",
  "problemId": "loop-sum-001",
  "contentVersion": "2026.12",
  "mode": "SUBMIT",
  "source": "#include <stdio.h>\n...",
  "sourceGeneration": 3,
  "sourceRevision": 42
}
```

**判题源码一律来自本次请求的编辑器文本**，后端不读取磁盘上的旧 `.c` 文件作为判题输入。固定顺序为：进入 `(userId, problemId)` 临界区 → 校验 generation/revision → 用请求中的 `source` 覆盖保存并推进 revision → 以**本次请求的字节**生成不可变快照交给 `judge-core`。这是 SAV-004「保存失败不得提交旧代码」与 JDG-016 的唯一自洽实现：保存失败就在进入 `JudgeService` 之前终止，绝不回退到上一次快照。

题目、测试用例与资源限制由 Application Service 从内容仓库加载后注入 `JudgeRequest`，`judge-core` 不直接访问内容仓库，也不知道隐藏用例存放在哪里。`userId` 是后端验证 UserContext 后生成的内部字段，前端不能通过提交任意用户 ID 改变归属；前端也不能提交测试答案、编译器路径或自定义资源限制。

### 8.3 核心结果模型

```json
{
  "protocolVersion": 1,
  "taskId": "01...",
  "userId": "local-user-uuid",
  "problemId": "loop-sum-001",
  "mode": "SUBMIT",
  "status": "WA",
  "failedCaseNumber": 3,
  "limitEventAtMs": 2001,
  "compileDiagnostics": [],
  "caseResults": [
    { "caseNumber": 1, "status": "PASSED", "durationMs": 12, "truncated": false },
    { "caseNumber": 3, "status": "WA", "durationMs": 8, "truncated": false,
      "stdout": "...", "expected": "..." }
  ],
  "persisted": true,
  "systemErrorCode": null,
  "startedAt": "...",
  "finishedAt": "...",
  "durationMs": 0
}
```

要求：

- **`status` 是任务级状态**，取值限定为 SRS 7.6「任务级状态」表的枚举：`AC | PUBLIC_PASSED | WA | TLE | RE | OLE | MLE | CE | COMPILE_TIMEOUT | CANCELLED | SYSTEM_ERROR`。
- **`caseResults[].status` 是用例级状态**，取值限定为 SRS 7.6「用例级状态」表：`PASSED | WA | TLE | RE | OLE | MLE | SKIPPED`。两套枚举不可混用；`SKIPPED` 表示因失败即停或取消而未执行。
- `limitEventAtMs` 记录执行器**首次**观测到限制事件的相对时刻，供 10.6 的两级优先级判定与 E06/E07 断言使用；无限制事件时为 `null`。
- `truncated` 表示该用例输出或该字段是否被截断，`originalBytes` 给出截断前的原始字节数（与 SRS 7.7 的展示上限对应）。
- `persisted=false` 表示判题已完成但摘要写入 SQLite 失败；前端仍应展示结果，同时提示「本次结果未能写入历史」（对应 SRS 12.2）。
- `systemErrorCode` 仅在 `status == SYSTEM_ERROR` 时非空，用于区分工具链缺失、清理超时等不同修复建议，**不改变 `status` 枚举**。
- 公开用例结果可以包含输入、期望和有界实际输出；隐藏用例 DTO 不得包含输入、期望输出或实际输出。
- 编译诊断中的临时路径宜映射为稳定的 `main.c` 展示名；诊断总量在后端截断到 64 KiB。
- 大输出在后端即截断，不能先发送完整内容再由 UI 隐藏。
- `protocolVersion` 用于未来桌面升级和 Web API 兼容。

### 8.4 判题事件

```text
JudgeStarted       taskId, sequence, mode
JudgeStageChanged  taskId, sequence, SAVING|COMPILING|RUNNING
CaseFinished       taskId, sequence, caseResult
JudgeFinished      taskId, sequence, finalReport
JudgeFailed        taskId, sequence, systemErrorCode, message
```

每个事件携带 `taskId` 和单调递增 `sequence`。前端忽略非当前任务或重复序号事件；最终结果应可通过查询命令恢复，不能完全依赖事件推送。`JudgeFailed` 只在 `SYSTEM_ERROR` 路径发出，且必须携带 `systemErrorCode` 与可展示的 `message`。

### 8.5 操作错误 DTO

所有命令的**可预期失败**（区别于判题结果中的 `SYSTEM_ERROR`）统一返回：

```json
{
  "code": "STALE_REVISION",
  "message": "代码已被其他操作更新，请重新加载",
  "retryable": false,
  "detail": { "expectedRevision": 42, "actualRevision": 43 }
}
```

- `code` 取值**必须**是 SRS 7.9 操作错误码表中的枚举值，前端据此写确定性分支，不得解析 `message` 文本。
- `message` 是面向用户的中文提示，可随时调整，不构成契约。
- `retryable` 表示同一请求原样重试是否**可能**成功（如 `DISK_FULL` 为 `true`、`STALE_REVISION` 为 `false`）。
- `detail` 是自由结构，按 `code` 不同而不同，前端只在诊断页展示。

**判题状态与操作错误码是两套正交的枚举**（SRS 3.4 约束 14）：`start_judge` 因源码超限被拒绝时返回操作错误 `SOURCE_JUDGE_LIMIT`，**不产生任何 `JudgeReport`**；而 `JudgeReport.status == SYSTEM_ERROR` 表示任务已经启动但执行过程中发生内部故障。二者不可互相替代。

常见映射：

| 场景 | `code` | `retryable` |
|---|---|---|
| 自动保存时 revision 不匹配 | `STALE_REVISION` | `false` |
| `reset_code` 后旧页面提交 | `STALE_GENERATION` | `false` |
| 会话已因切换用户失效 | `SESSION_EXPIRED` | `false` |
| 已有活动判题任务 | `TASK_IN_PROGRESS` | `true` |
| 源码超过 2 MiB 保存上限 | `SOURCE_TOO_LARGE` | `false` |
| 源码超过 64 KiB 判题上限 | `SOURCE_JUDGE_LIMIT` | `false` |
| 判题前置自检发现工具链缺失 | `TOOLCHAIN_UNAVAILABLE` | `false` |
| 磁盘写入失败 | `SAVE_FAILED` / `DISK_FULL` | `true` |

---

## 9. 应用服务与任务管理

### 9.1 Application Services

应用服务负责：

- 提供启动引导上下文：当前用户、会话、内容版本与工具链自检状态；
- 创建、列出、切换和重命名本地用户档案，恢复最近活动用户；可选的 P1 删除能力只处理非当前用户，并在二次确认后删除其全部学习数据，且至少保留一个档案；
- 校验 `UserContext{userId, sessionId}`，以当前后端会话解析数据归属；
- 加载学习路径并合并当前用户的 SQLite 进度；
- **按确定性规则派生完成状态与推荐项**（见下），派生结果不落库，每次查询现算；
- 保存教程已读状态与最近阅读锚点，按 `(userId, tutorialId)` 归属；
- 返回教程、公开题面、提示和参考解答；
- 加载和保存当前用户的每题代码；
- 创建运行/提交任务，接收核心判题结果并保存结果摘要；
- 仅在正式提交 AC 时更新当前用户的首次完成时间与完成时的内容版本；
- 返回不含答案的测验，校验提交，调用 `quiz-core` 评分并追加成绩；
- 查询当前用户的最近成绩、最佳成绩和完整历史；
- 清空当前用户学习记录和测验成绩，默认保留该用户代码；
- 将内部异常统一映射为系统错误或明确操作错误。

#### 学习状态派生规则

派生是**纯函数**：输入为内容清单（含顺序）与该用户的 SQLite 进度行，输出为状态树与推荐项。规则与 SRS LRN-010～LRN-014 一一对应，实现时两边必须同步修改：

| 对象 | 完成判定 |
|---|---|
| 教程 | `tutorial_progress.readState == true`。置位事件：滚动到正文末尾且累计停留 ≥ 30 s，或用户主动点击「标记为已读」，二者之一 |
| 小单元练习 | 该题存在一条 `SUBMIT` 且 `status == AC` 的判题记录 |
| 小单元 | 其教程已读 **且** 其关联的全部 `LESSON` 练习均为 AC |
| 大单元 | 全部小单元完成 **且** 至少一道大单元综合练习 AC **且** 该大单元测验存在一次 `passed == true` 的记录 |
| 推荐下一项 | 按内容清单顺序取第一个未全部完成的大单元，只在该大单元内依次取：第一个未完成的小单元 → 第一道未完成的综合练习 → 尚未通过的测验；该大单元完成后才看下一个大单元（按单元推进，不跨单元推荐）。全部完成时返回 `allCompleted=true` 标志，不返回空值 |

实现要点：

1. 派生应在一次 `get_learning_path` 调用内完成，查询次数与内容条目数成线性关系，不得对每个小单元各发一次查询（NFR-PERF-004）。
2. 完成状态记录**完成时的内容版本**；内容升级后不自动撤销已完成状态，但前端宜显示「内容已更新」提示（对应 SRS 9.3 第 10 项）。
3. 锚点必须是教程内显式声明且构建期校验唯一的 ID，不得由中文标题自动生成 slug —— 标题文案一改，全部用户的阅读位置就会失效。

Tauri 命令处理函数只负责参数转换、调用应用服务和返回 DTO，避免成为第二个业务核心。

### 9.2 Task Manager

任务管理器维护：

```text
Idle(lastCompletedReport?)
  └─ start → Active(taskId, cancellationToken, taskHandle)
Active
  ├─ finish → Idle(lastCompletedReport = finalReport)
  ├─ cancel → Cancelling(taskId, cancelStartedAt)
  ├─ 任务总墙钟超时 → Idle(lastCompletedReport = systemErrorReport{TASK_DEADLINE_EXCEEDED})
  └─ system failure → Idle(lastCompletedReport = systemErrorReport)
Cancelling(taskId, cancelStartedAt)
  ├─ 清理成功 → Idle(lastCompletedReport = cancelledReport)
  └─ 5 秒内未能终止 → Idle(lastCompletedReport = systemErrorReport{CLEANUP_TIMEOUT})
```

规则：

1. 全局最多一个 Active/Cancelling 任务。
2. 任务存在时，新运行或提交返回操作错误 `TASK_IN_PROGRESS`，不得排队创建多个学生进程。
3. 每个任务持有唯一 ID、所属 `userId`、用户 `sessionId`、取消令牌、代码快照和临时目录。
4. Active/Cancelling 判题或正在提交的测验存在时，拒绝切换用户、清空学习进度与删除档案并返回 `USER_SWITCH_BLOCKED`；取消判题后须等待清理和任务终态落库，才能切换。
5. 任务完成后按任务创建时的用户 ID 保存结果。旧会话失效只阻止新请求，不能把已启动任务的结果转记到另一用户。
6. 用户继续编辑不会改变任务快照。
7. 完成、取消、异常和应用退出均进入统一清理路径；所有终态报告都返回 Application Service 统一保存摘要。
8. 清理失败应记录系统日志，但不能把已经确定的学生结果随意改成 CE/WA。
9. Task Manager 在内存中保留活动任务及最近一个完成任务的完整 `JudgeReport`，供事件丢失后查询；查询时校验任务归属，较早任务只保留 SQLite 摘要。
10. 组件重挂载可通过 `get_current_judge` 获取当前用户的活动或最近任务 ID，再恢复事件订阅或查询结果；不能因切换用户获取上一用户报告。
11. 首版不要求应用进程重启后恢复正在执行的判题或完整逐用例报告；重启后只恢复持久化摘要。
12. **`Cancelling` 必须有超时出口。** 进入 `Cancelling` 后启动 5 秒计时；若进程树仍无法终止，转入 `Idle` 并以 `SYSTEM_ERROR{CLEANUP_TIMEOUT}` 结案，UI 提示「建议重启应用」。此时必须把残留临时目录与 PID 登记到**待清理列表**（持久化到 SQLite），由下次启动期清扫处理。没有这条出口，一旦 `TerminateJobObject` 失败，应用将永久无法判题也无法切换用户。
13. **任务总墙钟 60 秒。** 编译（≤10 s）与全部用例（≤2 s/个）之和在正常情况下不会触及，但清理阶段卡住时需要兜底。超时后强制走取消路径并判 `SYSTEM_ERROR{TASK_DEADLINE_EXCEEDED}`。
14. 单实例约束：应用全局只允许一个进程实例，第二实例在获取单实例锁失败后应将焦点交给已有主窗口并自行退出，**不得进入数据库初始化或迁移**（见 ADR-014、SRS INS-007）。全局单任务、generation/revision 临界区与 `current_user_id` 都只在单进程内有效，第二个进程会绕过全部保护。

#### 关闭流程

应用关闭必须按固定顺序执行，总预算 8 秒（对应 SRS 5.3）：

```text
1. 拒绝新的判题与保存请求（返回 TASK_IN_PROGRESS / 内部关闭中错误）
2. 刷新全部保存队列 —— 任一保存失败则中止关闭并提示用户（不得丢未保存内容）
3. 若存在 Active/Cancelling 任务：置 Cancelling 并等待，最多 5 秒
4. 落库全部任务终态摘要
5. 写入 clean shutdown 标记
6. 退出进程
```

第 3 步超时后不阻塞退出，但要把残留目录登记到待清理列表并跳过第 5 步的 clean 标记。第 2 步失败必须中止整个关闭流程 —— 关闭失败可恢复，未保存内容丢失不可恢复。

#### 启动期清扫

启动早期（数据库打开之后、首屏渲染之前）执行：

1. 读取上次关闭标记；若缺失，说明上次异常退出，记录 WARN 日志并在诊断页提示「上次未正常退出」。
2. 删除待清理列表中的全部条目，并清除登记。
3. 删除 `<数据目录>\tmp\`（默认 `%LOCALAPPDATA%\com.clearner.desktop\tmp\`）下所有 `*.tmp` 文件（任何年龄）。
4. 删除该目录下修改时间早于 24 小时的 `judge-*` 目录（跳过 24 小时内的，避免误删并发实例的目录 —— 虽然单实例约束下不应出现）。
5. 清扫失败只记录日志，不阻塞启动。

### 9.3 本地用户与单元测验

#### 用户服务与会话生命周期

`User Service` 管理无密码的本地用户档案。`userId` 由后端生成的 UUID 等不可变标识表示；`displayName` 仅用于展示，可重复，永不参与文件路径或数据外键。首次启动若无档案，引导用户创建；重启后恢复最近活动用户。

本地档案用于分离同一 OS 账户下的学习数据，不是登录认证、操作系统权限边界或防作弊机制。任何能访问该 OS 账户和本地文件的人都可能查看或修改数据。

用户切换按以下顺序执行：

```text
刷新当前用户保存队列并确认成功
→ 检查无活动判题和测验提交
→ 使旧 sessionId 失效
→ 设置新活动 userId 并生成新 sessionId
→ 清除前端旧用户编辑器、报告、测验草稿和缓存
→ 加载新用户的学习路径与设置
```

用户切换与启动判题/测验提交须在同一应用级串行协调区执行，避免检查后又创建旧用户任务。若存在活动任务，已完成保存但不切换。保存失败、活动任务未结束或数据库操作失败时不完成切换，UI 保持原用户上下文。后端根据当前会话解析 `userId`；前端显示同名用户时同时使用稳定的选择项标识，但不能依赖名称区分数据。

实现（阶段 1c）：协调区是 `application` 内一个 `tokio::sync::RwLock<()>`——**所有写命令**（`save_code` / `reset_code` / `start_judge` / `submit_quiz` / `save_quiz_draft` / `update_tutorial_progress` / `set_settings` / `create_user`）持读锁，`switch_user` 与 `clear_progress` 持写锁并要求判题管理器空闲（否则 `USER_SWITCH_BLOCKED`），锁顺序固定为「关闭闸门 → 协调区 → 会话 → 各服务内部锁」，`start_judge` 的读锁在任务 spawn 前释放、不跨任务持有。会话由 `SessionRing` 持有，切换 / 清空成功后轮换，`check_session` 只接受当前值。前端顺序固定为「`flushAll`（含刷盘钩子：编辑器去抖、阅读位置、测验草稿）→ 命令 → `applyBootContext` → 按 `sessionId` 清空用户范围 store → 回学习路径页」。

#### 测验服务与评分核心

| 组件 | 职责 |
|---|---|
| `Quiz Service` | 校验当前用户、加载测验、验证答案结构、协调幂等检查和事务 |
| `quiz-core` | 不依赖 Tauri、数据库或系统 API 的纯函数评分；处理单选、多选和判断题 |
| `QuizAttempt Repository` | 追加不可变成绩记录，查询最近、最佳及全部历史 |
| 内容仓库 | 仅在后端提供正确答案和解析；公开题目 DTO 不包含这些字段 |

评分规则：

1. 单选和判断题所选答案与标准答案完全一致才得该题分值。
2. 多选必须选项集合完全相等才得分；忽略选项排列顺序，重复选项先按协议校验拒绝，不给部分分。
3. 未作答计 0 分；总分是各题得分之和，不使用负分。
4. 测验总分等于各题配置分值之和；`totalScore` 与 `passingScore` **必须**由内容显式声明，构建期校验 `totalScore == 各题分值之和` 且 `0 < passingScore <= totalScore`。首版内容规范固定每份 10 题、每题 10 分、总分 100、通过分 60（对应 SRS QUIZ-005 与 8.6）；`score >= passingScore` 为通过。
5. 提交后生成每题得分、总分、是否通过、提交时间，以及允许展示的正确答案和解析。
6. 内容缺失、答案无效或分值不一致返回操作错误 `QUIZ_CONTENT_INVALID`；存储失败返回 `QUIZ_STORAGE_FAILED`。二者都**不生成 0 分记录、不覆盖历史**，也不映射成判题的 `SYSTEM_ERROR`（两套枚举正交，见 8.5）。

#### 提交顺序与幂等

```mermaid
sequenceDiagram
    actor U as 用户
    participant UI as React UI
    participant API as Quiz Service
    participant CORE as quiz-core
    participant DB as SQLite

    U->>UI: 提交测验
    UI->>API: UserContext + quizId + answers + clientAttemptId
    API->>DB: 查询当前用户的 clientAttemptId
    alt 已存在相同提交
        DB-->>API: 原不可变成绩记录
        API-->>UI: 返回原结果，不重复追加
    else 首次提交
        API->>API: 校验测验、题目和答案结构
        API->>CORE: 题目答案、分值和用户作答
        CORE-->>API: 逐题得分、总分和通过状态
        API->>DB: 事务内复查唯一键并追加成绩
        DB-->>API: 不可变成绩记录
        API-->>UI: 测验结果、正确答案和解析
    end
```

`clientAttemptId` 由前端在一次用户提交动作中生成，按钮重试复用同一值，新一次主动作答生成新值。数据库对 `(user_id, client_attempt_id)` 建唯一约束；仅前端防重复点击不构成幂等。唯一键冲突时读取原记录；若同一键对应不同测验或答案摘要，返回 `QUIZ_ATTEMPT_CONFLICT`，不能把它当成另一次成功提交。

成绩追加和幂等记录在同一事务完成。读取历史按提交时间倒序；每次有效提交都保留，不能按“每用户每测验一条”覆盖。

实现（阶段 1c）：不「先查后插」，而是同一事务内 `INSERT OR IGNORE`；影响行数为 0 即命中 `(user_id, client_attempt_id)`，同事务读回原记录比对 `quiz_id` 与答案摘要（`quiz_core::canonical_answers`：题目 id 排序、每题选项排序去重后的紧凑 JSON）——都相同则原样返回已存结果，否则 `QUIZ_ATTEMPT_CONFLICT`。事务内同时删除该测验草稿。

**最佳成绩只在同一 `contentVersion` 内比较**：跨版本的总分不可比（v1 总分 100、v2 总分 120 时「最高分」无意义）。`quiz_attempts` 表记录提交时的 `contentVersion`，查询最佳成绩时按 `(userId, quizId, contentVersion)` 分组取最高分，并列时取最早达到该分数的记录；历史列表仍返回全部版本并标注版本号。学习路径的测验节点（`QuizNode`）：`passed` = 任一版本有过通过；`lastScore` = 最新一条（任意版本）；`bestScore` = 仅当前内容版本内的最高分（无则 `null`）。

**未完成草稿**：宜按 `(userId, quizId)` 持久化到 SQLite（`quiz_drafts` 表），在作答变化时去抖保存。若首版不实现持久化，则**必须**在离开测验页、切换用户或关闭应用前二次确认并提示「作答将丢失」—— 二者必居其一，不允许静默丢弃（对应 SRS QUIZ-011）。无论哪种方案，切换用户后新用户不得看到上一用户的草稿。阶段 1(c) 已实现持久化：作答变化 800 ms 去抖写入 `save_quiz_draft`，页面卸载与关闭握手 / 切换用户前经刷盘钩子写回；`submit_quiz` 在追加成绩的**同一事务**删除草稿；`get_quiz` 只在草稿的 `contentVersion` 与当前一致时回传；`clear_progress` 事务也删除草稿。草稿同样要校验答案引用（未知题 / 未知选项 → `QUIZ_CONTENT_INVALID`，不写）。

---

## 10. 判题核心设计

### 10.1 核心组件

| 组件 | 职责 |
|---|---|
| `JudgeService` | 执行编译、逐用例运行、按模式决定停止策略和最终结果生成 |
| `JudgeRequest` | 内部完整请求，由 Application Service 构造：源码快照（取本次请求字节）+ 题目 + 用例 + 模式 + 限制 + 任务总墙钟 deadline |
| `JudgeReport` | 稳定结果契约，不依赖终端文本 |
| `OutputNormalizer` | 纯字节规范化与比较 |
| `DiagnosticParser` | 解析可识别的 GCC 行列诊断，保留原始文本 |
| `ToolchainResolver` | 验证内置编译器及受控环境，禁止 PATH 回退 |
| `ProcessExecutor` | 平台执行器抽象，处理进程和管道 |
| `ResourceLimits` | 编译/运行时间、源码及输出上限 |
| `CleanupGuard` | 任务作用域内的进程和临时目录清理 |

### 10.2 判题顺序图

```mermaid
sequenceDiagram
    actor U as 用户
    participant UI as React UI
    participant API as Application Service
    participant SAVE as Storage
    participant J as judge-core
    participant P as Process Executor
    participant DB as SQLite

    U->>UI: 运行或提交
    UI->>API: problemId + 编辑器当前文本 + generation/revision
    API->>API: 进入 (userId, problemId) 临界区
    API->>SAVE: 校验 generation/revision，用请求文本保存并推进 revision
    SAVE-->>API: 保存成功
    Note over API: 以本次请求的字节生成不可变快照
    API->>API: 从内容仓库加载题目、用例与限制
    API->>J: JudgeRequest（快照 + 题目 + 用例 + 模式 + 限制）
    J->>P: 受控启动内置编译器
    P-->>J: 退出状态和有界诊断
    alt 编译失败或编译系统异常
        J-->>API: JudgeReport（CE/编译超时/系统错误）
    else 编译成功
        loop 按用例顺序执行（RUN 执行全部公开用例；SUBMIT 首个失败即停）
            J->>P: 新进程 + stdin + 独立工作目录
            P-->>J: 退出状态、stdout、stderr、限制事件及 limitEventAtMs
            J->>J: RE/限制判断及输出规范化比较
            J-->>API: CaseFinished
            API-->>UI: 转发 CaseFinished
        end
        J-->>API: JudgeReport
    end
    API->>DB: 所有终态统一保存摘要；仅正式 AC 更新完成状态
    API->>API: 缓存最近完整报告并清理任务
    API-->>UI: JudgeFinished / JudgeFailed
```

**保存失败必须在进入 `JudgeService` 之前终止操作**，并返回对应的操作错误（`STALE_REVISION` / `SOURCE_TOO_LARGE` / `SAVE_FAILED`），绝不使用上一次快照，也不产生任何 `JudgeReport`。

### 10.3 编译流程

1. 验证源码大小、内容版本、工具链清单和临时目录。
2. 生成唯一任务目录及 `main.c` 快照。
3. 使用编译器绝对路径；环境变量仅包含必要系统值和内置工具链路径，且**必须固定 `LC_ALL=C` 与 `LANG=C`** —— 否则中文系统上 GCC 可能输出中文（甚至 GBK 编码）诊断，`DiagnosticParser` 与「点击诊断跳转行列」会一起失效。工具链 manifest 同时应排除 `share/locale/**`。
4. 编译器及其 `cc1`、汇编器、链接器等子进程全部进入平台管理单元。
5. 异步读取诊断并执行 10 秒墙钟超时和取消。
6. 编译器正常执行并因源代码诊断拒绝编译时返回 CE；编译器 internal compiler error、异常终止、无法启动、文件缺失、工具链子进程故障或内部 I/O 错误返回 SYSTEM_ERROR。超时和取消不得仅依据非零退出码重新归类为 CE。
7. 编译成功但有警告时保留诊断并继续测试。
8. 可执行文件仅存在于任务临时目录。

首版参数为 `-std=c17 -O0 -Wall -Wextra -static-libgcc`（必要时改用 `-static`）。**静态链接不是可选项**：学生 exe 在任务临时目录中运行，旁边没有 `libgcc_s_seh-1.dll` / `libwinpthread-1.dll`，而工具链解析又禁止 PATH 回退 —— 动态链接会让程序一启动就找不到 DLL，表现为无法解释的 RE。`-std=c17` 在 MinGW 下会定义 `__STRICT_ANSI__`，可能使 `%lld` / `%zu` / `%Lf` 等初学者高频格式符输出错误值（被判 WA 而非 CE，学生无从排查），必须在阶段 0 用 SRS TBD-13 的样例逐一验证并决定是否追加 `__USE_MINGW_ANSI_STDIO`。字符集参数和最终参数由阶段 0 验证后冻结，不使用 `-Werror`。

### 10.4 单用例运行流程

1. 为每个用例创建独立工作目录和新进程。
2. 并发执行 stdin 写入、stdout 读取、stderr 读取、退出等待、计时和取消监听。**四路并发在 Windows 上是死锁高发区**：Tokio 匿名管道在 Windows 上并非真异步，同时持有 stdout 独占读与 `wait()` 有已知死锁模式。阶段 0 必须用「输出正好填满管道缓冲区」和「子进程不退出也不输出」两个夹具验证，再冻结实现（对应 SRS TBD-15）。
3. stdin 写完后关闭；若学生程序提前退出，写入端 Broken Pipe 不应被误判为系统故障。
4. stdout/stderr 分通道保存有界片段，但使用共享计数器执行合计 1 MiB 上限。
5. 达到输出上限立即终止管理单元并返回 OLE，并记录 `limitEventAtMs`。
6. 超过 2 秒墙钟时间终止管理单元并返回 TLE，并记录 `limitEventAtMs`。
7. 进程退出码非零返回 RE，即使 stdout 匹配也不例外。
8. 正常退出后使用统一 `OutputNormalizer` 比较 stdout。**只有 stdout 参与比较**；stderr 仅在 OLE 判定中计入，且不参与期望输出比对。
9. 停止策略按模式区分：`SUBMIT` 首个失败即停止后续用例；`RUN` **执行全部公开用例**并展示每个用例的结果（公开用例只有 1–2 个，对初学者价值更高；对应 SRS JDG-014）。
10. 清理当前进程和工作目录，避免下一用例受到残留影响。

不得使用 Shell 字符串拼接重定向 stdin/stdout；应由进程 API 直接传参和建立管道，降低注入及转义错误。

**崩溃对话框必须抑制**：学生程序触发未处理异常时，Windows Error Reporting 会弹出崩溃对话框并挂住进程，直到有人点击 —— 这会把 2 秒的 TLE 变成「卡死」。执行器必须在进程创建阶段就禁用 WER UI（`SetErrorMode` 的 `SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS`，或经 Job Object 的 `JOB_OBJECT_UILIMIT_*`），并验证「空指针解引用」样例能在 2 秒内稳定判为 RE。

### 10.5 输出比较

输出比较实现必须是平台无关纯函数，Windows 和 Linux 共用同一组 golden tests：

```text
0. 剥离双方内容开头的 UTF-8 BOM（EF BB BF）
1. CRLF → LF
2. 逐行去除末尾 SPACE / TAB
3. 去除输出末尾空行
4. 比较剩余完整字节序列
```

第 0 步不能省：期望输出文件一旦被内容作者用「UTF-8 with BOM」保存，该题所有提交都会 WA，且极难定位。内容规范同时要求 `tests/*.json`、`statement.md`、`template.c`、`solution.c` 一律为 UTF-8 无 BOM + LF，构建期校验（对应 SRS 8.4）。

不忽略行首空格、行内多余空白、大小写和额外 token，不做数值近似。显示层 UTF-8 解码失败不能影响原始比较结果或导致崩溃。

### 10.6 结果优先级

**第一级：硬优先级**，仅用于互斥分类 —— 高优先级事件存在时，低优先级不可能产生：

```text
内部故障 / 无法启动 / 清理超时 → SYSTEM_ERROR
用户取消未完成任务           → CANCELLED
编译未成功                   → CE 或 COMPILE_TIMEOUT
运行态事件                   → 见第二级
```

规则：编译未成功就不得产生任何运行态状态；`SYSTEM_ERROR` 与 `CANCELLED` 互斥且都高于编译态；内部故障不得映射成学生失败。

**第二级：运行态内部**，分三步：

1. **`RE` 与 `WA` 跟限制事件互斥。** 只要触发了限制事件（TLE/OLE/MLE），进程就是被执行器终止的，退出码不可信 —— 既不判 `RE` 也不判 `WA`。反过来，进程正常退出（退出码 0）或自行异常退出（退出码非零）时，也不可能同时存在限制事件。因此 `RE > WA` 是长期不变的上位关系：进程异常退出时，即使 stdout 与期望完全一致也判 `RE`。
2. **限制事件之间（TLE / OLE / MLE）由 `limitEventAtMs` 决定** —— 取时间戳最早的事件。这是因为「先检测到为准」在实现上不可复现：程序在 1.9 s 写满 1 MiB、在 2.0 s 触墙钟，若判题线程调度顺序不同，同一份代码可能得到不同结论，E06/E07 会出现不可复现差异。把 `limitEventAtMs` 放进 `JudgeReport` 后，测试可以直接断言它。
3. **时间戳相同时按「更具体、更可操作的诊断优先」兜底**：`OLE > MLE > TLE`。输出超限能直接告诉学生「打印太多了」，内存超限指向数组大小，而「太慢」是最不具体的结论。

以上次序与 SRS 7.6 判定要求第 4 条**完全一致**，两处必须同步修改。

正常结束的映射：

```text
公开运行全部通过 → PUBLIC_PASSED
正式提交全部通过 → AC
```

`PUBLIC_PASSED` 与 `AC` 都是任务级状态，用例级通过一律记 `PASSED`（见 SRS 7.6 的两张枚举表）。

---

## 11. 跨平台执行器与工具链

### 11.1 平台抽象

平台执行器负责的能力：

```text
spawnManagedProcess(spec) → ManagedProcess
writeStdin / readStdout / readStderr
waitForExit
terminateProcessTree
applySupportedLimits
cleanup
```

`judge-core` 只使用上述能力和跨平台状态，不直接引用 Win32 或 Linux 系统调用。若某平台不能可靠支持某项限制，应明确返回能力信息或系统错误，不得静默宣称已执行。

### 11.2 Windows MVP 执行器

1. **必须直接使用 `CreateProcessW`**，不能用 `tokio::process::Command` / `std::process::Command`。原因：标准库不暴露主线程句柄，无法在进程执行任何指令之前把它放进 Job Object。需要的手工流程是 `CreateProcessW` + `CREATE_SUSPENDED` + `CREATE_NO_WINDOW` + `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` → `AssignProcessToJobObject` → `ResumeThread`。**Job 分配失败时必须直接返回 `SYSTEM_ERROR` 且绝不 `ResumeThread`** —— 一旦恢复了未受管的进程，它可能无限运行且无法被终止。
2. `CREATE_NO_WINDOW` 不是美化项：学生程序是控制台程序，缺这个标志每个用例都会闪一次黑框，且可能抢走焦点（对应 SRS NFR-USA 的无干扰要求）。
3. Job 配置为句柄关闭时终止关联进程（`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`），并覆盖编译器及学生程序创建的子进程。
4. 使用 Win32 Job API（`TerminateJobObject`）终止整个进程树，而不是只终止直接子进程。
5. 使用匿名管道和有界缓冲读取输出，但注意 10.4 第 2 条的 Windows 并发约束。
6. 墙钟时间由 Tokio 计时，最终终止由 Windows 执行器完成。
7. 内存 256 MiB 仅为待验证目标（`JOB_OBJECT_LIMIT_PROCESS_MEMORY`）；未通过测试前不作为可靠验收承诺。启用后用例级与任务级都应支持 `MLE` 状态。
8. 抑制崩溃对话框（见 10.4），并在清理临时目录前确认关联进程已退出，处理 Windows 文件占用与句柄继承。
9. 只继承显式白名单句柄（`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`），避免学生进程继承 Job 句柄、管道写端或应用自身的文件句柄。

### 11.3 Linux 后续执行器

Linux 适配建议使用：

- 独立进程组/会话，支持终止整个组；
- `setrlimit` 提供适用的基础资源限制；
- cgroups v2 提供内存和 PID 限制；
- `wait4`、procfs 或 cgroup 数据获取资源使用；
- Tokio 负责异步管道、墙钟计时和取消；
- 清理时检查组内及 cgroup 内残留进程。

单独使用进程组不等于完整隔离。后续 Web Worker 还需要 mount/network namespace、seccomp、只读文件系统和非特权用户等措施。

首版 CI 可先编译并测试平台无关核心及 Linux 执行器原型，但 Linux 发布仍需另行确定发行版、WebKitGTK 和工具链/sysroot 策略。

### 11.4 工具链解析

`ToolchainResolver` 应：

1. 从应用资源目录解析当前平台工具链根目录；
2. 读取工具链 manifest，验证版本、必要文件及哈希；
3. 返回编译器、汇编器、链接器、头文件和运行库的受控配置；
4. 使用绝对路径，不搜索用户 PATH；
5. 不回退到 MSVC、WSL、系统 GCC 或开发机路径；
6. 将缺失、损坏或不兼容报告为 `TOOLCHAIN_UNAVAILABLE` / `TOOLCHAIN_INTEGRITY_FAILED`（判题进行中则映射为 `SYSTEM_ERROR` 并带 `systemErrorCode`）；
7. 记录版本和故障摘要，不记录完整源码。

**自检必须分三段**，因为全量 SHA-256 与 NFR-PERF-002「冷启动 ≤3 s」直接冲突 —— 数百 MB 的工具链每次启动都算哈希必然击穿预算：

| 阶段 | 触发时机 | 范围 | 预算 | 失败后果 |
|---|---|---|---|---|
| 启动自检 | 每次启动，异步执行，不阻塞首屏 | 读 manifest + 关键文件存在性与大小 | < 100 ms | 诊断页提示，练习页禁用判题按钮 |
| 完整性校验 | 安装/升级后首次启动，或用户手动触发 | 全量 SHA-256 | 不设启动预算（显示进度） | 结果按工具链版本缓存；失败即禁用判题并给出修复指引 |
| 判题前置检查 | 每次 `start_judge` | 只查 manifest 指纹是否与已缓存的校验结果一致 | < 50 ms | 返回 `TOOLCHAIN_UNAVAILABLE`，不启动任务 |

这同时定义了 SRS INS-003（P0）的自检时机与范围。

**实现落点（阶段 2(a)）**：manifest 即 `.toolchain/files.json`（与 `report.json` / `licenses.txt` 同层，`ucrt64/` 不含自身清单），由 `fetch-toolchain fetch` 写出、`fetch-toolchain verify` 离线核对；结构为逐文件 `{bytes, sha256}`（`/` 分隔的相对路径 → BTreeMap），**指纹 = 对 key 字节序拼接 `"{path}\0{sha256}\n"` 做 SHA-256**，fetch-toolchain 与 application 同一算法、共用夹具 `tests/fixtures/toolchain-files/minimal/`。三段都在 `application`：启动自检 `boot::check_toolchain`（定位 → 读清单 → `check_key_files`：清单里 `bin/` 下与 `cc1*` 的条目只查存在与大小 → 与缓存比对），完整性校验 `boot::verify_toolchain`（`spawn_blocking` 跑 `toolchain::verify_full`，字节进度 ≥ 100 ms 节流经 `toolchain-status` 事件推送，关闸可中止），判题前置检查 `JudgeManager::ensure_toolchain_ready` → `toolchain::precheck`。校验结果缓存在 `app_settings.toolchain_integrity`（无迁移），缓存键 = **应用版本 + lock SHA-256 + 清单指纹** 三元组，任一不同即重做全量。状态机 `Checking → Ready | Corrupt`，另加 `Missing`：`Ready` 之前 `start_judge` 返回 `TOOLCHAIN_UNAVAILABLE{state: verifying}`（严格模式）；清单缺失 / 损坏、关键文件不符、全量不符与前置检查发现清单变化都是 `Corrupt` + `TOOLCHAIN_INTEGRITY_FAILED`，`detail.stage` 区分 `manifest` / `key-files` / `full` / `manifest-changed` / `internal`，各列表最多 50 条并置 `truncated`。`Corrupt` 保留目录，设置页据此显示路径并允许手动重新校验。

Windows 和后续 Linux 应尽量使用相同 GCC major 版本。Linux 的 glibc、动态链接器和 sysroot 兼容性必须单独验证，不能只复制开发机 `/usr/bin/gcc`。

---

## 12. 数据架构

### 12.1 Windows 数据布局

数据目录名 = 应用标识符 `com.clearner.desktop`（阶段 2(b) 决策 D23）：Tauri 的 `app_local_data_dir()` 与 NSIS 卸载器的 `${BUNDLEID}` 都取自 `tauri.conf.json` 的 `identifier`，三处相等由 `apps/desktop/src-tauri/tests/data_dir.rs` 钉死。它**与安装目录 `%LOCALAPPDATA%\Clearner\` 分离**（SRS 3.3「数据位置」；§16.1 安装布局）。

```text
%LOCALAPPDATA%\com.clearner.desktop\       # paths::data_root()；CLEARNER_DATA_DIR 可覆盖
├─ clearner.db
├─ users\
│  └─ <userId>\
│     └─ code\
│        └─ <problemId>\main.c
├─ tmp\                                    # 判题临时根目录（见下）
├─ logs\
│  ├─ clearner.log.<日期>
│  └─ ...有界轮转文件（≤ 7 份 ∧ 总量 ≤ 32 MiB）
└─ EBWebView\                              # WebView2 用户数据（Tauri 按 app_local_data_dir 自动放置；
   └─ ...                                  #   不受 CLEARNER_DATA_DIR 控制）

判题临时目录（在上述 tmp\ 之下，与用户数据同级而非系统 TEMP）
└─ <userId>\
   └─ judge-<taskId>\
      ├─ main.c
      ├─ program.exe
      └─ cases\<caseId>\
```

临时目录路径**必须包含 `userId` 段**（SRS 9.1 要求绑定用户 ID 和任务 ID）：排查问题时能直接定位到是哪个用户的哪个任务，且清扫时可以按用户隔离。放在 `%LOCALAPPDATA%` 下而不是系统 `TEMP`，是因为 `TEMP` 可能被系统清理工具或其他程序删除，且不保证对当前用户可写。建议整条路径保持 ASCII-only（工具链可重定位性与非 ASCII 路径是两件事，见 SRS TBD-12）：编译期 `TEMP`/`TMP` 指到任务目录的 `tmp\`，而 MSYS2 的 `cc1` / `as` 用 ANSI API 在 TEMP 下创建 `.s` / `.o`，路径字符必须是系统 ANSI 代码页能表示的——中文 Windows（ACP 936）的中文用户名可用，非中文 locale 的非 ASCII 用户名会让 `as` 报 `can't create … .o`（2(b) 在 CI 上复现，见 `phase-2-report.md` §10.6 第 14 条）；整条判题链路本身走宽字符 API，cwd / 相对文件名不受影响。**2(c) 实验（`phase-2-report.md` §11.4）进一步确认工具链自身路径与 `-o` 输出目录同样受 ACP 限制，8.3 短路径修法被否定。D33 采用轻量方案 A**：保持 `SYSTEM_ERROR{TOOLCHAIN_UNAVAILABLE}` 分类，`judge-core::diagnostics::looks_like_ansi_path_failure` 命中实测的 `as` / `ld` 失败特征时，仅在 message 中说明 TBD-12 与修复方向；设置页工具链区以 `[data-toolchain-path-limit]` 常驻展示纯 ASCII 用户名 / 安装路径与系统区域设置指引。不实施 ASCII 硬链接树或 ASCII 任务根。

安装目录中的教程、测试和模板视为只读资源，不在其中保存用户进度。代码目录只使用后端生成的不可变 `userId`，不能使用可重复、可修改的显示名称。卸载默认保留所有用户数据，并在卸载说明中明确；卸载器的「删除应用数据」勾选框（默认不勾）才删除上述数据目录（SRS DAT-006）。

后续 Linux 使用符合 XDG 的用户数据、缓存和临时目录约定，不改变逻辑实体。

### 12.2 SQLite 逻辑表

| 表 | 主要字段 | 说明 |
|---|---|---|
| `users` | `user_id`、显示名称、创建时间、更新时间 | 不可变 UUID 主键；显示名称可重复 |
| `app_settings` | 设置键、JSON 值 | 应用级白名单设置，包括最近活动 `current_user_id` |
| `tutorial_progress` | `user_id`、`tutorial_id`、`lesson_id`、已读状态、最近阅读锚点、最近阅读时间 | 联合主键 `(user_id, tutorial_id)`；`lesson_id` 为冗余列，便于按小单元聚合 |
| `problem_progress` | `user_id`、`problem_id`、代码路径、保存 generation、最新已接受 revision、首次完成时间、完成时内容版本、最近任务 ID、内容版本 | 联合主键 `(user_id, problem_id)`；完成事实与最近结果分离 |
| `submission_summaries` | 任务 ID、`user_id`、题目 ID、模式、状态、失败用例号、`limit_event_at_ms`、耗时、创建时间、内容版本 | 每个用户每题宜保留最近 20 条 |
| `quiz_attempts` | `attempt_id`、`user_id`、`quiz_id`、内容版本、`client_attempt_id`、提交摘要指纹、得分、总分、通过状态、提交时间、结果 JSON | 追加式不可变成绩（迁移 `0004`）；`attempt_id` 为主键，唯一约束 `(user_id, client_attempt_id)`，`CHECK(0 <= score <= total_score)`；`user_id` 级联删除 |
| `quiz_drafts` | `user_id`、`quiz_id`、答案 JSON、内容版本、更新时间 | 联合主键 `(user_id, quiz_id)`；提交事务消费草稿，`clear_progress` 事务清空（迁移 `0004`） |
| `pending_cleanup` | 路径、PID、创建时间 | 待清理列表；由 `Cancelling` 超时与异常关闭写入，启动期清扫消费 |
| `user_settings` | `user_id`、设置键、JSON 值、更新时间 | 每个用户独立；只接受白名单键 |

迁移版本由 `sqlx::migrate!` 自带的 `_sqlx_migrations` 表承载，**不另建 `schema_migrations` 表** —— 两套迁移记录会让「当前版本是多少」出现两个真相源。

实现要求：

- 启用外键约束和合理的事务；所有学习、提交和成绩查询显式包含 `user_id`，不能仅由前端筛选；
- `quiz_attempts` 只提供追加和查询，不提供更新成绩路径；最近/最佳成绩从历史派生，不另设可覆盖的当前分数；存储层唯一的 `DELETE FROM quiz_attempts` 在 `clear_progress` 事务内（架构 9.3 的协调区保证它与提交互斥），append-only 由 API 面保证；
- `clear_progress`（`storage::clear_user_progress`，单事务）：`problem_progress` 行**不删**，改为 `generation + 1`、`revision + 1`、`completed_at / completed_content_version / last_task_id` 置空（代码文件与 `code_path` 保留）；再删除该用户的 `submission_summaries`、`tutorial_progress`、`quiz_attempts`、`quiz_drafts`；**不动** `user_settings` 与其他用户的任何行；
- 可评估 WAL 与 busy timeout，避免后台写入和读取互相阻塞；
- 首版不需要通用 Repository 支持所有数据库，数据访问 SQL 应集中在 `storage`；
- 迁移失败保留原数据库并提示，不直接删除重建；
- 最近结果保存成功后，按当前用户和题目清理超出保留数量的摘要；
- 不在数据库中默认保存完整源代码、隐藏输入或完整学生输出；测验结果 JSON 只保存**提交后允许展示的**评分快照（每题得分、正确答案、解析），不含作答前不可见的内容结构。

**关于「早期无用户概念的预览数据」迁移**：首版是 V1.0，不存在需要迁移的历史用户数据，因此这不作为 MVP 交付项。仅当内部预览版已经在真实机器上产生过数据时才启用受控迁移流程（创建「默认用户」、把旧进度和结果归属该用户、把旧 `code/<problemId>` 移至其目录）。移动失败保留原文件并中止升级，不静默丢弃或复制成多份相互冲突的数据。正式新建数据库直接采用每用户 Schema，不创建多余的默认档案。

### 12.3 文件一致性

1. 每题代码路径由后端根据已验证的 `userId` 和内容 ID 生成，前端不能指定任意路径。
2. 保存和模板恢复进入后端按 `(userId, problemId)` 划分的串行临界区；保存只接受当前会话、当前 generation 和更大的 revision，模板恢复递增 generation。
3. **写入顺序固定为**：写同目录临时文件 → `fsync` → 原子替换 `main.c` → 提交数据库事务推进 `revision`。原子替换只防止「文件写了一半」，陈旧写防护完全由 generation/revision 规则负责，两者不能互相替代。
4. 崩溃恢复规则（启动时对每个 `(userId, problemId)` 判定）：

| 现象 | 含义 | 处理 |
|---|---|---|
| DB 有行、无 `main.c` 文件 | 原子替换未完成 | 用 `template.c` 重建文件，保留 DB 的 generation/revision |
| 有 `main.c`、DB 无行 | 替换成功但事务未提交 | 以文件为准新建行，revision 记为 1 |
| 存在 `*.tmp` | 中途崩溃 | 直接删除（`main.c` 仍是一致状态） |

5. 代码写入成功但结果摘要写入失败时，代码仍保留，`JudgeReport.persisted=false`，结果照常展示并提示「本次结果未能写入历史」，同时记录系统日志。
6. 应用升级不得覆盖任何用户的代码。
7. **`clear_progress` 必须在同一事务内保留或递增 generation，不得让它回到初值**，并使当前 `sessionId` 失效、进入同一 `(userId, problemId)` 临界区。否则清界面前入队的陈旧保存会因为「generation 相等且 revision 更大」被接受，覆盖用户刚清空后重新写的代码（对应 SRS DAT-003）。
8. 自动保存有 **2 MiB 硬上限**，超出返回 `SOURCE_TOO_LARGE`，前端保留编辑器内容并提示 —— 这不是判题错误。64 KiB 是启动判题的源码限制，超出返回 `SOURCE_JUDGE_LIMIT`，同样不记为 CE 或 `SYSTEM_ERROR`。两个上限都必须在 IPC 层就截断请求，不能先接收 100 MB 再拒绝。

---

## 13. 内容架构

### 13.1 内容包结构

```text
content/
├─ manifest.json                 # 内容版本、大单元和学习顺序
├─ units/
│  └─ <unitId>/unit.json        # 小单元、综合练习和测验关联
├─ lessons/
│  └─ <lessonId>/lesson.json    # 所属大单元、教程和小单元练习关联
├─ tutorials/
│  └─ <tutorialId>/
│     ├─ meta.json
│     └─ index.md
├─ problems/
│  └─ <problemId>/
│     ├─ problem.json            # 元数据、练习类型、格式、范围、限制引用
│     ├─ statement.md
│     ├─ template.c
│     ├─ hints.json
│     ├─ solution.c
│     ├─ explanation.md
│     └─ tests/
│        ├─ public.json
│        └─ hidden.json
└─ quizzes/
   └─ <quizId>/quiz.json        # 大单元、说明、通过分、题目、答案、分值和解析
```

练习元数据使用 `LESSON` 或 `UNIT_COMPREHENSIVE` 明确类型：前者关联所属小单元，后者关联大单元且不冒充某个小单元练习。每道练习和每份测验使用稳定 ID；一个资源可被合理复用，但内容清单必须显式声明关联，不能仅靠标题或显示顺序推断。

实际文件是否合并可在详细设计时调整，但 DTO 必须区分公开题面、判题专用数据、作答前测验数据和提交后结果。

### 13.2 内容加载与校验

**ID 语法**：所有内容 ID（`unitId` / `lessonId` / `tutorialId` / `problemId` / `quizId`）必须匹配 `^[a-z0-9][a-z0-9-]{0,63}$`，且不得为 Windows 保留名（`con` `prn` `aux` `nul` `com1`–`com9` `lpt1`–`lpt9`）。ID 会直接成为安装目录下的目录名，写成大写、下划线、中文或 `aux` 都会在某台机器上炸掉。

校验分两个 profile，**必须都实现，不能只做其中一个**：

| Profile | 何时运行 | 检查内容 | 失败后果 |
|---|---|---|---|
| `coverage` | 每次构建、每次 CI、开发期每次改动 | 结构完整性：Schema、ID 语法与唯一性、关联 ID 存在且类型正确、锚点唯一、教程唯一归属、测验分值自洽、教程示例与参考解答可编译运行 | 构建失败 |
| `release` | 仅发布前（打 tag、出安装包） | `coverage` 的全部 + **绝对数量**：12 个大单元、24 个小单元、24 道小单元练习、12 道综合练习、12 份测验 | 发布失败 |

把绝对数量从每次构建的检查里拆出来，是因为阶段 1 只交付 1 个大单元 / 3 个小单元 / 6 道练习 / 1 份测验 —— 若用绝对数量做日常校验，阶段 1 的内容永远无法通过构建。CI 调用方式：常规流水线跑 `content-lint --profile coverage`，发布流水线跑 `content-lint --profile release`。

`coverage` 检查项：

1. 使用 JSON Schema 校验所有单元、教程、题目、测试和测验；识别教程中标记为可运行的示例，并**实际编译运行**其测试输入/预期输出（对应 SRS E11 与 NFR-MNT-007）。
2. 每个小单元关联一篇有效教程和至少一道 `LESSON` 类型练习；每个大单元关联至少一道 `UNIT_COMPREHENSIVE` 类型练习和一份有效测验。
3. 所有关联 ID 唯一、存在且类型正确。
4. **每篇教程只能归属一个小单元**（`tutorialId` 在整个内容包中唯一归属）。虽然 13.1 允许「一个资源可被合理复用」，但教程一旦挂两个小单元，`tutorial_progress` 就需要两行独立的「已读」，用户在小单元 A 读过之后到小单元 B 还要再读一遍 —— 首版不允许这种复用。
5. 每篇教程的标题必须带**显式稳定锚点**，同一教程内锚点唯一。禁止由中文标题文本自动生成 slug：标题文案一改，全部用户的阅读位置就失效。
6. 公开样例即公开用例，数量 1–2 个；题面必须展示全部公开用例，构建期校验一致性。测试用例编号规则：公开 1–2 个，隐藏 5–8 个。
7. 校验测验题型、稳定题目 ID、选项 ID、正确答案、正整数分值；`totalScore` 必须等于各题分值之和，`0 < passingScore <= totalScore`；多选答案至少包含两个有效选项，单选和判断答案唯一。
8. 所有内容文件（`tests/*.json`、`statement.md`、`template.c`、`solution.c`）必须为 UTF-8 无 BOM + LF。BOM 会让该题所有提交判 WA（见 10.5 第 0 步）。
9. 参考解答 `solution.c` 必须能通过该题全部用例；模板 `template.c` 必须能编译（可以有警告）。

加载与运行时规则：

10. 启动时读取 manifest 和内容版本，不必一次将全部 Markdown 加载到前端；加载期只校验 manifest 与 ID，不做全量哈希（见 11.4 的三段自检）。
11. 加载时检查稳定 ID、关联 ID 和必要文件，损坏内容返回 `CONTENT_CORRUPT` / `CONTENT_NOT_FOUND`。
12. `get_problem` 只返回题面、公开样例、模板和提示；`get_quiz` 只返回说明、题目、选项和分值，不返回答案或解析。
13. **`judge-core` 不直接访问内容仓库**：题目、用例与限制由 Application Service 加载后注入 `JudgeRequest`。隐藏用例只由 Application Service 在构造判题请求时读取，`judge-core` 不知道它们存放在哪里。测验答案只由 Quiz Service 在评分时使用，并在提交成功后按结果 DTO 返回。
14. 参考答案仅在用户请求后由独立命令 `get_solution` 返回。
15. 内容升级通过 ID 和版本迁移进度及成绩关联，不按数组下标关联；历史成绩保留提交时内容版本和必要评分快照。

### 13.3 Markdown 安全与离线

- 使用 `react-markdown` 默认转义行为，不引入 `rehype-raw` 渲染原始 HTML。
- 不执行教程中的脚本、iframe 或远程 embed。
- 图片、字体、图标和代码高亮资源全部本地打包。
- 外部链接首版可只展示地址或由用户确认后打开，不作为教程理解依赖。
- Markdown 中的代码示例只是文本，只有用户明确进入练习并运行时才编译。

---

## 14. 安全与隐私架构

### 14.1 Tauri 最小权限

1. Capabilities 只声明实际使用的窗口、事件和应用命令。
2. 不开放任意 Shell 执行、任意进程启动或无边界文件系统作用域。
3. 后端命令只接受内容 ID、任务 ID、源码和明确设置，不接受可执行文件路径或测试路径。
4. 用户相关命令只接受经后端验证的当前 `UserContext`；不开放任意指定用户 ID 的通用查询、保存或成绩接口。
5. 配置严格 CSP，不加载远程脚本、样式、字体或页面。
6. 使用本地构建资源，不在生产前端中启用开发者远程调试接口。
7. 所有命令进行参数长度、枚举和 ID 校验。

### 14.2 学生代码边界

- 学生程序以当前用户权限运行，仍可能访问文件、网络或其他本地资源。
- Job Objects、进程组、超时和输出限制只处理常见失控，不保证防御恶意程序。
- 本地隐藏用例和测验正确答案都存在于用户可访问的安装资源或后端数据中，无法防止有技术能力的用户提取，不能用于安全考试或反作弊承诺。
- 无密码本地用户档案只是学习数据命名空间，不是身份认证；任何使用同一 OS 账户的人都可以切换档案，文件权限也不因应用内用户切换而改变。
- 产品帮助应提示不要运行来源不明的代码。
- 首版不以管理员身份运行学生程序。

### 14.3 隐私

- 首版无在线账号和业务网络接口；本地显示名称不属于账号凭证。
- 不发送源代码、用户资料、进度、测验成绩、测试结果、日志或统计。
- 日志只记录必要的内部用户 UUID、任务 ID、状态、工具链版本和必要系统错误，不记录显示名称、完整源码、测试输入、完整学生输出或完整测验作答。
- 日志按天轮转、保留 7 份，启动时清扫到总量 ≤ 32 MiB（`tracing-appender` 没有按大小轮转，总量上限由 `clearner-desktop` 启动期清扫保证，删最旧、只认 `clearner.log.YYYY-MM-DD`）。
- 未来 Web 版会上传源代码和学习数据，必须另行更新隐私说明、认证授权和用户授权，不能沿用“数据永不离开本机”的表述。

---

## 15. 可靠性、性能与可观测性

### 15.1 可靠性设计

| 故障 | 架构措施 |
|---|---|
| UI 事件重复或乱序 | taskId + sequence，最终结果可查询 |
| 保存请求乱序 | 按用户和题目串行、generation/revision 和旧响应保护 |
| 切换用户后的迟到请求 | 新 sessionId、旧会话拒绝、**UserContext 在入队时冻结**、清除旧前端缓存 |
| 同名本地用户 | 不可变用户 ID 主键和每用户目录，不以显示名称关联 |
| 测验重复提交 | clientAttemptId、数据库唯一约束、事务内复查和原结果返回 |
| 判题期间继续编辑 | 不可变代码快照（取请求字节，非磁盘文件） |
| 学生程序崩溃 | 独立进程，主应用不等待在 UI 线程；WER 对话框抑制 |
| 死循环/大量输出 | 墙钟计时、共享输出计数、进程树终止、任务总墙钟 60 s |
| 子进程残留 | 平台管理单元 + 统一 CleanupGuard |
| 进程无法终止 | `Cancelling` 5 秒超时出口 + 待清理列表 + 启动期清扫（9.2） |
| 应用重复启动 | 单实例插件，锁获取在数据库初始化之前（ADR-014） |
| 应用异常退出 | 启动期清扫 `*.tmp` 与超龄目录；关闭标记缺失时在诊断页提示 |
| 保存后立即关闭应用 | 关闭流程第 2 步强制刷新保存队列，失败则中止关闭（9.2） |
| Windows 文件占用 | 先终止并等待退出，再清理目录 |
| 数据库迁移失败 | 保留原文件，停止危险迁移并提示 |
| 工具链损坏 | manifest 三段自检、绝对路径、`TOOLCHAIN_INTEGRITY_FAILED` |
| 超大日志 | 后端有界捕获、UI 截断、日志轮转 |
| 判题摘要落库失败 | `JudgeReport.persisted=false`，结果仍展示并提示未写入历史 |

### 15.2 性能策略

- 启动时只加载学习路径摘要，不渲染全部教程和题库。
- 编译与判题在 Tokio 后台任务执行。
- 大结果在后端截断，事件只发送必要 DTO。
- 同一任务只编译一次，避免每个用例重复编译。
- 全局单任务限制资源争用。
- SQLite 按用户保存进度、成绩和提交摘要，代码保留为每用户文件。
- CodeMirror 按单文档加载，首版不初始化多个隐藏编辑器实例。
- 学习状态派生在单次调用内完成，查询次数与内容条目数成线性关系（9.1）。
- **工具链完整性校验的结果按版本缓存**，不做每次启动全量哈希（11.4）—— 否则 NFR-PERF-002 必然击穿。
- 中文字体使用系统字体栈，不随包打包 10–20 MB 的中文字体文件。

性能目标：参考设备冷启动不超过 3 秒，简单题公开用例编译运行不超过 5 秒；具体结果需实测，不能通过降低 2 秒学生程序时限伪造改善。

**测量点必须定义**，否则 NFR-PERF-002/003 无法验收（对应 SRS E19）：

| 指标 | 起始点 | 结束点 | 备注 |
|---|---|---|---|
| 冷启动 | 进程创建（`main` 入口） | 学习路径首屏可交互 | 需分别测「开机后首次」与「常态」；杀软首扫会显著影响首次 |
| 简单曲目编译运行总耗时 | `start_judge` 命令进入后端 | `JudgeFinished` 事件到达前端 | 需分别测冷/热（Defender 已扫描 `gcc.exe` 前后） |
| 单用例运行耗时 | `ResumeThread` | 进程退出或限制事件 | 2 秒墙钟只作用于此段 |

### 15.3 日志与诊断

日志事件至少包含：应用版本、内容版本、工具链版本、任务 ID、阶段、结果代码、耗时和系统错误摘要。对学生失败只记录必要统计，不记录完整输出。

诊断界面可显示日志位置和版本信息。首版不提供远程上传按钮。

---

## 16. 安装与部署架构

### 16.1 Windows 离线包

安装包包含：

```text
Clearner 桌面程序
Tauri 所需本地资源
React 静态构建产物
CodeMirror、Ant Design、字体和图标
教程、题库、单元测验及 Schema
内置 MinGW-w64/GCC 工具链和必要运行库
WebView2 固定运行时（阶段 2(b) 起，决策 D25）
第三方许可清单与许可全文
工具链与应用版本 manifest
```

要求：

1. 安装过程不能下载 WebView2 或任何编译组件。
2. **WebView2 采用 Fixed Version 运行时**，除非阶段 0 推翻下列推导。理由是三条约束叠加后没有别的选项：
   - 离线 → 不能用 bootstrapper（它要联网下载）；
   - 免管理员（第 4 条）→ 不能用 standalone 离线安装器（它与 bootstrapper 一样**只支持 per-machine 安装、需要提权**）；
   - 体积可接受 → Fixed Version 是唯一同时满足前两条的方案，代价是安装包增加约 100–250 MB。

   阶段 0 必须用真实安装包在**标准（非管理员）账户**下验证安装与运行，而不是只在开发者管理员账户下验证。同时需确定安装器类型（NSIS vs MSI）与 `installMode`（`currentUser` vs `perMachine`）—— 这两个选择会反过来约束 WebView2 方案。
   **阶段 2(b) 结论**：安装器 NSIS、`installMode: currentUser`（决策 D31）；开发机管理员账户下的安装 / 卸载走查已完成（`docs/phase-2-report.md` §10），**标准账户与干净 VM 断网实测留 2(c)**。
3. 不修改系统 PATH。
4. **应支持普通用户安装和运行**（不需提权）。
5. 工具链位于受控资源目录，应用使用绝对路径访问；整条安装路径宜保持 ASCII-only。
6. 在干净 Windows 虚拟机断网验证，开发机 MSVC/WSL 不参与。（2(c)）
7. 第三方许可清单随包可见，工具链再分发义务未关闭前不得发布。
8. **安装包与卸载器都应代码签名**（Authenticode）。未签名会触发 SmartScreen 警告并推高杀软误报率，直接污染阶段 3「首次安装」的观察结论。签名证书的获取与续期是独立的外部依赖，需在阶段 2 之前启动流程。**阶段 2(b) 暂不签名**（决策 D26；TBD-19 开放）：打包 overlay 里不写任何签名键位，日后加 `certificateThumbprint` / `digestAlgorithm: "sha256"` / `timestampUrl` 三行即可；`apps/desktop/src-tauri/tests/packaging.rs` 钉住「没有签名键位」，出现即失败，避免悄悄改了决定。
9. 卸载默认保留所有用户数据，并在卸载说明中明确。卸载器确认页的「删除应用数据」勾选框默认不勾选（tauri 模板行为）；勾选后删除的是 `%LOCALAPPDATA%\com.clearner.desktop\`（NSIS `${BUNDLEID}` = Tauri `identifier`，D23），勾选框文案在 `nsis/SimpChinese.nsh` 里说明了范围（DAT-006）。

**安装布局与实现落点（阶段 2(b)，决策 D24–D26 / D29 / D31；TBD-08 关闭）**：

```text
%LOCALAPPDATA%\Clearner\                      ← $INSTDIR（NSIS currentUser 默认 = %LOCALAPPDATA%\${PRODUCTNAME}，免管理员、无 UAC）
├─ clearner.exe / uninstall.exe               ← Tauri 壳（内嵌 dist 与许可清单 / 全文）
├─ content\                                   ← resources "../../../content/" → "content/"
├─ .toolchain\ucrt64\                          ← resources "../../../.toolchain/ucrt64/" → ".toolchain/ucrt64/"（目标目录名不能改：files.json 的 root = ucrt64）
├─ .toolchain\files.json | licenses.txt | report.json   ← 三份兄弟文件各一条映射
└─ .webview2\EBWebView\                       ← webviewInstallMode fixedRuntime（约 940 MB，258 个文件）

%LOCALAPPDATA%\com.clearner.desktop\          ← 数据目录（§12.1）与安装目录分离；WebView2 用户数据 EBWebView\ 也在这里
```

- 打包配置只在 `apps/desktop/src-tauri/tauri.packaging.conf.json`（`tauri build --config` 叠加），基础 `tauri.conf.json` 保持 `bundle.active = false`：固定运行时路径一旦写进基础配置，每次 `cargo build` 都会把约 1 GB 资源复制到 `target/release/`。`resources` 只能映射 `ucrt64/` 与三份兄弟文件，**绝不**映射整个 `.toolchain/`（会带上 `cache/` 里 100 MB 的下载包）。
- 运行期定位零改动即覆盖安装布局：内容包 `<exe_dir>/content`（`content_source.rs`）、工具链向上查找 `.toolchain/ucrt64`（`application::toolchain::locate`）、`files.json` = `<工具链目录>/../files.json`、`licenses.txt` 同层；固定运行时由 Tauri 用 `exe_dir.join(".webview2/EBWebView")` 设 `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER`，所以 `path` 只能是纯相对名且只能放 overlay。
- NSIS 单语言简体中文（`languages: ["SimpChinese"]`，不显示语言选择器；英文系统也显示中文安装向导，已知取舍）；`customLanguageFiles` 是**整份替换**：`nsis/SimpChinese.nsh` 为上游 tauri-cli 2.13.1 同名文件的复制，**只允许 `deleteAppData` 一处不同**，升级 `@tauri-apps/cli` 时与上游 diff 后再合并（`tests/packaging.rs` 钉住条数与唯一差异）。
- 命令：`cd frontend; npm run desktop:bundle`（= `tauri build --config src-tauri/tauri.packaging.conf.json -- --locked`，先跑 `npm run build`）→ `target/release/bundle/nsis/Clearner_<version>_x64-setup.exe`。前置：`fetch-toolchain fetch`、`fetch-webview2 fetch`、`gen-notices`。CI 侧 `.github/workflows/release.yml`（`v*` tag 或手动）产出同一文件作为 artifact（§18.2）。
- 数据目录改名（D23）：开发机旧 `%LOCALAPPDATA%\Clearner\`（1(b)–2(a) 的开发数据）与 `$INSTDIR` 撞车，安装前先改名备份；没有已发布用户，不做迁移。

**第三方许可清单与全文的形态（阶段 2(a) 清单、2(b) 全文；INS-006 / NFR-PKG-003；TBD-23 关闭）**：结构化 JSON `packaging/third-party-notices.json`，由 `tools/gen-notices` 生成——Rust 取 `cargo metadata --locked --filter-platform x86_64-pc-windows-msvc` 中 `source` 非空的包，npm 取 `frontend/package-lock.json` 的 `packages`（跳过根目录与 `link:`），工具链取 `packaging/toolchain.lock.json`，WebView2 取 `packaging/webview2.lock.json`（2(b) 起，决策 D27）；输出**确定性**（无时间戳，`generatedFrom` 记四份 lock 的 SHA-256，条目按 name / version 排序去重），每条 `{name, version, license, source[, licenseFile, repository]}`，同一包的不同版本各占一条。`application::notices` 以 `include_str!` **编译期内嵌**，安装包无需另带文件；`get_third_party_notices` 在原有 `licenses.txt` 全文（`available` / `text`，缺失不报错）之外返回 `toolchain / rust / npm / webview2` 四组，设置页每组先列 50 条、可展开。元数据缺许可证的条目必须在 `packaging/license-overrides.json` 带理由补上，`gen-notices --check`（CI Windows 作业）在清单漂移、缺许可证或 override 过期时退出码 1。来源页固定为 crates.io / npmjs.com / packages.msys2.org，不取 lock 里的镜像 `resolved`。

**许可全文**（决策 D28）：同一工具另产出 `packaging/license-texts.json`——每个包的全文 = 其 `license_file` 或包目录下 `LICENSE* / LICENCE* / COPYING*` 的拼接（段首 `===== <文件名> =====`；工具链组读 `<ucrt64>/share/licenses/<包名>/`），按内容 SHA-256 去重后 `id = <slug>-<sha256 前 8 位>`，四组各一张 `(name, version) → textId` 引用表，`withoutText` 列出未收录的包与原因（闭集 `no-license-file | no-license-dir | not-utf8 | unreadable`）。`application::notices::license_text(group, name, version)` 同样编译期内嵌、首次调用时建索引，`get_license_text` 按需返回一条全文，未收录返回 `null`；设置页每条许可右侧「查看全文」。`--check` 同时逐字节比对两份文件。全文只收录**能找到的**许可证文本：元数据写了许可证但包内没有文本文件的（npm 平台二进制包等）记入 `withoutText`，不另造文本。

### 16.2 Linux 后续包

Linux 适配时评估 AppImage、deb 等格式，并明确：

- 支持的发行版和架构；
- WebKitGTK 及系统依赖；
- 内置 GCC、运行库、动态链接器和 sysroot；
- XDG 数据目录；
- cgroups v2 可用性和降级行为；
- 无开发工具、断网环境的安装与判题测试。

首版不承诺上述包格式和发行版。

---

## 17. 未来 Web 演进架构

### 17.1 目标架构

```mermaid
flowchart LR
    B[浏览器 React 入口] -->|HTTPS JSON| API[Axum Web API]
    API --> AUTH[账号与授权<br/>未来需求]
    API --> PG[(PostgreSQL)]
    API --> Q[判题任务队列]
    Q --> W[隔离 Linux Judge Worker]
    W --> CORE[judge-core]
    CORE --> LX[Linux Process Executor]
    W --> TC[固定 C 工具链]
    API -->|SSE| B
```

### 17.2 复用与替换

| 模块 | Web 版处理方式 |
|---|---|
| React 页面与结果组件 | 尽量复用 |
| CodeMirror 编辑器 | 复用 |
| 本地 Tauri Gateway | 替换为 HTTP/SSE Gateway |
| Tauri Commands | 不由浏览器直接调用 |
| judge-core | 复用 |
| quiz-core | 复用评分规则；由服务端 Quiz Service 调用并写入成绩 |
| Windows Executor | Web Worker 不使用 |
| Linux Executor | 复用并加强隔离 |
| SQLite 本地进度 | 替换为服务端 PostgreSQL；离线桌面仍可保留 SQLite |
| 无密码本地用户 | 替换为服务端认证账号和授权主体，不直接复用本地 sessionId 作为 Web 身份凭证 |
| 本地内容仓库 | 改为服务端发布和版本管理 |
| 本地单任务限制 | 改为服务端队列和 Worker 并发控制 |
| 本地隐私模型 | 必须重新评审，源码将上传服务器 |

### 17.3 首版只做的准备

- 定义版本化请求、事件和结果 DTO；
- UI 通过网关访问业务服务；
- `judge-core` 不依赖 Tauri 和 Windows；
- 内容 ID 和结果枚举稳定；
- 前端不暴露隐藏测试。

首版不实现 Axum、账号、PostgreSQL、Redis、队列、SSE 服务或 Worker 部署，也不为未来不确定需求设计通用微服务平台。

### 17.4 Web 判题新增安全要求

远程判题运行的是其他用户提交的代码，不能沿用桌面“用户运行自己的代码”的信任假设。Worker 至少需要：

- 非特权用户和独立工作任务；
- 只读根文件系统和小型可写临时区；
- 禁止或严格限制网络；
- CPU、内存、PID、文件大小、输出和墙钟限制；
- namespace、seccomp 等隔离；
- 进程树清理及任务超时回收；
- 有界日志和源码保留策略。

仅使用 Docker 不应被描述为完整安全沙箱。Web 版需另行安全设计和评审。

---

## 18. 测试与 CI 架构

### 18.1 测试分层

| 层级 | 测试内容 |
|---|---|
| Rust 单元测试 | 输出规范化（含 BOM 剥离）、两级状态优先级、`limitEventAtMs` 判定、内容解析、限制配置、诊断解析 |
| `quiz-core` 单元测试 | 单选、多选顺序无关完全匹配、判断、未作答、逐题分值、总分、通过/未通过和非法输入 |
| Rust 契约测试 | JudgeRequest/Report 序列化、任务级与用例级枚举不混用、公开/隐藏字段隔离、测验作答前不含答案、协议版本、原始事件不携带隐藏数据、每个操作错误码都可序列化且 `retryable` 取值正确 |
| Windows 进程集成测试 | 编译、运行、CE/WA/TLE/RE/OLE/MLE、取消、孙进程清理、重复触发单任务、编译超时、任务总墙钟、清理超时兜底和工具链异常分类 |
| 存储集成测试 | 原子保存、按用户 generation/revision 陈旧写拒绝、保存与模板恢复交错、旧会话拒绝、`clear_progress` 后 generation 不回初值、迁移、进度和最近结果保留、崩溃恢复三条规则 |
| 用户隔离集成测试 | 两个同名用户的代码、设置、教程/题目进度、判题摘要和成绩隔离；活动任务禁止切换；清空单用户数据不影响他人；**切换用户后触发旧保存队列不得写入新用户** |
| 测验集成测试 | 成绩追加、不可变历史、最近/最佳成绩（限同一 `contentVersion`）、同一 clientAttemptId 并发/重试幂等、`QUIZ_ATTEMPT_CONFLICT`、内容非法与存储失败不生成 0 分 |
| 内容校验 | `coverage` profile：每个小单元有教程和练习，每个大单元有综合练习和有效测验；ID 语法与唯一性、关联 ID、类型、锚点唯一、教程唯一归属、分值自洽、UTF-8 无 BOM；所有可运行教程示例与参考解答自动编译运行并核对输出。`release` profile 另加绝对数量 |
| 前端组件测试 | 编辑器状态、保存状态、结果展示、输出 diff、测验作答/结果、当前用户标识、操作错误码的确定性分支、错误可访问性；IME 组合态不触发自动保存 |
| 题库与测验回归 | 所有参考答案 AC，典型错误程序触发预期分类，全部测验评分夹具通过 |
| Web 侧 E2E（Playwright + MockGateway） | 覆盖**全部** UI 流程：选择用户→教程→练习→运行→提交→测验→成绩历史→切换同名用户→各错误码分支。这是 E2E 的主体，不是补充 |
| 跨重启恢复（Rust 集成测试） | 代码、阅读位置、字号、当前用户、未完成草稿的落库与重载；直接调用存储层，不经 WebView |
| 桌面冒烟（`tauri-driver`） | **手动回归，不进 CI**：Tauri on Windows 需要 `tauri-driver` + 与 WebView2 同版本的 msedgedriver，跨进程重启与窗口重挂载极脆弱，把它当作主力 E2E 会让 CI 长期红。它只验证「真 WebView + 真 Rust + 真数据目录」这条链路能走通：启动 → 建档 → 学习路径 → 练习（键入 / 自动保存 / 运行 / 提交）→ 教程 → 测验 → 切换 / 重命名 / 删除用户 → 设置（字号、工具链校验、四组许可与按需全文）→ 关闭握手 → 重开恢复 → 清空进度 → 单实例 |
| 安装验收 | 干净 Windows 断网、无开发工具、WebView2 和 GCC 均不下载；卸载默认保留所有用户代码、进度和成绩。**2(b)**：开发机上对 `npm run desktop:bundle` 产物做安装 / 卸载 / 对已安装 exe 跑冒烟的走查（`docs/phase-2-report.md` §10）；标准账户 + 干净 VM 断网实测留 2(c) |
| 稳定性测试 | 至少 100 次混合提交，无持续进程、临时目录和内存增长。**2(c)**：`crates/application/tests/stability.rs`（`#[ignore]` 手动跑，真实 GCC + 真实 Windows 进程；每次提交后扫描工具链 / 任务根下的进程镜像与 `judge-*` 目录，每 10 次采样自身工作集；取消 ≤ 3 s、关闭握手 ≤ 8 s），实测见 `docs/phase-2-report.md` §11 |

**实现落点（阶段 1c）**：

- Web 侧 E2E = `frontend/e2e/`（Playwright + MockGateway，`npm run test:e2e`）。`vite --mode e2e` 用 `resolve.alias` 把所有 `import "../gateways"`（正则 `/^(?:\.\.?\/)+gateways$/`，只匹配目录入口，不劫持 `gateways/types` / `gateways/ipc`）替换成 `e2e/mock/index.ts`；mock 与用例都在 `src/` 之外，生产包不可能包含（`npm run check:offline` 扫 dist 里的 mock 哨兵与远程资源）。MockGateway 在 `window.__clearnerMock` 暴露内存状态与 `scenario(name)`（`judge-active`、`switch-blocked` 等），用例通过**真实点击**驱动页面而不是改 `location.hash`（hash 路由下直接改 hash 不会触发路由重渲染）。
- 「前端组件测试」= Vitest（node 环境，只测纯逻辑与 store：`lib/*.test.ts`、`stores/*.test.ts`、网关 invoke 契约），不起 DOM；组件渲染由 Playwright 覆盖。
- 「用户隔离集成测试」「测验集成测试」「跨重启恢复」= `crates/application/tests/{account,quiz,application}.rs` 与 `crates/storage/tests/{quiz,storage}.rs`，mock 工具链驱动判题分支，直接调用服务 / 存储层。
- 桌面冒烟 = `frontend/scripts/smoke.mjs`（`npm run smoke`），结论记入 `docs/phase-1-report.md` / `docs/phase-2-report.md`；`CLEARNER_SMOKE_EXE` 指向已安装的 exe 时同一脚本就是安装验收的自动化部分。
- 打包配置契约 = `apps/desktop/src-tauri/tests/packaging.rs`（overlay 的安装布局 / 固定运行时 / `currentUser` / 无签名键位、NSIS 语言文件只改一处），进 `cargo test --workspace`。

### 18.2 CI 矩阵

| 环境 | 首版执行内容 |
|---|---|
| Windows | Rust 测试、真实内置工具链判题、前端测试、`content-lint --profile coverage`、用户/测验集成、桌面构建和安装包冒烟 |
| Linux | `judge-core`、`quiz-core`、内容和平台无关存储测试；可加入 Linux 执行器原型测试 |
| 前端通用环境 | TypeScript 类型检查、Vitest、组件测试、Playwright + MockGateway E2E 和静态资源离线检查 |
| 发布前流水线（`release.yml`） | 额外执行 `content-lint --profile release`（绝对数量校验）与 `gen-notices --check`；只有这条流水线能产出安装包（artifact，不签名、不建 Release） |
| 发布前干净虚拟机 | SRS E01–E19，其中 E14～E16 分别覆盖内容完整性、测验评分/历史/幂等和同名用户隔离，E17～E19 覆盖结果区可用性、筛选浏览和性能实测；Linux 不在首版发布验收范围 |

Linux CI 的目的在于尽早发现平台无关层被 Windows API 污染，不等于提供 Linux 用户安装包。

**当前实现（`.github/workflows/ci.yml`，阶段 1c）**：`windows` job —— 前端 `typecheck` / `test` / `build` / `check:offline` → `cargo fmt --check` + clippy → 按 `packaging/toolchain.lock.json` 拉取 ucrt64 工具链 → `cargo test --workspace` → **稳定性 100 次混合提交（2(c)，`application --test stability -- --ignored`，真实 GCC）** → `judge-cli selftest` → `content-lint --profile coverage`（含 ⑨）→ `gen-notices --check`（2(a) 起比对 lock 一致性与缺许可证条目，2(b) 起同时比对许可全文）；`linux` job —— `cargo test -p judge-core -p quiz-core -p storage -p content -p content-lint`（无工具链，`*_with_toolchain` 用例打印跳过）→ 同集合 clippy → `content-lint --profile coverage --skip regression` → `cargo check --workspace --exclude clearner-desktop`；`e2e` job —— `npx playwright install --with-deps chromium` → `npm run test:e2e`（webServer 自起 `vite --mode e2e`，CI 不复用已有服务器，失败上传 `test-results/`）。桌面冒烟仍是手动；安装验收的手动部分也是手动。

**发布前流水线（`.github/workflows/release.yml`，阶段 2(b)，决策 D30）**：`v*` tag 或 `workflow_dispatch` 触发，`windows-latest` 单 job —— `npm ci` → `cargo fetch --locked` → `fetch-toolchain fetch/verify` → `content-lint --profile release` → `fetch-webview2 fetch/verify` → `gen-notices --check` → Vitest → `npm run desktop:bundle`（即 §16.1 的 `tauri build --config` 叠加打包 overlay）→ `check:offline` → 形状检查（恰好一个 `*-setup.exe`、`target/release` 下无 `.toolchain/cache`、ucrt64 文件数 = `files.json.fileCount`）→ 输出 SHA-256 旁车文件与 `build-info.txt`（ref / commit / rustc / tauri-cli 版本、安装包与安装后体积；超过 SRS NFR-PKG-005 复核阈值 500 MiB / 2 GiB 时 `::warning::` 告警但不失败）→ `upload-artifact`（14 天）。不签名（D26）、不建 GitHub Release、不向任何外部服务上传；`.toolchain/cache`、`.webview2/cache`、`%LOCALAPPDATA%\tauri`（NSIS 工具）三处按各自 lock 的哈希缓存，打包后删掉 `target/release` 下的资源副本再让 rust-cache 存缓存。它不替代 ci.yml 的测试；tag 前应先让 main 上的 CI 全绿。

### 18.3 必备测试夹具

至少提供：

- 正确程序；
- 缺少分号的 CE 程序；
- 只适配公开样例的 WA 程序；
- `while (1) {}` TLE 程序；
- `abort()` 或非零退出 RE 程序；
- 无限输出 OLE 程序；
- 创建子进程和孙进程后等待的清理测试程序；
- 编译超时及工具链异常终止夹具；
- 超过 64 KiB 的源码、stdout/stderr 混合输出达到 1 MiB 的边界夹具；
- 延迟旧 generation/revision 保存与模板恢复交错的存储夹具；
- 两个显示名称相同但 ID 不同的用户及跨用户旧会话请求；
- 覆盖三种题型、未作答、多选顺序变化、多选漏选/多选和通过边界的测验；
- 同一 `clientAttemptId` 顺序重试与并发提交、同键不同答案及评分后存储失败夹具；
- 缺失小单元练习、大单元综合练习、测验或关联 ID 的无效内容包；
- 同一篇教程挂两个小单元、锚点重复、ID 含大写或 Windows 保留名的无效内容包；
- CRLF、行尾空格、行首空格、**UTF-8 BOM** 和无效 UTF-8 输出夹具；
- 中文注释、中文字符串及中文路径夹具；
- 空指针解引用的崩溃夹具（验证 WER 对话框被抑制，2 秒内稳定判 RE）；
- 输出正好填满管道缓冲区的夹具（验证 Windows 管道并发不死锁）；
- 不退出也不输出的夹具（验证墙钟超时与取消能生效）；
- 依赖 `libgcc_s_seh-1.dll` 的动态链接夹具（验证 `-static-libgcc` 确实生效）；
- 第二实例启动夹具（验证焦点转交、自行退出、未初始化数据库）；
- 切换用户后触发旧保存队列的夹具（验证 `sessionId` 校验，不得写入新用户）。

---

## 19. 分阶段架构交付

### 阶段 0：架构和合规验证

- 建立 Rust workspace、Tauri 2、React 和 CodeMirror 最小骨架；
- 实现 `judge-core` 最小协议和 Windows 执行器样机；
- 验证 GCC 内置、WebView2 离线分发、C17、UTF-8 和中文路径；
- 验证 Job Objects、编译/运行超时、取消、输出上限、任务总墙钟和子进程清理；
- 建立 `packaging/toolchain-manifest.json`、`tools/fetch-toolchain` 和第三方许可清单；
- 在 Linux CI 编译测试平台无关核心；
- 关闭 SRS TBD-01、TBD-02、TBD-08，并评估内存限制。

**两组样机，各自独立验收**（对应 SRS 14.1 拆分）：

| 样机 | 内容 | 通过标准 |
|---|---|---|
| (a) 判题命令行样机 | 不含 Tauri/WebView 的纯 Rust CLI：读入源码 → 编译 → 跑用例 → 输出 `JudgeReport` JSON | CE/WA/TLE/RE/OLE 全部正确分类；`CreateProcessW` + Job Object 流程稳定；WER 对话框被抑制；取消与清理超时兜底生效；静态链接后学生 exe 可在任意目录运行 |
| (b) 桌面最小骨架 | Tauri 2 + React + CodeMirror 6 + 单实例插件 + SQLite 迁移 | 冷启动 ≤3 s（实测）；单实例生效；编辑器可编辑中文（IME 正常）；自动保存 → 原子替换 → 重启后内容一致；`tauri-driver` 冒烟能跑通 |

把两者分开是因为它们验证的风险完全不同：(a) 是 Windows 进程控制与工具链，(b) 是 WebView/前端/持久化。混在一个样机里，出问题时无法判断是哪一层。

### 阶段 1：六题学习与测验垂直切片

- 实现本地网关、应用服务和全局 Task Manager；
- 实现 1 个大单元、3 个小单元、6 道代表练习和 1 份单元测验；
- 实现 `tools/content-lint` **最小版**（`coverage` profile：Schema、ID 语法与唯一性、关联完整性、锚点唯一、分值自洽、UTF-8 无 BOM 检查）；`release` profile 的绝对数量校验留到阶段 2；
- 实现两个本地用户档案的创建、切换、当前用户恢复及数据隔离；
- 实现自动保存、公开运行、正式提交、取消和结果展示；
- 实现学习状态派生（LRN-010～LRN-014）与教程进度持久化；
- 实现 `quiz-core`、三种题型、提交后解析、追加成绩和最近/最佳/历史展示；
- 实现 SQLite 迁移、每用户设置、进度和最近摘要；
- 跑通核心异常夹具、同名用户隔离、测验幂等、Playwright + MockGateway E2E。

**内容制作从阶段 1 起就与开发并行**，不是「代码写完再填内容」：`content-lint` 的检查项只有在真实内容上跑过才知道是否可执行，而内容规模又直接决定启动性能（NFR-PERF-002/003）能否达标。

### 阶段 2：MVP 完整化

- 扩充完整内容，启用 `release` profile 强制校验绝对数量；
- 补齐学习路径、提示解析、成绩历史和当前用户数据管理；
- 完成题库与测验自动回归、日志轮转、安装自检和许可页面；
- 完成代码签名、Windows 离线安装包和稳定性测试；
- 在标准（非管理员）账户下实测安装与运行。

**交付状态（2026-12-30）**：2(a) 已完成——工具链三段自检（INS-003）、档案重命名 / 删除、Rust / npm / 工具链许可清单编译期内嵌、日志清扫；2(b) 已完成——Windows 离线安装包（NSIS `currentUser` + 固定版 WebView2，§16.1）、数据目录与安装目录分离（D23）、许可全文内嵌与按需查看（TBD-23 关闭）、`release.yml`。代码签名（TBD-19）仍开放：2(b) 不签名、预留配置；稳定性（≥100 次混合提交）与标准账户 / 干净 VM 实测留 2(c)。

### 阶段 3：发布加固

- 执行 E01–E19 和真实初学者试用，重点检查内容覆盖、测验历史、用户数据隔离与性能实测；
- 修复 WebView、CodeMirror、中文编码、进程、保存和用户切换问题；
- 冻结应用、协议、内容和工具链版本。

### 后续独立项目

- Linux 桌面适配；
- Web 版立项及隐私/安全重审；
- Axum API、服务端存储和隔离 Worker。

---

## 20. 风险与权衡

| 风险或权衡 | 影响 | 应对 |
|---|---|---|
| Tauri 使用系统 WebView | Windows WebView2 与 Linux WebKitGTK 表现有差异 | 首版锁定 Windows；编辑器、快捷键、字体纳入真实桌面测试 |
| WebView2 可能未安装 | 干净 Windows 无法启动或安装时联网 | 阶段 0 验证离线安装器/固定运行时，E01 阻断发布。注意 WebView2 的 bootstrapper 与 standalone 离线安装器**都只支持 per-machine 安装、需要提权**，因此「离线 + 免管理员 + 不联网」三者叠加时唯一可选的是 **Fixed Version 运行时**（体积 +100–250 MB）—— 这是权限/离线/体积的三角取舍，需在阶段 0 用真实安装包在标准账户下验证 |
| 未代码签名 | SmartScreen 警告、杀软误报率上升，直接污染阶段 3「首次安装」的观察结论 | 阶段 2 完成签名；安装包与卸载器都要签；把「签名后 SmartScreen 提示」纳入 E01 |
| 杀软首扫 | 干净 Windows 上 Defender 首次扫描 `gcc.exe`/`cc1.exe` 常达 5–30 s，同时击穿 NFR-PERF-003（≤5 s）与 COMPILE_TIMEOUT（10 s），用户首次体验就是「编译超时」 | 阶段 0 测冷/热两次并据此定 COMPILE_TIMEOUT 取值；安装后首次启动可考虑预热；文档明确这不是判题核心 bug |
| 学生程序崩溃对话框 | WER 弹窗挂住进程，2 s 的 TLE 变成「卡死」 | 进程创建阶段禁用 WER UI（见 10.4）；用空指针解引用夹具验证 |
| 第二实例导致状态分裂 | 双击图标两次即产生两个判题任务并行、两个 WebView 对同一 `.c` 文件做原子替换（revision 互相覆盖、丢失更新）、争抢 `current_user_id`。WAL 解决不了逻辑丢失更新 | `tauri-plugin-single-instance` 必须是第一个注册的插件；锁获取放在数据库打开与迁移之前；第二实例只做焦点转交后退出 |
| Windows 管道并发死锁 | Tokio 匿名管道在 Windows 上并非真异步，同时持有 stdout 独占读与 `wait()` 有已知死锁模式 | 阶段 0 spike；夹具「输出正好填满管道缓冲区」必测 |
| Rust 与 Web 前端两套语言 | 开发和调试成本高 | TypeScript/Rust 契约清晰，IPC 保持窄接口，不复制业务逻辑 |
| GCC 工具链体积与许可 | 安装包大，发布存在合规义务 | manifest、许可证审计、干净虚拟机验证，必要时调整工具链而非联网下载 |
| 工具链可重定位性 | 部分 MinGW 发行版把 `as`/`ld`/`cc1` 绝对路径写死，换目录即失效 | 阶段 0 验证；`packaging/toolchain-manifest.json` 记 `url + sha256 + 缓存路径`，配 `tools/fetch-toolchain` |
| GCC 诊断本地化 | 中文系统上诊断变中文（可能 GBK），`DiagnosticParser` 与「点击跳转行列」一起失效 | 固定 `LC_ALL=C` / `LANG=C`，manifest 排除 `share/locale/**` |
| 学生 exe 依赖 DLL | 动态链接的 exe 在临时目录中找不到 `libgcc_s_seh-1.dll`，一启动就失败，表现为无法解释的 RE | `-static-libgcc`（必要时 `-static`）；`objdump -p` 逐个验证 |
| `-std=c17` 的 `__STRICT_ANSI__` 副作用 | `%lld` / `%zu` / `%Lf` 等初学者高频格式符可能输出错误值 → 被判 WA 而非 CE，学生无从排查 | 阶段 0 逐一验证并决定是否追加 `__USE_MINGW_ANSI_STDIO` |
| Windows/Linux 进程语义不同 | 跨平台判题行为不一致 | 平台执行器隔离，共享核心 golden tests，限制能力明确报告 |
| 本地学生代码权限较高 | 可能访问用户文件和网络 | 明确非安全沙箱，不运行未知代码，不宣称防御恶意程序 |
| 过早抽象未来 Web | 首版复杂度增加 | 只保留 Gateway、DTO 和核心边界，不建设服务端 |
| SQLite 与未来 PostgreSQL 差异 | 直接共享 SQL 困难 | 首版集中 SQL 于 storage，只承诺领域数据可迁移，不承诺 SQL 复用 |
| Markdown XSS | 恶意内容可能调用受控命令 | 禁止原始 HTML、严格 CSP、最小 Tauri 权限、内容构建审核 |
| 自动保存竞态 | 旧内容覆盖新内容或模板，甚至写入另一用户 | 前后端按用户和题目串行、持久化 generation/revision、**UserContext 在入队时冻结**、会话失效、重置提升 generation |
| IME 组合态被自动保存 | 800 ms 去抖把半成品拼音写入磁盘 | 组合态期间不触发自动保存，组合结束后重新计时 |
| 本地档案被误认为安全账号 | 用户误以为同名档案或成绩受密码保护 | 明确无密码和非认证边界；未来 Web 使用独立认证授权模型 |
| 测验答案与历史在本地暴露或被修改 | 无法用于高可信考试 | 作答前 DTO 隔离答案，但明确本地数据非保密、不防作弊；成绩只提供追加式应用写入路径 |
| 内容生产被低估 | `content-lint` 是隐形大交付物，内容规模又直接决定启动性能 | 阶段 1 交付 `content-lint` 最小版，内容制作从阶段 1 起与开发并行 |

---

## 21. 需求追踪

| SRS 需求 | 架构实现位置 |
|---|---|
| INS-001～INS-007 | Tauri 打包、ToolchainResolver 三段自检（11.4）、`tauri-plugin-single-instance`（ADR-014、9.2 规则 14）、WebView2 离线方案、许可资源 |
| LRN-001～LRN-009 | Unit/Lesson 内容模型、覆盖校验、Content Repository、LearningGateway、当前用户 SQLite 教程进度 |
| LRN-010～LRN-014 | **学习状态派生规则（9.1）**：已读置位事件、显式锚点、小单元/大单元完成判定、推荐下一项算法；`tutorial_progress` 表、`update_tutorial_progress` 命令 |
| PRB-001～PRB-007 | 练习类型、题目 DTO、公开/隐藏数据隔离、提示与答案命令（`get_solution`）、`list_problems` 的 unitId + lessonId 双筛选 |
| EDT-001～EDT-006 | CodeMirror 6、前端保存队列、每用户 UTF-8 文件、离开页面前刷新队列（7.3 规则 10）、IME 组合态不自动保存（规则 11）、2 MiB 上限（规则 12） |
| SAV-001～SAV-008 | UserContext（入队时冻结，7.3）、CodeGateway、按用户和题目串行、持久化 generation/revision、原子保存、固定写入顺序与崩溃恢复规则（12.3） |
| JDG-001～JDG-016 | Application Services、绑定 userId/sessionId 的 Task Manager、judge-core、Windows Executor、`Cancelling` 超时兜底（9.2 规则 12）、任务总墙钟 60 s（规则 13）、源码取请求文本（8.2） |
| RST-001～RST-009 | JudgeReport、CaseFinished、按用户归属的报告查询、诊断解析和 React 结果组件 |
| DAT-001～DAT-008 | 每用户 storage、`sqlx::migrate!`、普通代码文件、成绩历史、`clear_progress` 保留 generation（12.3 第 7 条） |
| QUIZ-001～QUIZ-011 | 内容覆盖校验、QuizGateway、Quiz Service、quiz-core、quiz_attempts 唯一约束、成绩历史、同版本最佳成绩（9.3）、草稿持久化（`quiz_drafts` 表） |
| USR-001～USR-008 | User Service、UserGateway、UserContext 生命周期、每用户命名空间、本地隐私与非认证声明、删除档案的两条约束（非当前用户 + 至少保留一个） |
| 判题协议第 7 章（含 7.9 错误码） | JudgeService、OutputNormalizer、ResourceLimits、ProcessExecutor、两级优先级（10.6）、`OperationError` DTO（8.5） |
| NFR-PORT-001～006 | 核心/执行器拆分、Gateway、版本化 DTO、Linux CI |
| NFR-PERF / REL / USA / MNT / CMP | 第 13、15、18 章的可靠性、性能、日志、前端可访问性及分层测试 |
| NFR-PKG-001～009 | Windows 离线包、WebView2 方案、工具链 manifest、最小 Capabilities、代码签名 |
| 安全与异常第 12 章、隐私第 9.4 节 | CSP、Markdown 限制、窄 IPC、本地日志、用户非认证和非沙箱声明 |

---

## 22. 待验证事项与变更记录

### 22.1 待验证事项

**SRS 第 15 章 TBD 表是待验证事项的唯一登记处。** 本章不重复罗列，只列出架构侧需要特别关注的项；完整清单、验证方法与最迟关闭阶段见 SRS 第 15 章。

| 本文章节 | 关注点 | 对应 SRS TBD |
|---|---|---|
| 11.4、10.3 | Windows GCC 具体发行版、文件清单与再分发许可 | TBD-01 |
| 10.3 | 编译器最终参数、`-static-libgcc`、`__STRICT_ANSI__` 副作用与格式占位符、执行字符集 | TBD-02 |
| 11.2 | Windows 可靠内存限制能力 | TBD-03 |
| 16.1 | 安装包及安装后体积目标（WebView2 Fixed Version 使其显著增大）；阶段 2(b) 已关闭：基线 342 / 1122 MiB，复核阈值 宜 ≤ 500 MiB / ≤ 2 GiB，`release.yml` 超阈值告警不失败（SRS NFR-PKG-005） | TBD-04 |
| 16.1 | WebView2 分发方案的约束推导（权限/离线/体积三角取舍）与安装器类型、`installMode`（阶段 2(b) 已关闭：NSIS + `currentUser` + 固定运行时） | TBD-08 |
| 11.3、16.2 | Linux 发行版、WebKitGTK、工具链/sysroot 和 cgroups 方案 | TBD-09 |
| 17 | Web 版是否立项及其账号、隐私和隔离要求 | TBD-10 |
| 10.3 | 学生 exe 的运行库 DLL 依赖 | TBD-11 |
| 11.4、12.1 | 工具链可重定位性与非 ASCII 路径 | TBD-01、TBD-12 |
| 11.2 | 子进程创建方式（`CreateProcessW` + `CREATE_SUSPENDED` + Job Object） | TBD-13 |
| 11.2、10.4 | WER 崩溃对话框抑制与 `CREATE_NO_WINDOW` | TBD-14 |
| 10.4 | Windows 管道并发模型 | TBD-15 |
| 10.3、16.1 | 杀软首扫对编译耗时的影响 | TBD-16 |
| 10.3 | GCC 诊断本地化 | TBD-17 |
| 6、19 | 工具链二进制获取方式与 GPL 对应源码包存放 | TBD-18 |
| 16.1 | 代码签名（阶段 2(b) 暂不签名、预留配置；仍开放） | TBD-19 |
| 15.2 | 冷启动与首屏体积实测（测量点见 15.2） | TBD-20 |
| 7.1、7.3 | CodeMirror 在目标 WebView2 中的中文输入、IME 组合态自动保存、快捷键和性能 | TBD-21 |
| 9.2 | Tauri 关闭事件与自动保存队列的可靠协作 | TBD-22 |
| 16.1 | 第三方许可全文（Rust / npm 各许可证完整文本的收集、随包方式与体积）；阶段 2(b) 已关闭：`license-texts.json` 编译期内嵌 | TBD-23 |

### 22.2 文档变更记录

| 版本 | 日期 | 变更说明 |
|---|---|---|
| V1.0 草案 | 2026-12-25 | 建立 Tauri 2 + React + Rust 系统架构，定义 Windows MVP、Linux 执行器扩展点、未来 Web 复用路径、数据内容模型、安全边界和测试部署方案。 |
| V1.1 草案 | 2026-12-25 | 增加无密码本地用户、用户会话和每用户数据命名空间；建立 Unit/Lesson 内容及覆盖校验；增加 Quiz Service、quiz-core、幂等评分和追加式成绩历史；同步测试、交付阶段及 SRS V1.2 需求追踪。 |
| V1.2 草案 | 2026-12-25 | **评审修订**（对应 SRS V1.3）：统一判题源码来源为请求文本（8.2）；新增 `OperationError` 错误契约与 8.5 节；补齐网关与命令表双向对应（`get_boot_context`、`update_tutorial_progress`、`get_solution`、`list_problems` 双筛选）；新增学习状态派生规则（9.1）；`Cancelling` 超时兜底、关闭流程、启动期清扫与任务总墙钟（9.2）；固定写入顺序与崩溃恢复规则（12.3）；`coverage` / `release` 双 profile 与 ID 语法（13.2）；两级结果优先级与 BOM 剥离（10.5、10.6）；`CreateProcessW` 与 WER 抑制（11.2）；三段式工具链自检（11.4）；E2E 三层化（18.1）；阶段 0 拆为两组样机并加入内容工具（19）；新增 ADR-014～ADR-018；单实例约束贯穿全文。 |
| V1.3 草案 | 2026-12-29 | **阶段 1(c) 实现对齐**：6 代码结构改为实际目录（`schemas/*.json`、`frontend/e2e/`、`packaging/toolchain.lock.json`）；7.4 / 8.1 补 `save_quiz_draft`、`list_users`、`get_third_party_notices` 与 `switch_user` / `clear_progress` 返回完整 `BootContext`；9.3 写入实现——`SessionRing` 会话轮换、应用级 `coordination` 读写锁与固定锁顺序、`quiz_drafts` 持久化草稿（提交事务消费）、`INSERT OR IGNORE` 幂等实现、成绩语义（passed 任一版本 / lastScore 最新 / bestScore 仅当前版本）；12.2 补 `quiz_attempts` / `quiz_drafts` 表与 `clear_progress` 事务语义（唯一删除 `quiz_attempts` 的地方）；18.1 / 18.2 写入 Playwright + MockGateway、Vitest、CI 三 job 的实现落点，桌面冒烟改为「手动、不进 CI」；实测见 `docs/phase-1-report.md` §12。 |
| V1.4 草案 | 2026-12-31 | **阶段 2(a) + 2(b) 实现对齐**（对应 SRS V1.5 / V1.6）：12.1 数据目录改为 `com.clearner.desktop`（= `identifier` = NSIS `${BUNDLEID}`，D23）并与安装目录分离；16.1 写入安装布局与实现落点（打包 overlay、`resources` 五条映射、固定版 WebView2 `.webview2/EBWebView`、NSIS `currentUser` 单语言、自定义语言文件只改 `deleteAppData`）、许可清单扩为四组并新增 `license-texts.json` 许可全文（TBD-08 / TBD-23 关闭，TBD-19 记「暂不签名」）；7.4 / 8.1 补 `getLicenseText` / `get_license_text` 并把 `get_third_party_notices` 改为四组；18.1 冒烟与安装验收范围、`tests/packaging.rs`；18.2 新增 `release.yml` 发布前流水线（含 NFR-PKG-005 体积复核阈值告警）；19 阶段 2 交付状态；22.1 TBD 状态（TBD-04 以「基线 + 复核阈值」关闭）；12.1 临时目录补 TBD-12 的前提（编译期 TEMP 依赖系统 ANSI 代码页，2(b) 在 CI 复现）。实测见 `docs/phase-2-report.md` §10。 |
