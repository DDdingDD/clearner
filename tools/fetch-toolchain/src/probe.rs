//! 工具链自检（SRS TBD-11 / TBD-12 预检）：
//! 用绝对路径运行 `gcc --version`；在一个**含空格 + 中文**的临时目录里编译 hello world；
//! 不设 PATH 运行产物，证明不依赖工具链目录下的 DLL；用 `objdump -p` 列出 DLL 导入。
//!
//! TEMP / TMP 的限制（阶段 2(b) 在 CI 上发现）：MSYS2 的 `cc1` / `as` 用 ANSI API 在 TEMP 下创建
//! `.s` / `.o`，路径经系统 ANSI 代码页（ACP）转换；ACP 表示不了的字符变成 `?`，`as` 报
//! `Fatal error: can't create ...\ccXXXX.o: Invalid argument`。中文 Windows（ACP=936）没问题，
//! en-US 的 GitHub runner（ACP=1252）必败。所以 ACP 不能表示中文时，编译期 TEMP / TMP 退到一个
//! ASCII 目录——cwd、源码、hello.exe 仍在中文目录里（它们走宽字符 API，不受影响）——并在结果里
//! 记下「跳过不等于验证通过」；判题本身同样把 TEMP 指到任务目录，这个限制记在 2(b) 报告的遗留项。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use anyhow::{Context, Result, bail};

use crate::manifest::Layout;

/// 自检结果。
#[derive(Debug, Clone)]
pub struct ProbeReport {
    pub gcc_path: PathBuf,
    pub gcc_version: String,
    /// 含空格 + 中文的临时目录：cwd、`hello.c`、`hello.exe` 都在这里。
    pub temp_dir: String,
    /// 编译期传给 gcc 的 TEMP / TMP：系统能表示中文时就是 `temp_dir`，否则是另一个 ASCII 目录。
    pub compile_tmp_dir: String,
    /// 非 ASCII TEMP 没有验证的原因；中文系统上为 `None`。
    pub skipped_non_ascii_tmp: Option<String>,
    pub compile_ms: u128,
    pub run_ms: u128,
    pub stdout: String,
    pub stderr: String,
    pub dll_imports: Vec<String>,
}

const HELLO_C: &str = r#"#include <stdio.h>
int main(void) {
    printf("Hello, Clearner!\n");
    printf("%lld %zu %.2f\n", 1234567890123LL, (size_t)42, 3.14159);
    return 0;
}
"#;

/// 能用 ANSI API 表示中文的代码页：GBK、GB18030、Big5、UTF-8（「使用 Unicode UTF-8 提供全球语言支持」）。
const ACPS_ENCODING_CHINESE: [u32; 4] = [936, 53_936, 950, 65_001];

/// 运行自检。`toolchain` 是 `.toolchain` 根目录；`layout` 给出 gcc / objdump 的相对路径。
pub fn run_probe(toolchain: &Path, layout: &Layout) -> Result<ProbeReport> {
    run_probe_with(toolchain, layout, system_acp())
}

/// `acp` 是系统 ANSI 代码页；`None` 表示读不到，按「能表示」处理——严格模式不能被静默跳过。
#[allow(clippy::too_many_lines)]
pub fn run_probe_with(toolchain: &Path, layout: &Layout, acp: Option<u32>) -> Result<ProbeReport> {
    let gcc = toolchain.join(&layout.gcc);
    let objdump = toolchain.join(&layout.objdump);
    let bin = toolchain.join(&layout.bin);
    if !gcc.is_file() {
        bail!("找不到 gcc: {}", gcc.display());
    }
    let systemroot = std::env::var("SYSTEMROOT").unwrap_or_else(|_| r"C:\Windows".to_string());
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());

    let version = Command::new(&gcc)
        .arg("--version")
        .env_clear()
        .env("SYSTEMROOT", &systemroot)
        .env("WINDIR", &windir)
        .env("LC_ALL", "C")
        .output()
        .context("运行 gcc --version 失败")?;
    if !version.status.success() {
        bail!(
            "gcc --version 退出码 {:?}: {}",
            version.status.code(),
            String::from_utf8_lossy(&version.stderr)
        );
    }
    let gcc_version = String::from_utf8_lossy(&version.stdout)
        .lines()
        .next()
        .unwrap_or_default()
        .to_string();

    // 含空格 + 中文的临时目录（TBD-12）。
    let work = tempfile::Builder::new()
        .prefix("clearner probe 中文 ")
        .tempdir()
        .context("创建临时目录失败")?;
    let work_path: PathBuf = work.path().to_path_buf();
    fs::write(work.path().join("hello.c"), HELLO_C).context("写入 hello.c 失败")?;

    // 编译期 TEMP / TMP：ACP 表示不了中文就退到 ASCII 目录，并记下跳过原因（跳过不等于验证通过）。
    let mut skipped_non_ascii_tmp = None;
    let ascii_tmp = match acp {
        Some(acp) if !acp_encodes_chinese(acp) => {
            skipped_non_ascii_tmp = Some(format!(
                "系统 ANSI 代码页 {acp} 无法表示中文：cc1 / as 在含中文的 TEMP 下创建临时文件会失败；\
                 非 ASCII TEMP 的验证只在中文系统（ACP 936 / 54936 / 950 / 65001）上有意义"
            ));
            Some(
                tempfile::Builder::new()
                    .prefix("clearner-probe-tmp-")
                    .tempdir()
                    .context("创建 ASCII 临时目录失败")?,
            )
        }
        _ => None,
    };
    let compile_tmp_dir: PathBuf = ascii_tmp
        .as_ref()
        .map_or_else(|| work_path.clone(), |tmp| tmp.path().to_path_buf());

    let started = Instant::now();
    let compile = Command::new(&gcc)
        .args([
            "-std=c17",
            "-O0",
            "-static-libgcc",
            "-static",
            "-fmessage-length=0",
            "-fdiagnostics-color=never",
            "-o",
            "hello.exe",
            "hello.c",
        ])
        .current_dir(&work_path)
        .env_clear()
        .env("SYSTEMROOT", &systemroot)
        .env("WINDIR", &windir)
        .env("PATH", &bin)
        .env("TEMP", &compile_tmp_dir)
        .env("TMP", &compile_tmp_dir)
        .env("LC_ALL", "C")
        .output()
        .context("运行 gcc 编译失败")?;
    let compile_ms = started.elapsed().as_millis();
    if !compile.status.success() {
        bail!(
            "hello world 编译失败（{:?}）:\n{}",
            compile.status.code(),
            String::from_utf8_lossy(&compile.stderr)
        );
    }

    let started = Instant::now();
    let run = Command::new(work.path().join("hello.exe"))
        .current_dir(&work_path)
        .env_clear()
        .env("SYSTEMROOT", &systemroot)
        .output()
        .context("运行 hello.exe 失败")?;
    let run_ms = started.elapsed().as_millis();
    let stdout = String::from_utf8_lossy(&run.stdout).to_string();
    let stderr = String::from_utf8_lossy(&run.stderr).to_string();
    if !run.status.success() || !stdout.contains("Hello, Clearner!") {
        bail!(
            "hello.exe 运行异常（{:?}）stdout={stdout:?} stderr={stderr:?}",
            run.status.code()
        );
    }

    let imports = Command::new(&objdump)
        .args(["-p", "hello.exe"])
        .current_dir(&work_path)
        .env_clear()
        .env("SYSTEMROOT", &systemroot)
        .output()
        .context("运行 objdump -p 失败")?;
    let dll_imports = String::from_utf8_lossy(&imports.stdout)
        .lines()
        .filter_map(|line| line.trim().strip_prefix("DLL Name:").map(str::to_string))
        .collect();

    Ok(ProbeReport {
        gcc_path: gcc,
        gcc_version,
        temp_dir: work_path.to_string_lossy().to_string(),
        compile_tmp_dir: compile_tmp_dir.to_string_lossy().to_string(),
        skipped_non_ascii_tmp,
        compile_ms,
        run_ms,
        stdout,
        stderr,
        dll_imports,
    })
}

/// 系统 ANSI 代码页：`reg.exe query HKLM\SYSTEM\CurrentControlSet\Control\Nls\CodePage /v ACP`
/// （`unsafe_code = "forbid"`，不能直接调 `GetACP`）。读不到返回 `None`。
fn system_acp() -> Option<u32> {
    let output = Command::new("reg.exe")
        .args([
            "query",
            r"HKLM\SYSTEM\CurrentControlSet\Control\Nls\CodePage",
            "/v",
            "ACP",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_acp(&String::from_utf8_lossy(&output.stdout))
}

/// 解析 `reg.exe query … /v ACP` 的输出，形如 `    ACP    REG_SZ    936`。
fn parse_acp(stdout: &str) -> Option<u32> {
    stdout.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        match (fields.next(), fields.next(), fields.next()) {
            (Some("ACP"), Some(_), Some(value)) => value.parse().ok(),
            _ => None,
        }
    })
}

fn acp_encodes_chinese(acp: u32) -> bool {
    ACPS_ENCODING_CHINESE.contains(&acp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_acp_from_reg_query_output() {
        assert_eq!(
            parse_acp(
                "HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\Nls\\CodePage\r\n    ACP    REG_SZ    936\r\n\r\n"
            ),
            Some(936)
        );
        assert_eq!(parse_acp("    ACP    REG_SZ    1252"), Some(1252));
        // 只认名为 ACP 的值（同键下还有 MACCP / OEMCP）。
        assert_eq!(parse_acp("    MACCP    REG_SZ    10000"), None);
        assert_eq!(parse_acp(""), None);
    }

    #[test]
    fn only_chinese_code_pages_encode_the_probe_dir() {
        for acp in [936, 53_936, 950, 65_001] {
            assert!(acp_encodes_chinese(acp), "ACP {acp}");
        }
        for acp in [1252, 437, 932, 949, 1251] {
            assert!(!acp_encodes_chinese(acp), "ACP {acp}");
        }
    }

    /// 本机注册表读得到；读不到时 `run_probe` 走严格路径（不跳过），这里只钉住格式假设。
    #[test]
    fn system_acp_reads_the_registry() {
        let acp = system_acp();
        assert!(acp.is_some_and(|acp| acp > 0), "reg.exe query 应返回 ACP");
    }

    /// 真实工具链：模拟 en-US runner 的 ACP=1252 → TEMP 退到 ASCII 目录并记下原因（任何系统上都成立）；
    /// ACP=936 与 `None`（未知）→ TEMP 就是中文目录、不跳过。后一段只在系统代码页真能表示中文时才可能编译通过：
    /// 注入的 ACP 只影响我们选哪个 TEMP，`as` 用的是**真实**代码页，非中文系统上（en-US runner，run 52898825786）
    /// 模拟 936 必败——断言其失败并打印跳过原因（跳过不等于验证通过）。缺工具链时打印跳过。
    #[test]
    fn probe_falls_back_to_ascii_tmp_only_when_acp_cannot_encode_chinese() {
        let root = crate::workspace_root();
        let toolchain = root.join(".toolchain");
        let manifest = crate::load_manifest_from(&crate::default_manifest())
            .expect("读取 toolchain-manifest.json");
        if !toolchain.join(&manifest.layout.gcc).is_file() {
            eprintln!(
                "跳过：{} 下没有 gcc（先 cargo run -p fetch-toolchain -- fetch；跳过不等于验证通过）",
                toolchain.display()
            );
            return;
        }
        let simulated = run_probe_with(&toolchain, &manifest.layout, Some(1252))
            .expect("ACP=1252 下自检应通过");
        assert!(simulated.skipped_non_ascii_tmp.is_some());
        assert_ne!(simulated.compile_tmp_dir, simulated.temp_dir);
        assert!(!simulated.compile_tmp_dir.contains('中'));
        let system_acp = system_acp();
        for acp in [Some(936), None] {
            let report = run_probe_with(&toolchain, &manifest.layout, acp);
            if system_acp.is_none_or(acp_encodes_chinese) {
                let report = report.expect("中文代码页系统上 ACP=936 的自检应通过");
                assert!(report.skipped_non_ascii_tmp.is_none());
                assert_eq!(report.compile_tmp_dir, report.temp_dir);
            } else {
                let err =
                    report.expect_err("非中文代码页系统上含中文的 TEMP 编译必败（as 用 ANSI API）");
                assert!(
                    format!("{err:#}").contains("编译失败"),
                    "应是编译失败而非其它错误：{err:#}"
                );
                eprintln!(
                    "跳过：系统 ANSI 代码页 {} 无法表示中文，ACP=936 / 未知 的非 ASCII TEMP 路径未验证（跳过不等于验证通过）",
                    system_acp.unwrap_or_default()
                );
            }
        }
    }
}
