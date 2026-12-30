//! 用 `%SystemRoot%\System32\cmd.exe` 验证 Windows 执行器的进程/管道/Job 行为（架构 §11.2；TBD-13/14/15）。
//!
//! 不依赖 GCC 工具链，所以 CI 与开发机都能跑；真实工具链的判题矩阵在 `judge-windows/tests/spike.rs`。

#![cfg(windows)]
#![allow(clippy::doc_markdown)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use judge_core::executor::ProcessExecutor;
use judge_core::{ExitOutcome, ProcessSpec, SpawnError, StdinMode};
use judge_windows::WindowsExecutor;
use tokio::io::AsyncReadExt;

fn system_dir() -> PathBuf {
    let root = std::env::var_os("SystemRoot").expect("SystemRoot");
    PathBuf::from(root).join("System32")
}

fn cmd() -> PathBuf {
    system_dir().join("cmd.exe")
}

/// `cmd /d /c <command>`：`/d` 跳过 AutoRun，环境只给 SystemRoot / ComSpec / PATH=System32 / TEMP。
fn cmd_spec(cwd: &Path, command: &str, stdin: StdinMode) -> ProcessSpec {
    let system = system_dir();
    ProcessSpec {
        program: cmd(),
        args: vec!["/d".to_string(), "/c".to_string(), command.to_string()],
        cwd: cwd.to_path_buf(),
        env: vec![
            (
                "SystemRoot".to_string(),
                std::env::var("SystemRoot").unwrap_or_default(),
            ),
            ("ComSpec".to_string(), cmd().to_string_lossy().into_owned()),
            ("PATH".to_string(), system.to_string_lossy().into_owned()),
            ("TEMP".to_string(), cwd.to_string_lossy().into_owned()),
            ("TMP".to_string(), cwd.to_string_lossy().into_owned()),
        ],
        stdin,
        memory_limit_bytes: None,
        label: format!("cmd-{}", command.replace(' ', "_")),
    }
}

/// 跑到结束：写 stdin、关闭、读干 stdout/stderr、等待退出；整体限时。
async fn run_to_end(spec: ProcessSpec) -> (Vec<u8>, Vec<u8>, ExitOutcome) {
    let executor = WindowsExecutor::new();
    let mut proc = executor
        .spawn(&spec)
        .await
        .unwrap_or_else(|e| panic!("spawn 失败: {e}"));
    let (stdout, stderr, outcome) = tokio::time::timeout(Duration::from_secs(20), async {
        let write_stdin = async {
            use tokio::io::AsyncWriteExt;
            if let StdinMode::Bytes(bytes) = &spec.stdin {
                proc.stdin.write_all(bytes).await.unwrap();
            }
            proc.stdin.shutdown().await.unwrap();
        };
        let mut stdout_data = Vec::new();
        let mut stderr_data = Vec::new();
        let read_stdout = proc.stdout.read_to_end(&mut stdout_data);
        let read_stderr = proc.stderr.read_to_end(&mut stderr_data);
        let ((), r1, r2) = tokio::join!(write_stdin, read_stdout, read_stderr);
        r1.unwrap();
        r2.unwrap();
        let outcome = proc.handle.wait().await;
        (stdout_data, stderr_data, outcome)
    })
    .await
    .expect("进程未在 20 s 内结束");
    (stdout, stderr, outcome)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

#[tokio::test]
async fn stdout_stderr_and_exit_code_are_captured() {
    let dir = tempfile::tempdir().unwrap();
    let (out, err, outcome) =
        run_to_end(cmd_spec(dir.path(), "echo hello", StdinMode::Closed)).await;
    assert_eq!(text(&out), "hello\n");
    assert_eq!(err, [] as [u8; 0]);
    assert_eq!(outcome.exit_code, Some(0));
    assert_eq!(outcome.limit_events, [] as [_; 0]);

    let (out, err, outcome) = run_to_end(cmd_spec(
        dir.path(),
        "echo oops 1>&2 & exit /b 3",
        StdinMode::Closed,
    ))
    .await;
    assert!(out.is_empty(), "stderr 不得混进 stdout: {:?}", text(&out));
    assert_eq!(
        text(&err).trim(),
        "oops",
        "cmd 的 echo 会保留重定向符前的空格"
    );
    assert_eq!(outcome.exit_code, Some(3));
}

/// 259 也是合法的真实退出码，等待完成后不能再把它当作 `STILL_ACTIVE`。
#[tokio::test]
async fn exit_code_259_is_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let (_, _, outcome) = run_to_end(cmd_spec(dir.path(), "exit /b 259", StdinMode::Closed)).await;
    assert_eq!(outcome.exit_code, Some(259));
    assert_eq!(outcome.limit_events, [] as [_; 0]);
}

/// `StdinMode::Closed`：stdin 是 `NUL`，子进程读到 EOF —— `sort` 等到 EOF 才会退出，
/// 没拿到 EOF 就会挂住直到 20 s 超时。
#[tokio::test]
async fn closed_stdin_is_immediate_eof() {
    let dir = tempfile::tempdir().unwrap();
    let started = Instant::now();
    let (out, err, outcome) = run_to_end(cmd_spec(dir.path(), "sort", StdinMode::Closed)).await;
    assert!(out.is_empty() && err.is_empty(), "空输入的 sort 不应有输出");
    assert_eq!(outcome.exit_code, Some(0));
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// `StdinMode::Bytes`：数据全部送达，且关闭后子进程读到 EOF —— `sort` 必须等到 EOF 才会输出。
#[tokio::test]
async fn stdin_bytes_then_eof() {
    let dir = tempfile::tempdir().unwrap();
    let spec = cmd_spec(
        dir.path(),
        "sort",
        StdinMode::Bytes(b"banana\r\napple\r\ncherry\r\n".to_vec()),
    );
    let (out, _, outcome) = run_to_end(spec).await;
    assert_eq!(text(&out), "apple\nbanana\ncherry\n");
    assert_eq!(outcome.exit_code, Some(0));
}

/// 超过 64 KiB 管道缓冲的 stdin：写端必须随子进程读取推进，EOF 仍要正确送达。
#[tokio::test]
async fn large_stdin_round_trips_through_sort() {
    let dir = tempfile::tempdir().unwrap();
    let mut input = Vec::new();
    for i in 0..30_000u32 {
        input.extend_from_slice(format!("{:08}\r\n", (i * 7919) % 100_000_000).as_bytes());
    }
    assert!(input.len() > 200_000);
    let spec = cmd_spec(dir.path(), "sort", StdinMode::Bytes(input.clone()));
    let started = Instant::now();
    let (out, _, outcome) = run_to_end(spec).await;
    assert_eq!(outcome.exit_code, Some(0));
    assert_eq!(out.len(), input.len(), "sort 输出长度应等于输入长度");
    let lines = text(&out);
    let sorted: Vec<&str> = lines.lines().collect();
    let mut expected = sorted.clone();
    expected.sort_unstable();
    assert_eq!(sorted, expected);
    assert!(started.elapsed() < Duration::from_secs(10));
}

/// 超过 64 KiB 的 stdout：读端与等待退出并发进行，进程不会因为管道满而卡死。
#[tokio::test]
async fn large_stdout_is_drained_while_process_runs() {
    let dir = tempfile::tempdir().unwrap();
    let big = dir.path().join("big.txt");
    let chunk =
        "0123456789abcdefghij0123456789abcdefghij0123456789abcdefghij0123456789abcdefghij\r\n";
    let mut content = String::new();
    while content.len() < 300_000 {
        content.push_str(chunk);
    }
    std::fs::write(&big, &content).unwrap();
    let spec = cmd_spec(dir.path(), "type big.txt", StdinMode::Closed);
    let (out, _, outcome) = run_to_end(spec).await;
    assert_eq!(outcome.exit_code, Some(0));
    assert_eq!(String::from_utf8_lossy(&out), content);
}

/// 工作目录含空格与中文（TBD-12 预检）：只有相对路径 `marker.txt` 能被 `type` 到，说明 cwd 已生效；
/// 环境块从零构造，不继承父进程变量（cmd 内建命令的输出是 OEM 代码页，只断言 ASCII 部分）。
#[tokio::test]
async fn cwd_with_spaces_and_chinese_and_no_inherited_env() {
    let base = tempfile::tempdir().unwrap();
    let dir = base.path().join("含 空格 的目录");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("marker.txt"), "marker-ok\r\n").unwrap();
    unsafe {
        std::env::set_var("CLEARNER_SHOULD_NOT_LEAK", "1");
    }
    let mut spec = cmd_spec(&dir, "type marker.txt & set CLEARNER", StdinMode::Closed);
    spec.env
        .push(("CLEARNER_PASSED".to_string(), "yes".to_string()));
    let (out, _, outcome) = run_to_end(spec).await;
    unsafe {
        std::env::remove_var("CLEARNER_SHOULD_NOT_LEAK");
    }
    assert_eq!(outcome.exit_code, Some(0));
    let out = text(&out);
    assert!(out.contains("marker-ok"), "cwd 应已设置: {out}");
    assert!(
        out.contains("CLEARNER_PASSED=yes"),
        "子进程应收到注入的变量: {out}"
    );
    assert!(
        !out.contains("SHOULD_NOT_LEAK"),
        "子进程不得继承父进程变量: {out}"
    );
}

/// 程序不存在 → `ProgramMissing`，而不是笼统的 `SpawnFailed`。
#[tokio::test]
async fn missing_program_is_reported_as_program_missing() {
    let dir = tempfile::tempdir().unwrap();
    let mut spec = cmd_spec(dir.path(), "echo hi", StdinMode::Closed);
    spec.program = dir.path().join("no-such-gcc.exe");
    let err = WindowsExecutor::new().spawn(&spec).await.err().unwrap();
    assert!(
        matches!(&err, SpawnError::ProgramMissing(path) if path == &spec.program),
        "应报 ProgramMissing，实际 {err:?}"
    );
}

/// 挂起的进程可被整树终止，`wait()` 随后立刻返回（TLE 路径）。
#[tokio::test]
async fn terminate_tree_stops_a_hanging_process() {
    let dir = tempfile::tempdir().unwrap();
    let spec = cmd_spec(dir.path(), "ping -n 60 127.0.0.1", StdinMode::Closed);
    let mut proc = WindowsExecutor::new().spawn(&spec).await.unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    let started = Instant::now();
    proc.handle.terminate_tree().await;
    let outcome = tokio::time::timeout(Duration::from_secs(3), proc.handle.wait())
        .await
        .expect("terminate 后 wait 必须很快返回");
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_ne!(outcome.exit_code, Some(0), "被终止的进程退出码不应为 0");
    assert!(outcome.limit_events.is_empty(), "执行器不自行产生 TLE");
}

/// 孙进程也在 Job 里：`TerminateJobObject` 后，父进程 `start /b` 出来的孙进程（持续写文件）必须停下。
#[tokio::test]
async fn terminate_tree_kills_grandchildren() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("tree.bat"),
        "@echo off
start /b \"\" cmd /d /c tick.bat
ping -n 60 127.0.0.1 > nul
",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("tick.bat"),
        "@echo off
for /l %%i in (1,1,1000000) do @echo x>> \"%~dp0tick.txt\"
",
    )
    .unwrap();
    let tick = dir.path().join("tick.txt");
    let mut proc = WindowsExecutor::new()
        .spawn(&cmd_spec(dir.path(), "tree.bat", StdinMode::Closed))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let before = std::fs::metadata(&tick).expect("孙进程应在写文件").len();
    proc.handle.terminate_tree().await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let after_a = std::fs::metadata(&tick).unwrap().len();
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let after_b = std::fs::metadata(&tick).unwrap().len();
    assert!(before > 0);
    assert_eq!(after_a, after_b, "terminate_tree 之后孙进程不应继续写文件");
}

/// `wait()` 可取消、可重复调用：被 `timeout` 打断后再调用仍能拿到退出码（架构 \11.2）。
#[tokio::test]
async fn wait_is_cancel_safe_and_repeatable() {
    let dir = tempfile::tempdir().unwrap();
    let spec = cmd_spec(dir.path(), "ping -n 3 127.0.0.1 > nul", StdinMode::Closed);
    let mut proc = WindowsExecutor::new().spawn(&spec).await.unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(300), proc.handle.wait())
            .await
            .is_err(),
        "进程应仍在运行"
    );
    let outcome = tokio::time::timeout(Duration::from_secs(10), proc.handle.wait())
        .await
        .expect("第二次 wait 应返回");
    assert_eq!(outcome.exit_code, Some(0));
    let again = proc.handle.wait().await;
    assert_eq!(again, outcome, "重复 wait 必须返回缓存结果");
    assert!(proc.handle.peak_memory_bytes().is_some_and(|peak| peak > 0));
}

/// 子进程在 Job 里：父进程退出后 Job 仍有意义；重复 spawn 多次不泄漏（句柄数稳定）。
#[tokio::test]
async fn repeated_spawns_are_independent() {
    let dir = tempfile::tempdir().unwrap();
    let executor = WindowsExecutor::new();
    for i in 0..20 {
        let spec = cmd_spec(dir.path(), &format!("echo {i}"), StdinMode::Closed);
        let (out, _, outcome) = run_to_end_with(&executor, spec).await;
        assert_eq!(text(&out).trim(), i.to_string());
        assert_eq!(outcome.exit_code, Some(0));
    }
    assert_eq!(executor.spawn_count(), 20);
}

async fn run_to_end_with(
    executor: &WindowsExecutor,
    spec: ProcessSpec,
) -> (Vec<u8>, Vec<u8>, ExitOutcome) {
    let mut proc = executor.spawn(&spec).await.unwrap();
    let mut stdout_data = Vec::new();
    let mut stderr_data = Vec::new();
    proc.stdout.read_to_end(&mut stdout_data).await.unwrap();
    proc.stderr.read_to_end(&mut stderr_data).await.unwrap();
    let outcome = proc.handle.wait().await;
    (stdout_data, stderr_data, outcome)
}
