# 夹具矩阵（`tests/fixtures`）

每个子目录是一个夹具：学生源码（默认 `main.c`）+ `fixture.json`（用例与期望结论）。
`judge-cli selftest` 与 `cargo test -p judge-cli --test matrix` 都会对全部夹具跑一遍
真实工具链下的端到端判题并核对期望；不符即失败。

## 目录结构

```text
tests/fixtures/<name>/
├─ main.c          # 学生提交的源码（可用 sourceFile 改名）
└─ fixture.json    # name 必须等于目录名
```

## `fixture.json`

```jsonc
{
  "name": "wa_hardcoded_public",            // = 目录名
  "description": "写死公开用例的答案……",      // 表格 / 报告里的说明
  "mode": "SUBMIT",                          // RUN | SUBMIT（默认 SUBMIT）
  "sourceFile": "main.c",                    // 可省
  "flags": ["-std=c17", "-O0"],              // 可省；非空时整体替换默认编译参数
  "limits": { "compileTimeoutMs": 3000 },    // 可省；只写的字段覆盖 ResourceLimits 默认值
  "memoryLimit": true,                       // 可省；true 时矩阵再补一组「关闭内存上限」的对照
  "cases": [
    { "number": 1, "isPublic": true,          // isPublic 默认 true
      "input": "1 2\n",                       // 喂给 stdin；可含 {{pidFile}}
      "expectedStdout": "3\n",                // 期望输出（比较前按 SRS 7.5 规范化）
      "expectedRepeat": { "text": "x", "count": 65536 } }  // 可省：text×count 拼在 expectedStdout 前
  ],
  "expect": { /* 见下 */ },
  "expectWithoutMemoryLimit": { /* 同 expect；仅 memoryLimit 为 true 时有意义 */ }
}
```

### `expect` 字段（全部可选，只写出的项会核对）

| 字段 | 含义 |
|---|---|
| `status` | 任务级状态（SRS 7.6：`AC` `PUBLIC_PASSED` `WA` `TLE` `RE` `OLE` `MLE` `CE` `COMPILE_TIMEOUT` `CANCELLED` `SYSTEM_ERROR`） |
| `caseStatuses` | 用例级状态列表，顺序与数量都要一致（`PASSED` `WA` `TLE` `RE` `OLE` `MLE` `SKIPPED`） |
| `failedCaseNumber` | `failedCaseNumber` 字段 |
| `limitEventAtMs` | `{ "min", "max"}` 闭区间；`durationMs` 同 |
| `durationMs` | 夹具整体墙钟（含清理）的区间 |
| `exitCode` | 第一个未通过用例的退出码（NTSTATUS 以负数 `i32` 写，如 `-1073741819` = `0xC0000005`） |
| `limitChannel` | OLE 的触发通道：`stdout` / `stderr` |
| `hintContains` | 第一个未通过用例的提示文案包含该子串 |
| `caseStdout` | 第一个未通过用例的展示用 stdout（`\r\n` 已按 `\n` 比较） |
| `diagnosticsMin` / `diagnosticContains` / `diagnosticLine` | 编译诊断条数下限；某条诊断含该原文；那条诊断的行号 |
| `compileExitCode` / `compileWarningsMin` | 编译器退出码；警告条数下限 |
| `operationError` | 期望在进入判题前返回该操作错误码（此时没有 `JudgeReport`，如 `SOURCE_JUDGE_LIMIT`） |
| `pidsFromStdin` / `pidsMin` | 输入里的 `{{pidFile}}` 替换为测试控制的路径；判题后文件里列出的 PID 必须全部不存在 |
| `stdoutOriginalBytesMin` / `stderrOriginalBytesMin` | 原始输出字节数下限（证明确实输出了那么多才被截断） |

### 每个夹具都会做的通用检查

- `caseResults` 数量 = 选中的用例数；隐藏用例的报告中不含输入 / 期望 / 实际输出（SRS 7.6）；
- 任务目录在报告返回前已删除（统一清理路径，架构 §11.2）；
- 非 `SYSTEM_ERROR` 不得带 `systemErrorCode`，`SYSTEM_ERROR` 必带；意外的 `SYSTEM_ERROR` 一律算不符；
- `protocolVersion` 与 `judge_core::PROTOCOL_VERSION` 一致。

## 夹具一览

| 夹具 | 场景 | 期望 |
|---|---|---|
| `pass_sum` | 标准答案，3 个用例 | AC |
| `wa_hardcoded_public` | 写死公开用例的答案 | WA（用例 2，隐藏用例提示） |
| `wa_prompt_text` | 多余提示语 | WA（首个差异第 1 行） |
| `tle_loop` | 死循环 | TLE @≈2000 ms |
| `silent_hang` | 读完 stdin 后不输出也不退出 | TLE |
| `re_abort` | `abort()` | RE，退出码 `0xC0000409`，stdout 为空（缓冲区未刷新） |
| `re_null_deref` | 解引用空指针 | RE `0xC0000005`，崩溃前输出保留，WER 无弹窗 |
| `re_divide_by_zero` | 整数除零 | RE `0xC0000094` |
| `re_stack_overflow` | 无限递归 | RE `0xC00000FD`，带编译警告 |
| `exit_nonzero_matching_output` | 输出正确但返回 1 | RE（退出码优先） |
| `ce_missing_semicolon` | 漏分号 | CE，诊断指向第 7 行 |
| `ce_undeclared` | 函数名拼错 | CE，`implicit declaration of function 'print'` 第 6 行 |
| `ce_link_error` | 声明了未定义的函数 | CE，保留链接器 `undefined reference` 原文 |
| `compile_timeout` | 编译耗时 > 3 s（夹具覆盖 `compileTimeoutMs`） | COMPILE_TIMEOUT |
| `ole_stdout` / `ole_stderr` | stdout 2 MiB / stdout+stderr 各 600 KiB | OLE，通道分别为 stdout / stderr |
| `pipe_fill` | 先输出 64 KiB 填满管道再等 stdin EOF | AC（三路 I/O 并发不死锁，TBD-15） |
| `spawn_children` | 子 + 孙进程空转 | TLE，之后 PID 文件里的进程全部不存在 |
| `utf8_chinese` | 中文注释与输出 | AC |
| `fmt_specifiers` | `%lld %zu %Lf …` | AC（TBD-02 冻结参数的证据） |
| `dynamic_libgcc` | `-shared-libgcc` 强制依赖工具链 DLL | RE `0xC0000135`，无硬错误弹窗（TBD-11/14） |
| `memory_limit_touch` | 持续触碰内存超过 64 MiB | MLE @≤1900 ms；关闭内存上限 → TLE（TBD-03） |
| `memory_limit_huge_alloc` | 单次 `malloc` 100 MiB 后以 0 退出 | MLE（峰值只有 ~1 MiB）；关闭内存上限 → AC |
| `large_source_64k` | 源码 66 KiB | 操作错误 `SOURCE_JUDGE_LIMIT`（无报告） |

## 运行

```powershell
cargo run -p judge-cli -- selftest                       # 表格；退出码 3 表示有夹具不符
cargo run -p judge-cli -- selftest --filter memory_ --json   # 只跑匹配前缀的夹具，输出完整 JudgeReport
cargo test -p judge-cli --test matrix                    # 同一矩阵，作为 cargo test 的一部分（CI）
```

没有工具链（`.toolchain/ucrt64` 不存在且未设 `CLEARNER_TOOLCHAIN_DIR`）时 `matrix` 测试跳过；
`selftest` 则直接报操作错误。

## 内容包夹具（`content/valid-minimal`）

阶段 1 起另有一类夹具：**最小合法内容包**，供 `crates/content` 与 `tools/content-lint` 的测试共用。
它不是判题夹具，没有 `fixture.json`；结构约定见 `schemas/` 与架构 §13.1。

```text
tests/fixtures/content/valid-minimal/
├─ manifest.json                     contentVersion = test.1，1 个大单元 u1
├─ units/u1/unit.json                lessons = [l1]，comprehensiveProblems = [p2]，quizId = q1
├─ lessons/l1/lesson.json            tutorialId = t1，problems = [p1]
├─ tutorials/t1/{meta.json,index.md} 4 个锚点；3 个 ```c runnable 示例（有/无 input、有/无 expected）+ 1 个普通 ```c 块
├─ problems/p1/                       LESSON 练习「两数之和」：题面 1 组样例、模板含 TODO、公开 1 / 隐藏 5
├─ problems/p2/                       UNIT_COMPREHENSIVE「及格与否」：lessonId = null，题面 2 组样例、公开 2 / 隐藏 5
└─ quizzes/q1/quiz.json               10 题 × 10 分 = 100，通过 60；单选 / 多选 / 判断混合
```

用法约定：

- **非法内容包不单独入库。** 需要一个「坏包」时，把 `valid-minimal` 复制到临时目录后只改一处
  （`crates/content/tests/content.rs` 的 `copy_fixture()`、`tools/content-lint/tests/lint.rs` 的 `copy_fixture()`），
  期望紧跟变形方式写在一起。新增坏包场景时沿用这个模式，不要复制整棵目录改名。
- `valid-minimal` 里的每个 JSON 都必须通过 `schemas/` 对应 Schema（`content-lint` 测试的正向断言）。
- 仓库根目录的 `content/`（真实内容包）另由 `loads_repository_content_pack`、`repository_content_passes_*` 直接加载：
  内容改动后这些测试与 `content-lint` 必须一起过。

## Schema 反向夹具（`schema-negative/`）

`content-lint` 的 ① 用 `schemas/*.json` 校验内容包；`schema-negative/` 里放的是**必须被拒绝**的文档。
目录约定与命名规则见 `schema-negative/README.md`。

## 双解析器夹具（`markdown-headings/`）

教程标题锚点有两套独立实现：Rust `content::parse_headings`（加载期校验、目录、阅读位置）与前端
`remarkExplicitAnchors` 插件（渲染出 `<hN id>`）。它们必须对同一份 Markdown 得到同一组 `(level, text, anchor)`，
否则前端渲染的 `id` 与后端记录的锚点对不上。两边各读一次这里的文件，不改内容就不要动它们：

```text
tests/fixtures/markdown-headings/
├─ anchors.md         覆盖约定的全部边界（见文内说明）：有/无锚点、非法 ID、非行尾、围栏内 `#`、缩进、Tab、行尾空格、`{#a} {#b}` 取最后一个、未闭合围栏
├─ expected.json      anchors.md 的解析结果 [{ level, text, anchor }]，text 为去掉 `{#id}` 的原始 Markdown 文字
└─ repo-anchors.json  24 篇真实教程的锚点快照 { <tutorialId>: [anchor…] }（按 tutorialId 排序）
```

- Rust：`crates/content/tests/content.rs` 的 `parse_headings_matches_the_shared_fixture` 与
  `repository_tutorial_anchors_match_the_snapshot`。
- 前端：`frontend/src/lib/remarkExplicitAnchors.test.ts` 用同一个 `anchors.md` 过 remark 并渲染，比对
  `expected.json` 与 `repo-anchors.json`。
- 教程标题改动后快照会过期：`CLEARNER_UPDATE_SNAPSHOTS=1 cargo test -p content --test content` 重新生成，
  再不带环境变量跑一次，并让前端测试也过。
- 已知、被约定排除的差异（内容里不要写）：Setext 下划线标题（Rust 不识别）、闭合井号 `## x ##`
  （remark 剥掉、Rust 当文字）、`~~~` 波浪线围栏（Rust 只认反引号围栏）、≥ 4 空格缩进的 `#` 行
  （remark 视为缩进代码、Rust 仍当标题）。

## 工具链清单夹具（`toolchain-files/minimal/`）

`.toolchain/files.json`（`fetch-toolchain fetch` 产出、`verify` 读取）与应用侧安装自检（`crates/application/src/toolchain.rs`，
SRS INS-003）有两份同形结构：`tools/fetch-toolchain/src/files.rs` 与 application 各自解析同一个文件、各自复算指纹。
改字段 / 路径分隔符 / 指纹算法（按 key 字节序拼接 `"{path}\0{sha256}\n"` 再 SHA-256）要同步两处，并让两侧测试都过：

```text
tests/fixtures/toolchain-files/minimal/
├─ files.json        schema 1：profile "fixture"、root "ucrt64"、4 个文件 / 62 字节，指纹固定为 bb30c934…（两侧测试里钉死）
└─ ucrt64/           四个公开 SHA-256 向量文件：bin/gcc.exe = "abc"、bin/cc1.exe = NIST 56 字节向量、
                     lib/gcc/x86_64-w64-mingw32/15.2.0/cc1.exe = "abc"（不在 bin/ 下，覆盖按文件名挑关键文件的规则）、lib/libc.a = 空
```

- `fetch-toolchain`：`files::tests`（重建清单与夹具逐项相同、指纹钉死、`verify` 四类不符、坏清单被拒）。
- application：`crates/application/src/toolchain.rs` 单元测试 + `tests/toolchain.rs` 集成测试把夹具复制到临时目录再变形。
- 三个「exe / a」只是字节向量，不是可执行文件；不要用真实工具链二进制替换它们。

## 许可清单夹具（`notices/`）

`tools/gen-notices` 的测试输入（SRS INS-006）：四份精简的 lock 快照 + 一份覆盖样例 + 一棵许可全文目录树，JSON 字段名与真实来源一致：

```text
tests/fixtures/notices/
├─ cargo-metadata.json     cargo metadata 的 packages 片段（snake_case）：workspace 成员（source null，应跳过）、
│                          serde（去重）、windows-sys（license null 但有 license_file）、git 来源的包 some-git-dep、
│                          crc-catalog（LICENSES/ 目录多文件拼接）；不含 manifest_path，由测试注入绝对路径
├─ package-lock.json       npm lock v3 片段：根 ""（跳过）、link: 依赖（跳过）、别名包 `string-width-cjs`（记真实名字
│                          string-width）、无 version / resolved 的 peer 条目（跳过）、@scope/pkg、无许可文件的 @scope/no-license
├─ toolchain.lock.json     与 packaging/toolchain.lock.json 同形的两个 MSYS2 包（license 原样保留）
├─ webview2.lock.json      与 packaging/webview2.lock.json 同形：一条 WebView2 固定版运行时，licenseFile 指向夹具内的
│                          webview2-license.txt（真实 lock 指向 packaging/webview2-license.txt）
├─ webview2-license.txt    几行占位条款（首行标明「夹具」），不是微软许可全文
├─ license-overrides.json  补缺示例：一条带 reason 的覆盖；指向不存在条目的过期覆盖由测试在代码里构造（必须报错）
└─ license-tree/           许可全文目录树（texts.rs 的输入；包目录 = registry/<name>-<version>/、node_modules/<lock 键去掉 node_modules/>）：
   ├─ ucrt64/share/licenses/{gcc/{COPYING.RUNTIME,COPYING3},zlib/LICENSE}     工具链组按包短名取目录；清单里的 tzdata 无目录 → no-license-dir
   ├─ registry/serde-1.0.219/LICENSE-APACHE 与 registry/windows-sys-0.59.0/LICENSE-APACHE  内容相同 → 同一 textId
   ├─ registry/crc-catalog-2.5.0/LICENSES/{Apache-2.0.txt,MIT.txt}            目录条目递归收集、按路径排序拼接
   ├─ registry/some-git-dep-0.1.0/LICENSE                                     字节 \xff\xfe\x00\x00bad → not-utf8（不做 lossy）
   └─ node_modules/{antd,string-width-cjs,string-width,@scope/pkg}/LICENSE   npm 组；@scope/no-license/ 只有 package.json、无许可文件 → no-license-file
                                                                                     （git 不跟踪空目录，所以放一个 package.json 钉住它）
```

- `cargo metadata` 的字段是 `license_file`（snake_case），真实输出与夹具都不要套 camelCase；夹具里故意不写 `manifest_path`，测试按 `<fixture>/license-tree/registry/<name>-<version>/Cargo.toml` 注入绝对路径（相对路径会相对测试 CWD 解析）。
- `license-tree/node_modules/` 必须入库：`.gitignore` 对 `node_modules` 的忽略已锚定为 `/frontend/node_modules/`，不要改回无锚点的 `node_modules/`——否则夹具在本机磁盘上存在、CI 的 checkout 里缺失，`texts_collect_covers_npm_and_webview2_and_dedupes` / `texts_render_is_deterministic_and_round_trips` 只在 CI 上失败（run 52891970826）。
- `tests/fixtures/notices/` 只给测试；入库的 `packaging/third-party-notices.json` 与 `packaging/license-texts.json` 由 `cargo run -p gen-notices` 对真实 lock / `.toolchain/ucrt64` / `frontend/node_modules` 生成，CI 用 `--check` 逐字节比对两份。
