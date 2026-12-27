//! 工具链自检（SRS TBD-11 / TBD-12 预检）：
//! 用绝对路径运行 `gcc --version`；在一个**含空格 + 中文**的临时目录里编译 hello world；
//! 不设 PATH 运行产物，证明不依赖工具链目录下的 DLL；用 `objdump -p` 列出 DLL 导入。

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
    pub temp_dir: String,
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

/// 运行自检。`toolchain` 是 `.toolchain` 根目录；`layout` 给出 gcc / objdump 的相对路径。
#[allow(clippy::too_many_lines)]
pub fn run_probe(toolchain: &Path, layout: &Layout) -> Result<ProbeReport> {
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
        .env("TEMP", &work_path)
        .env("TMP", &work_path)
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
        compile_ms,
        run_ms,
        stdout,
        stderr,
        dll_imports,
    })
}
