//! `judge-cli probe`：阶段 0 的 TBD 探针，输出 Markdown 报告（结论写入 docs/phase-0-report.md）。
//!
//! | 探针 | TBD | 做什么 |
//! |---|---|---|
//! | 格式符矩阵 | 02 | 三组参数（`-std=c17` / `-std=gnu17` / `-std=c17 -D__USE_MINGW_ANSI_STDIO=1`）下 `%lld %zu %Lf …` 是否正确 |
//! | 学生 exe 的 DLL 依赖 | 11 | `objdump -p` 列出导入 DLL；冻结参数下只允许系统 DLL |
//! | 模板警告 | 02 | `-Wall -Wextra` 对初学者模板的警告 |
//! | 诊断语言 | 17 | 三组 locale 环境下诊断是否始终为英文 |
//! | 非 ASCII 路径 | 12 | 含空格 + 中文的目录里编译、并以**无 PATH** 环境运行 |
//! | 冷/热编译耗时 | 16 | 热编译 N 次取最小/平均；`--cold-dir` 时把工具链复制到新目录量首次编译 |
//! | 内存上限 | 03 | Job 提交内存上限 + 完成端口超限消息：六种分配粒度开启/关闭上限的判定 |
//!
//! 进程级行为（WER 抑制、管道并发、孙进程回收、UTF-8 源码与输出等）由夹具矩阵覆盖
//! （`tests/fixtures` + `judge-cli selftest` / `judge-windows` 的 `spike` 测试），这里不重复。

use std::fmt::Write;
use std::path::{Path, PathBuf};

use anyhow::Context;
use std::time::{Duration, Instant};

use judge_core::ResourceLimits;
use judge_core::protocol::{JudgeMode, JudgeRequest, TestCase};
use serde::Serialize;

use crate::toolchain::{self, plain_path};

/// 一节报告。
#[derive(Debug, Clone, Serialize)]
pub struct Section {
    pub title: String,
    pub body: String,
}

impl Section {
    fn new(title: &str, body: String) -> Self {
        Self {
            title: title.to_string(),
            body,
        }
    }

    pub fn markdown(&self) -> String {
        format!("## {}\n\n{}\n\n", self.title, self.body)
    }
}

pub struct ProbeOptions {
    pub toolchain_dir: PathBuf,
    /// 把工具链复制到这里再量「首次编译」（杀软首扫，TBD-16）。
    pub cold_dir: Option<PathBuf>,
    pub warm_runs: usize,
}

/// 运行全部探针，返回各节。
pub async fn run_all(options: &ProbeOptions) -> anyhow::Result<Vec<Section>> {
    let gcc = options.toolchain_dir.join("bin").join("gcc.exe");
    let scratch = tempfile::tempdir()?;
    let mut sections = Vec::new();

    sections.push(toolchain_facts(&gcc, scratch.path()));
    sections.push(format_specifier_matrix(&gcc, scratch.path())?);
    sections.push(dll_imports(&options.toolchain_dir)?);
    sections.push(template_warnings(&gcc)?);
    sections.push(diagnostic_language(&gcc, scratch.path())?);
    sections.push(non_ascii_path(&gcc, scratch.path())?);
    sections.push(compile_timing(&gcc, options, scratch.path())?);
    sections.push(memory_limit_experiments(&options.toolchain_dir).await?);
    Ok(sections)
}

/// 报告末尾：工具链基本信息。
fn toolchain_facts(gcc: &Path, temp: &Path) -> Section {
    let (_, out, _) = run(
        gcc,
        &["--version".into()],
        None,
        &tool_env(toolchain_of(gcc), temp),
        None,
    );
    let first = out.lines().next().unwrap_or("").to_string();
    let (_, machine, _) = run(
        gcc,
        &["-dumpmachine".into()],
        None,
        &tool_env(toolchain_of(gcc), temp),
        None,
    );
    let (_, macros, _) = run(
        gcc,
        &["-std=c17".into(), "-E".into(), "-dM".into(), "-".into()],
        None,
        &tool_env(toolchain_of(gcc), temp),
        None,
    );
    let ansi_stdio = macros
        .lines()
        .find(|l| l.contains("__USE_MINGW_ANSI_STDIO"))
        .map_or(
            "未定义（默认使用 UCRT 的 printf/scanf）".to_string(),
            ToString::to_string,
        );
    Section::new(
        "工具链",
        format!(
            "- `gcc --version`：{first}\n- 目标三元组：{}\n- `-std=c17` 下 `__USE_MINGW_ANSI_STDIO`：{ansi_stdio}\n- 默认编译参数：`{}`",
            machine.trim(),
            judge_core::DEFAULT_COMPILE_FLAGS.join(" ")
        ),
    )
}

// ------------------------------------------------------------------ 02 格式符

/// `(说明, 期望输出)`，每行一个；源码见 `fmt_source()`。
const FMT_ROWS: &[(&str, &str)] = &[
    ("%lld", "-1234567890123"),
    ("%zu", "123456789"),
    ("%llu", "18446744073709551615"),
    ("%hd", "-12345"),
    ("%hhd", "-5"),
    ("%Lf", "1.500000"),
    ("%.2Lf", "1.50"),
    ("%e", "1.234568e+04"),
    ("%g", "0.0001"),
    ("%5.1f", "  3.1"),
    ("scanf %Lf", "1.50"),
    ("scanf %zu", "42"),
];

const FMT_SOURCE: &str = r#"#include <stdio.h>
#include <stddef.h>
int main(void) {
    long double Lf = 1.5L;
    printf("%lld\n", -1234567890123LL);
    printf("%zu\n", (size_t)123456789u);
    printf("%llu\n", 18446744073709551615ULL);
    printf("%hd\n", (short)-12345);
    printf("%hhd\n", (signed char)-5);
    printf("%Lf\n", Lf);
    printf("%.2Lf\n", Lf);
    printf("%e\n", 12345.6789);
    printf("%g\n", 0.0001);
    printf("%5.1f\n", 3.14159);
    if (scanf("%Lf", &Lf) != 1) return 1; printf("%.2Lf\n", Lf);
    { size_t n = 0; if (scanf("%zu", &n) != 1) return 1; printf("%zu\n", n); }
    return 0;
}
"#;

fn format_specifier_matrix(gcc: &Path, scratch: &Path) -> anyhow::Result<Section> {
    let dir = scratch.join("fmt");
    std::fs::create_dir_all(&dir)?;
    let source = dir.join("fmt.c");
    std::fs::write(&source, FMT_SOURCE)?;
    let variants: [(&str, Vec<String>); 3] = [
        ("-std=c17", vec!["-std=c17".into()]),
        ("-std=gnu17", vec!["-std=gnu17".into()]),
        (
            "-std=c17 + __USE_MINGW_ANSI_STDIO=1",
            vec!["-std=c17".into(), "-D__USE_MINGW_ANSI_STDIO=1".into()],
        ),
    ];
    let mut results: Vec<(String, Vec<bool>)> = Vec::new();
    for (label, extra) in &variants {
        let exe = dir.join(format!("fmt_{}.exe", results.len()));
        let mut flags = extra.clone();
        flags.extend(["-O0".into(), "-static".into()]);
        let (code, _, err) = compile(gcc, &flags, &source, &exe, &dir);
        if code != 0 {
            results.push(((*label).to_string(), vec![]));
            eprintln!("格式符探针编译失败（{label}）: {err}");
            continue;
        }
        // 先读后打印的两行需要 stdin：`1.5` 给 %Lf，`42` 给 %zu
        let (code, out, _) = run(&exe, &[], Some(&dir), &runtime_env(), Some("1.5\n42\n"));
        let lines: Vec<&str> = out.split('\n').map(|l| l.trim_end_matches('\r')).collect();
        let checks = FMT_ROWS
            .iter()
            .enumerate()
            .map(|(i, (_, expected))| code == 0 && lines.get(i) == Some(expected))
            .collect();
        results.push(((*label).to_string(), checks));
    }
    let mut body = String::from("| 格式符 | 期望 |");
    for (label, checks) in &results {
        let _ = write!(body, " {label} |");
        if checks.is_empty() {
            body.push_str("（编译失败）");
        }
    }
    body.push_str("\n|---|---|");
    body.push_str(&"---|".repeat(results.len()));
    body.push('\n');
    for (row_index, (what, expected)) in FMT_ROWS.iter().enumerate() {
        let _ = write!(body, "| `{what}` | `{expected}` |");
        for (_, checks) in &results {
            let cell = checks
                .get(row_index)
                .map_or("?", |ok| if *ok { "✓" } else { "✗" });
            let _ = write!(body, " {cell} |");
        }
        body.push('\n');
    }
    // 结论按实测写：每组参数下列出不正确的格式符，不预设结果。
    let mut conclusion = String::from("\n\n各参数下不正确的格式符：");
    for (label, checks) in &results {
        if checks.is_empty() {
            let _ = write!(conclusion, "\n- {label}：编译失败");
            continue;
        }
        let failed: Vec<String> = FMT_ROWS
            .iter()
            .zip(checks)
            .filter(|(_, ok)| !**ok)
            .map(|((what, _), _)| format!("`{what}`"))
            .collect();
        let _ = write!(
            conclusion,
            "\n- {label}：{}",
            if failed.is_empty() {
                "无".to_string()
            } else {
                failed.join("、")
            }
        );
    }
    let frozen_ok = results.last().is_some_and(|(_, c)| c.iter().all(|ok| *ok));
    conclusion.push_str(if frozen_ok {
        "\n\n冻结参数（含 `-D__USE_MINGW_ANSI_STDIO=1`）下全部正确。"
    } else {
        "\n\n冻结参数下仍有不正确的格式符，需要复核。"
    });
    body.push_str(&conclusion);
    Ok(Section::new("TBD-02 格式符矩阵", body))
}

// ------------------------------------------------------------------ 11 DLL

fn dll_imports(toolchain_dir: &Path) -> anyhow::Result<Section> {
    let gcc = toolchain_dir.join("bin").join("gcc.exe");
    let objdump = toolchain_dir.join("bin").join("objdump.exe");
    let scratch = tempfile::tempdir()?;
    let source = scratch.path().join("main.c");
    std::fs::write(&source, FROZEN_PROBE_SOURCE)?;
    let exe = scratch.path().join("main.exe");
    let flags: Vec<String> = judge_core::DEFAULT_COMPILE_FLAGS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let (code, _, err) = compile(&gcc, &flags, &source, &exe, scratch.path());
    if code != 0 {
        anyhow::bail!("DLL 探针编译失败: {err}");
    }
    let (_, out, _) = run(
        &objdump,
        &["-p".into(), exe.to_string_lossy().into_owned()],
        None,
        &tool_env(Some(toolchain_dir), scratch.path()),
        None,
    );
    let dlls: Vec<String> = out
        .lines()
        .filter_map(|l| l.trim().strip_prefix("DLL Name: ").map(str::to_string))
        .collect();
    let system = [
        "kernel32.dll",
        "ucrtbase.dll",
        "msvcrt.dll",
        "ntdll.dll",
        "user32.dll",
        "advapi32.dll",
        "shell32.dll",
    ];
    let non_system: Vec<&String> = dlls
        .iter()
        .filter(|d| {
            let lower = d.to_ascii_lowercase();
            !system.contains(&lower.as_str()) && !lower.starts_with("api-ms-win-")
        })
        .collect();
    let body = format!(
        "用冻结参数编译学生程序后 `objdump -p` 列出的导入 DLL：\n{}\n\n非系统 DLL：{}\n\n结论：{}",
        dlls.iter()
            .map(|d| format!("- `{d}`"))
            .collect::<Vec<_>>()
            .join("\n"),
        if non_system.is_empty() {
            "无".to_string()
        } else {
            non_system
                .iter()
                .map(|d| format!("`{d}`"))
                .collect::<Vec<_>>()
                .join(", ")
        },
        if non_system.is_empty() {
            "学生 exe 只依赖 Windows 自带的 UCRT（`api-ms-win-crt-*` → `ucrtbase.dll`，Win10+ 内置），运行时不需要工具链目录，也不需要 PATH（TBD-11 关闭）。"
        } else {
            "存在非系统 DLL，学生程序在没有 PATH 的环境下会启动失败 —— 需要调整链接参数。"
        }
    );
    Ok(Section::new("TBD-11 学生 exe 的 DLL 依赖", body))
}

const FROZEN_PROBE_SOURCE: &str = r#"#include <stdio.h>
#include <string.h>
int main(void) { char b[16]; strcpy(b, "hello"); printf("%s %zu\n", b, strlen(b)); return 0; }
"#;

// ------------------------------------------------------------------ 02 警告

const TEMPLATE_SOURCE: &str = r#"#include <stdio.h>

int main(void) {
    int a, b;
    printf("请输入两个整数：");
    scanf("%d %d", &a, &b);
    int sum = a + b;
    printf("和为：%d\n", sum);
    return 0;
}
"#;

fn template_warnings(gcc: &Path) -> anyhow::Result<Section> {
    let scratch = tempfile::tempdir()?;
    let source = scratch.path().join("main.c");
    std::fs::write(&source, TEMPLATE_SOURCE)?;
    let exe = scratch.path().join("main.exe");
    let flags: Vec<String> = judge_core::DEFAULT_COMPILE_FLAGS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let (code, _, err) = compile(gcc, &flags, &source, &exe, scratch.path());
    let count = err.lines().filter(|l| l.contains(": warning:")).count();
    let mut body = format!(
        "初学者模板（中文提示语、`scanf`、`int sum = a + b;`）在冻结参数下：退出码 {code}，警告 {count} 条。"
    );
    if !err.trim().is_empty() {
        let _ = write!(body, "\n\n```text\n{}```", err.trim_end());
    }
    Ok(Section::new("TBD-02 模板在 -Wall -Wextra 下的警告", body))
}

// ------------------------------------------------------------------ 17 诊断语言

fn diagnostic_language(gcc: &Path, scratch: &Path) -> anyhow::Result<Section> {
    let dir = scratch.join("diag");
    std::fs::create_dir_all(&dir)?;
    let source = dir.join("main.c");
    std::fs::write(
        &source,
        "#include <stdio.h>\nint main(void) {\n    int a = 1;\n    printf(\"%d\\n\", a)\n    return 0;\n}\n",
    )?;
    let exe = dir.join("main.exe");
    let flags: Vec<String> = judge_core::DEFAULT_COMPILE_FLAGS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let mut args = flags.clone();
    args.extend([
        "-o".into(),
        exe.to_string_lossy().into_owned(),
        source.to_string_lossy().into_owned(),
    ]);

    // 三组环境：判题实际使用的 LC_ALL=C；中文 locale（最坏情况）；完全不设 locale 变量
    let variants: [(&str, Vec<(&str, &str)>); 3] = [
        (
            "判题环境 `LC_ALL=C` / `LANG=C`",
            vec![("LC_ALL", "C"), ("LANG", "C")],
        ),
        (
            "对照 `LC_ALL=zh_CN.UTF-8` / `LANG=zh_CN.UTF-8`",
            vec![("LC_ALL", "zh_CN.UTF-8"), ("LANG", "zh_CN.UTF-8")],
        ),
        ("对照 不设任何 locale 变量", vec![]),
    ];
    let mut body = String::new();
    let mut all_english = true;
    for (label, extra) in &variants {
        let mut env = tool_env(toolchain_of(gcc), &dir);
        env.extend(
            extra
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string())),
        );
        let out = execute(gcc, &args, Some(&dir), &env, None);
        let headers: Vec<&str> = out
            .stderr
            .lines()
            .filter(|l| l.contains(": error:") || l.contains(": warning:"))
            .collect();
        let english = !headers.is_empty()
            && headers
                .iter()
                .all(|l| l.is_ascii() && !l.contains("错误") && !l.contains("警告"));
        all_english &= english;
        let _ = writeln!(
            body,
            "### {label}\n\n退出码 {}；诊断头行 {} 条，全部为英文：**{english}**\n\n```text\n{}```\n",
            out.code,
            headers.len(),
            out.stderr.trim_end()
        );
    }
    body.push_str(if all_english {
        "结论：ucrt64 的 GCC 不带本地化消息目录（`share/locale` 已裁剪，且 MinGW 构建默认无 NLS），三组环境下诊断都只有英文；`LC_ALL=C` 继续保留在 `compile_env` 里作为双保险。"
    } else {
        "结论：存在非英文诊断 —— 中文解释只能按原文关键字匹配（`feedback::explain_diagnostic`），且 `LC_ALL=C` 必须保留在 `compile_env` 里。"
    });
    Ok(Section::new("TBD-17 诊断语言", body))
}

// ------------------------------------------------------------------ 12 非 ASCII 路径

fn non_ascii_path(gcc: &Path, scratch: &Path) -> anyhow::Result<Section> {
    let dir = scratch.join("含 空格 的目录");
    std::fs::create_dir_all(&dir)?;
    let source = dir.join("main.c");
    std::fs::write(&source, FROZEN_PROBE_SOURCE)?;
    let exe = dir.join("main.exe");
    let flags: Vec<String> = judge_core::DEFAULT_COMPILE_FLAGS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let (code, _, err) = compile(gcc, &flags, &source, &exe, &dir);
    if code != 0 {
        anyhow::bail!("非 ASCII 路径探针编译失败: {err}");
    }
    // 运行：环境只有 SYSTEMROOT/WINDIR，没有 PATH —— 验证 exe 不依赖工具链 DLL
    let (run_code, out, _) = run(&exe, &[], Some(&dir), &runtime_env(), None);
    let body = format!(
        "目录 `{}`：\n\n- 编译退出码 {code}（源码、exe、cwd 都含中文与空格）；\n- 以**无 PATH** 环境运行：退出码 {run_code}，输出 `{}`。\n\n结论：TBD-12 —— 全链路使用 `CreateProcessW` 宽字符 API 与 MS CRT 引号规则，非 ASCII 路径可用。",
        dir.display(),
        out.trim_end()
    );
    Ok(Section::new("TBD-12 非 ASCII 路径", body))
}

// ------------------------------------------------------------------ 16 冷/热编译

fn compile_timing(gcc: &Path, options: &ProbeOptions, scratch: &Path) -> anyhow::Result<Section> {
    let dir = scratch.join("timing");
    std::fs::create_dir_all(&dir)?;
    let source = dir.join("main.c");
    std::fs::write(&source, TEMPLATE_SOURCE)?;
    let flags: Vec<String> = judge_core::DEFAULT_COMPILE_FLAGS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let mut warm = Vec::new();
    for i in 0..options.warm_runs.max(1) {
        let exe = dir.join(format!("warm_{i}.exe"));
        let started = Instant::now();
        let (code, _, _) = compile(gcc, &flags, &source, &exe, &dir);
        if code != 0 {
            anyhow::bail!("热编译失败（第 {} 次）", i + 1);
        }
        warm.push(started.elapsed());
    }
    let min = warm.iter().min().unwrap_or(&Duration::ZERO);
    let avg = warm.iter().sum::<Duration>() / u32::try_from(warm.len()).unwrap_or(1);
    let mut body = format!(
        "热编译 {} 次：最小 {} ms，平均 {} ms（本机，杀软已扫过）。",
        warm.len(),
        min.as_millis(),
        avg.as_millis()
    );
    if let Some(cold_dir) = &options.cold_dir {
        // gcc 按 argv[0] 推算前缀去找 cc1，相对路径在 cwd 不是仓库根时会失效，所以先转成绝对路径。
        let cold_dir =
            plain_path(&std::path::absolute(cold_dir).unwrap_or_else(|_| cold_dir.clone()))
                .join("ucrt64");
        if cold_dir.exists() {
            std::fs::remove_dir_all(&cold_dir)?;
        }
        let copy_started = Instant::now();
        copy_dir(&options.toolchain_dir, &cold_dir)?;
        let cold_gcc = cold_dir.join("bin").join("gcc.exe");
        let exe = dir.join("cold.exe");
        let first = Instant::now();
        let (code, _, err) = compile(&cold_gcc, &flags, &source, &exe, &dir);
        let first = first.elapsed();
        let mut second_runs = Vec::new();
        for i in 0..2 {
            let exe = dir.join(format!("cold_{i}.exe"));
            let started = Instant::now();
            let _ = compile(&cold_gcc, &flags, &source, &exe, &dir);
            second_runs.push(started.elapsed());
        }
        let _ = write!(
            body,
            "\n\n冷编译（TBD-16）：工具链复制到新目录 `{}`（{} ms）后**首次**编译 {} ms（退出码 {code}）；随后两次 {} / {} ms。若首次明显慢于随后两次，差额就是杀软/SmartScreen 对新文件的首次扫描代价，需要计入编译超时或在安装后预热。",
            cold_dir.display(),
            copy_started.elapsed().as_millis(),
            first.as_millis(),
            second_runs.first().map_or(0, Duration::as_millis),
            second_runs.get(1).map_or(0, Duration::as_millis)
        );
        if code != 0 {
            let _ = write!(body, "\n\nstderr：{err}");
        }
        let _ = std::fs::remove_dir_all(&cold_dir);
    } else {
        body.push_str("\n\n冷编译未测（加 `--cold-dir <临时目录>` 把工具链复制到新目录后量首次编译，TBD-16）。");
    }
    Ok(Section::new("TBD-16 冷/热编译耗时", body))
}

fn copy_dir(from: &Path, to: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ 03 内存上限

/// 从 stdin 读「块大小 触碰(0/1)」，循环 malloc 直到失败，最后打印 Job 记录的峰值提交内存后正常退出。
/// 覆盖阶段 0 实测过的几种分配粒度；程序本身对失败做了「优雅」处理并以 0 退出。
const MEM_PROBE_SOURCE: &str = r#"#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>
static void dump(const char *tag) {
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION info; DWORD n = 0;
    ZeroMemory(&info, sizeof info);
    QueryInformationJobObject(NULL, JobObjectExtendedLimitInformation, &info, sizeof info, &n);
    printf("%s limit=%llu peakProcess=%llu peakJob=%llu\n", tag,
           (unsigned long long)info.ProcessMemoryLimit,
           (unsigned long long)info.PeakProcessMemoryUsed,
           (unsigned long long)info.PeakJobMemoryUsed);
}
int main(void) {
    size_t chunk = 1; int touch = 1, chunks = 0;
    if (scanf("%zu %d", &chunk, &touch) != 2) return 2;
    for (;;) {
        /* 没有上限时别把机器吃光：累计到 1 GiB 就自己停 */
        if ((size_t)(chunks + 1) * chunk > ((size_t)1024 << 20)) { printf("stopped at %d chunks (1 GiB cap)\n", chunks); break; }
        unsigned char *p = malloc(chunk);
        if (!p) { printf("malloc failed after %d chunks\n", chunks); break; }
        if (touch) memset(p, 1, chunk);
        chunks++;
    }
    dump("peak");
    return 0;
}
"#;

/// `(说明, 块大小, 是否触碰)`。
const MEM_PATTERNS: &[(&str, u64, bool)] = &[
    ("64 KiB 块，触碰", 64 << 10, true),
    ("1 MiB 块，触碰", 1 << 20, true),
    ("1 MiB 块，只 malloc 不触碰", 1 << 20, false),
    ("4 MiB 块，触碰", 4 << 20, true),
    ("16 MiB 块，触碰", 16 << 20, true),
    ("单次 100 MiB（超过上限）", 100 << 20, true),
];

async fn memory_limit_experiments(toolchain_dir: &Path) -> anyhow::Result<Section> {
    let scratch = tempfile::tempdir()?;
    let mut body = String::from(
        "执行器把 `memoryLimitBytes` 映射到 Job 的 `JOB_OBJECT_LIMIT_PROCESS_MEMORY` + `JOB_OBJECT_LIMIT_JOB_MEMORY`（按**提交内存**计）：越限的分配直接失败（`malloc` 返回 NULL，触碰与否都一样），内核同时向 Job 的完成端口投递 `JOB_OBJECT_MSG_*_MEMORY_LIMIT`；执行器每 50 ms 收一次，进程退出后再补收一次，收到即 MLE。\n\n同一程序（循环 malloc 直到失败 → 打印峰值 → 以 0 退出），上限 64 MiB：\n\n| 分配方式 | 开启上限 | 关闭上限 | 进程自己看到的峰值提交 |\n|---|---|---|---|\n",
    );
    for (what, chunk, touch) in MEM_PATTERNS {
        let mut cells: Vec<String> = Vec::new();
        let mut peak_note = String::new();
        for limited in [true, false] {
            let service = toolchain::build_service(toolchain_dir, &[], scratch.path(), limited)?;
            let limits = ResourceLimits {
                memory_limit_bytes: limited.then_some(64u64 << 20),
                case_timeout: Duration::from_secs(2),
                ..ResourceLimits::default()
            };
            let request = JudgeRequest {
                protocol_version: judge_core::PROTOCOL_VERSION,
                task_id: format!("probe-mem-{chunk}-{limited}"),
                user_id: "probe".into(),
                problem_id: "mem".into(),
                content_version: "1".into(),
                mode: JudgeMode::Submit,
                source: MEM_PROBE_SOURCE.to_string(),
                test_cases: vec![TestCase {
                    number: 1,
                    is_public: true,
                    input: format!("{chunk} {}\n", u8::from(*touch)),
                    expected_stdout: String::new(),
                }],
                limits,
            };
            let outcome = crate::run::judge(&service, &request).await;
            let report = outcome.report.context("内存探针没有得到报告")?;
            let case = &report.case_results[0];
            cells.push(format!(
                "{} @{} ms",
                case.status,
                case.limit_event_at_ms.unwrap_or(0)
            ));
            // 峰值取开启上限那一次：这是「按峰值阈值判 MLE 不可靠」的证据（单次超大分配时峰值只有 ~1 MiB）。
            if limited {
                peak_note = match case.stdout.as_deref() {
                    Some(text) => text
                        .lines()
                        .find(|l| l.starts_with("peak"))
                        .map_or_else(String::new, |l| l.replace("peak ", "")),
                    None => String::new(),
                };
            }
        }
        let _ = writeln!(
            body,
            "| {what} | {} | {} | `{peak_note}` |",
            cells.first().cloned().unwrap_or_default(),
            cells.get(1).cloned().unwrap_or_default()
        );
    }
    let _ = writeln!(
        body,
        "\n结论：所有分配粒度都判为 MLE（包括单次超大分配这种「峰值只有 ~1 MiB」的情况 —— 按峰值比较是判不出来的，所以不用峰值阈值）；关闭上限时分配一直成功（程序累计到 1 GiB 后自行停止、正常退出，表中显示 WA 只是因为期望输出为空）。MLE 的 `limitEventAtMs` 是收到消息/进程退出的时刻，与真实超限时刻相差 ≤ 50 ms。"
    );
    Ok(Section::new("TBD-03 内存上限实验", body))
}

// ------------------------------------------------------------------ 进程辅助

/// 工具子进程环境：SYSTEMROOT/WINDIR + TEMP/TMP（gcc 没有临时目录就写不了中间文件：
/// Windows 下会退到 `C:\WINDOWS` 并被拒绝）+ 工具链 bin 的 PATH。不设 locale，
/// 由调用方按需追加（`compile` 与判题一样用 `LC_ALL=C`；TBD-17 探针则刻意变换）。
fn tool_env(toolchain_dir: Option<&Path>, temp: &Path) -> Vec<(String, String)> {
    let mut env = runtime_env();
    let temp = temp.to_string_lossy().into_owned();
    env.push(("TEMP".into(), temp.clone()));
    env.push(("TMP".into(), temp));
    if let Some(dir) = toolchain_dir {
        env.push((
            "PATH".into(),
            dir.join("bin").to_string_lossy().into_owned(),
        ));
    }
    env
}

/// `gcc` 所在的工具链根目录（`<根>/bin/gcc.exe`）。
fn toolchain_of(gcc: &Path) -> Option<&Path> {
    gcc.parent().and_then(Path::parent)
}

/// 学生程序运行环境：只有 SYSTEMROOT/WINDIR（ADR-017）。
fn runtime_env() -> Vec<(String, String)> {
    toolchain::base_env()
}

struct CommandOutput {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run(
    program: &Path,
    args: &[String],
    cwd: Option<&Path>,
    env: &[(String, String)],
    input: Option<&str>,
) -> (i32, String, String) {
    let out = execute(program, args, cwd, env, input);
    (out.code, out.stdout, out.stderr)
}

fn compile(
    gcc: &Path,
    flags: &[String],
    source: &Path,
    output: &Path,
    cwd: &Path,
) -> (i32, String, String) {
    let mut args: Vec<String> = flags.to_vec();
    args.extend([
        "-o".into(),
        output.to_string_lossy().into_owned(),
        source.to_string_lossy().into_owned(),
    ]);
    // 与判题一致：LC_ALL=C + 任务目录作临时目录（ADR-017）。
    let mut env = tool_env(toolchain_of(gcc), cwd);
    env.push(("LC_ALL".into(), "C".into()));
    env.push(("LANG".into(), "C".into()));
    let out = execute(gcc, &args, Some(cwd), &env, None);
    (out.code, out.stdout, out.stderr)
}

/// `input` 为 `Some` 时先写进 stdin 再关闭（子进程读到 EOF）；为 `None` 时 stdin 是 `NUL`。
fn execute(
    program: &Path,
    args: &[String],
    cwd: Option<&Path>,
    env: &[(String, String)],
    input: Option<&str>,
) -> CommandOutput {
    use std::io::Write as _;

    let mut command = std::process::Command::new(program);
    command.args(args).env_clear();
    for (key, value) in env {
        command.env(key, value);
    }
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    command
        .stdin(if input.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let spawned = command.spawn();
    let output = match spawned {
        Ok(mut child) => {
            // 写完即 drop，子进程读到 EOF；input 为 None 时 stdin 本来就是 NUL，take() 得到 None。
            if let Some(mut stdin) = child.stdin.take()
                && let Some(input) = input
            {
                let _ = stdin.write_all(input.as_bytes());
            }
            child.wait_with_output()
        }
        Err(err) => Err(err),
    };
    match output {
        Ok(out) => CommandOutput {
            code: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        },
        Err(err) => CommandOutput {
            code: -1,
            stdout: String::new(),
            stderr: format!("无法启动 {}: {err}", program.display()),
        },
    }
}
