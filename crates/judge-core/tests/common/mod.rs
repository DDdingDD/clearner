//! 测试用 `MockExecutor`：用 `tokio::io::duplex` 模拟三路管道与进程生命周期，
//! 让 `JudgeService` 的完整流程可以在没有真实工具链、没有 Win32 的情况下被验证。
#![allow(dead_code)]
// `tokio::select!` 里 `_ = future => { ... }` 是标准写法。
#![allow(clippy::ignored_unit_patterns)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use judge_core::executor::{
    ExecutorCapabilities, ExitOutcome, ProcessExecutor, ProcessHandle, ProcessSpec, SpawnError,
    SpawnedProcess, StdinMode,
};
use judge_core::priority::LimitEvent;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

/// 管道缓冲区很小，模拟真实管道的背压（服务端必须并发读写）。
const PIPE_BUF: usize = 64;

/// 一个「程序」的行为脚本。
#[derive(Clone, Default)]
pub struct MockProgram {
    pub exit_code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// 不主动退出，直到被执行器终止（用于 TLE / 取消 / 总墙钟）。
    pub hang: bool,
    /// 是否读取 stdin；`false` 表示程序从不读输入（父进程写入会断管）。
    pub drain_stdin: bool,
    /// 执行器侧记录的限制事件（例如 Job Object 报告的 MLE）。
    pub executor_limits: Vec<LimitEvent>,
    /// 启动延迟。
    pub startup_delay: Duration,
}

impl MockProgram {
    /// 编译成功：退出码 0，并在 `-o` 指定的路径创建可执行文件。
    pub fn compile_ok(spec: &ProcessSpec) -> Self {
        if let Some(pos) = spec.args.iter().position(|a| a == "-o")
            && let Some(out) = spec.args.get(pos + 1)
        {
            let _ = std::fs::write(out, b"MZ");
        }
        Self {
            exit_code: Some(0),
            ..Self::default()
        }
    }

    pub fn compile_fail(stderr: &str, code: i32) -> Self {
        Self {
            exit_code: Some(code),
            stderr: stderr.as_bytes().to_vec(),
            ..Self::default()
        }
    }

    pub fn compile_hang() -> Self {
        Self {
            hang: true,
            exit_code: Some(0),
            ..Self::default()
        }
    }

    pub fn runs(exit_code: i32, stdout: &str) -> Self {
        Self {
            exit_code: Some(exit_code),
            stdout: stdout.as_bytes().to_vec(),
            drain_stdin: true,
            ..Self::default()
        }
    }

    pub fn hangs_after(stdout: &[u8]) -> Self {
        Self {
            exit_code: Some(0),
            stdout: stdout.to_vec(),
            hang: true,
            drain_stdin: true,
            ..Self::default()
        }
    }
}

/// 按 `ProcessSpec` 决定程序行为；通常按 `program` 文件名区分 gcc 与学生程序。
pub type Script = Arc<dyn Fn(&ProcessSpec) -> MockProgram + Send + Sync>;

pub struct MockExecutor {
    script: Script,
    capabilities: ExecutorCapabilities,
    /// 收到的全部启动规格（按顺序），供测试断言环境块、cwd、内存限制。
    specs: Arc<Mutex<Vec<ProcessSpec>>>,
    /// 每个子进程实际读到的 stdin（按启动顺序）。
    received_stdin: Arc<Mutex<Vec<Vec<u8>>>>,
    spawn_error: Option<SpawnError>,
}

impl MockExecutor {
    pub fn new(script: impl Fn(&ProcessSpec) -> MockProgram + Send + Sync + 'static) -> Self {
        Self {
            script: Arc::new(script),
            capabilities: ExecutorCapabilities {
                memory_limit: false,
            },
            specs: Arc::new(Mutex::new(Vec::new())),
            received_stdin: Arc::new(Mutex::new(Vec::new())),
            spawn_error: None,
        }
    }

    /// 声明平台支持可靠内存限制（SRS 7.7：未声明时不得产生 MLE）。
    pub fn with_memory_limit(mut self) -> Self {
        self.capabilities.memory_limit = true;
        self
    }

    pub fn with_spawn_error(mut self, err: SpawnError) -> Self {
        self.spawn_error = Some(err);
        self
    }

    pub fn specs(&self) -> Vec<ProcessSpec> {
        self.specs.lock().unwrap().clone()
    }

    pub fn received_stdin(&self) -> Vec<Vec<u8>> {
        self.received_stdin.lock().unwrap().clone()
    }
}

#[async_trait]
impl ProcessExecutor for MockExecutor {
    fn capabilities(&self) -> ExecutorCapabilities {
        self.capabilities
    }

    async fn spawn(&self, spec: &ProcessSpec) -> Result<SpawnedProcess, SpawnError> {
        if let Some(err) = &self.spawn_error {
            return Err(match err {
                SpawnError::ProgramMissing(p) => SpawnError::ProgramMissing(p.clone()),
                SpawnError::SpawnFailed(m) => SpawnError::SpawnFailed(m.clone()),
            });
        }
        let program = (self.script)(spec);
        self.specs.lock().unwrap().push(spec.clone());

        let (stdin_client, mut stdin_child) = tokio::io::duplex(PIPE_BUF);
        let (stdout_client, stdout_child) = tokio::io::duplex(PIPE_BUF);
        let (stderr_client, stderr_child) = tokio::io::duplex(PIPE_BUF);
        let (tx, rx) = oneshot::channel();
        let cancel = CancellationToken::new();
        let task_cancel = cancel.clone();
        let received_stdin = self.received_stdin.clone();
        let spec_stdin_is_open = !matches!(spec.stdin, StdinMode::Closed);

        tokio::spawn(async move {
            if !program.startup_delay.is_zero() {
                tokio::time::sleep(program.startup_delay).await;
            }
            // stdin：`Closed` 表示执行器已给子进程一个立即 EOF 的 stdin（真实执行器不经过管道）；
            // 否则按脚本决定读或不读，并把实际收到的字节记录下来。
            let mut input = Vec::new();
            if program.drain_stdin && spec_stdin_is_open {
                let mut buf = [0u8; PIPE_BUF];
                loop {
                    tokio::select! {
                        _ = task_cancel.cancelled() => break,
                        r = stdin_child.read(&mut buf) => match r {
                            Ok(0) | Err(_) => break,
                            Ok(n) => input.extend_from_slice(&buf[..n]),
                        },
                    }
                }
                received_stdin.lock().unwrap().push(input);
            } else {
                drop(stdin_child);
            }

            let mut stdout_child = stdout_child;
            let mut stderr_child = stderr_child;
            if program.hang {
                let _ = pump(&mut stdout_child, &program.stdout, &task_cancel).await;
                task_cancel.cancelled().await;
            } else {
                let (a, b) = tokio::join!(
                    pump(&mut stdout_child, &program.stdout, &task_cancel),
                    pump(&mut stderr_child, &program.stderr, &task_cancel)
                );
                let _ = (a, b);
                drop(stdout_child);
                drop(stderr_child);
            }
            let _ = tx.send(ExitOutcome {
                exit_code: program.exit_code,
                limit_events: program.executor_limits,
            });
        });

        Ok(SpawnedProcess {
            stdin: Box::new(stdin_client),
            stdout: Box::new(stdout_client),
            stderr: Box::new(stderr_client),
            handle: Box::new(MockHandle {
                rx,
                outcome: None,
                cancel,
            }),
        })
    }
}

/// 把数据写进管道，直到写完或被取消；对端关闭视为写完。
async fn pump(stream: &mut DuplexStream, data: &[u8], cancel: &CancellationToken) {
    let mut sent = 0;
    while sent < data.len() {
        tokio::select! {
            _ = cancel.cancelled() => return,
            r = stream.write(&data[sent..]) => match r {
                Ok(0) | Err(_) => return,
                Ok(n) => sent += n,
            },
        }
    }
    let _ = stream.flush().await;
}

struct MockHandle {
    rx: oneshot::Receiver<ExitOutcome>,
    outcome: Option<ExitOutcome>,
    cancel: CancellationToken,
}

#[async_trait]
impl ProcessHandle for MockHandle {
    async fn wait(&mut self) -> ExitOutcome {
        if let Some(outcome) = &self.outcome {
            return outcome.clone();
        }
        let outcome = (&mut self.rx).await.unwrap_or(ExitOutcome {
            exit_code: None,
            limit_events: Vec::new(),
        });
        self.outcome = Some(outcome.clone());
        outcome
    }

    async fn terminate_tree(&mut self) {
        self.cancel.cancel();
    }

    fn peak_memory_bytes(&self) -> Option<u64> {
        None
    }
}

/// 按文件名分派：`gcc.exe` 走 `compile`，其它（学生程序）走 `run(第几次运行，从 1 起)`。
pub fn by_name(
    compile: impl Fn(&ProcessSpec) -> MockProgram + Send + Sync + 'static,
    run: impl Fn(usize) -> MockProgram + Send + Sync + 'static,
) -> impl Fn(&ProcessSpec) -> MockProgram + Send + Sync + 'static {
    let compile = Arc::new(compile);
    let run = Arc::new(run);
    let counter = Arc::new(Mutex::new(0usize));
    move |spec: &ProcessSpec| {
        let is_gcc = spec
            .program
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("gcc.exe"));
        if is_gcc {
            compile(spec)
        } else {
            let mut c = counter.lock().unwrap();
            *c += 1;
            let n = *c;
            drop(c);
            run(n)
        }
    }
}
