//! 测试用 `MockExecutor`（从 `judge-core/tests/common` 精简）：用 `tokio::io::duplex` 模拟
//! 三路管道与进程生命周期，让 application 的判题链路在没有真实工具链时也能被验证。
#![allow(dead_code)]
// `tokio::select!` 里 `_ = future => { ... }` 是标准写法。
#![allow(clippy::ignored_unit_patterns)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use judge_core::executor::{
    ExecutorCapabilities, ExitOutcome, ProcessExecutor, ProcessHandle, ProcessSpec, SpawnedProcess,
    StdinMode,
};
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
    /// 不主动退出，直到被执行器终止（用于 TLE / 取消）。
    pub hang: bool,
    /// 是否读取 stdin；`false` 表示程序从不读输入。
    pub drain_stdin: bool,
    /// 读完 stdin 后按输入计算 stdout（模拟真正解题的程序）；优先于 `stdout`。
    pub compute: Option<Compute>,
    /// `terminate_tree` 不生效：用来把任务稳定地停在 `Cancelling`（直到看门狗强制收尾）。
    pub ignore_cancel: bool,
}

/// 由 stdin 字节算出 stdout 文本。
pub type Compute = Arc<dyn Fn(&[u8]) -> String + Send + Sync>;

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

    pub fn runs(exit_code: i32, stdout: &str) -> Self {
        Self {
            exit_code: Some(exit_code),
            stdout: stdout.as_bytes().to_vec(),
            drain_stdin: true,
            ..Self::default()
        }
    }

    /// 读完全部 stdin 后以退出码 0 输出 `compute(stdin)`。
    pub fn computed(compute: impl Fn(&[u8]) -> String + Send + Sync + 'static) -> Self {
        Self {
            exit_code: Some(0),
            drain_stdin: true,
            compute: Some(Arc::new(compute)),
            ..Self::default()
        }
    }

    /// 读完 stdin 后挂起不退出，直到被执行器终止。
    pub fn hangs() -> Self {
        Self {
            exit_code: Some(0),
            hang: true,
            drain_stdin: true,
            ..Self::default()
        }
    }

    /// 同 [`Self::hangs`]，且无视终止请求：任务只能等看门狗强制收尾。
    pub fn hangs_ignoring_cancel() -> Self {
        Self {
            ignore_cancel: true,
            ..Self::hangs()
        }
    }
}

/// 按 `ProcessSpec` 决定程序行为；通常按 `program` 文件名区分 gcc 与学生程序。
pub type Script = Arc<dyn Fn(&ProcessSpec) -> MockProgram + Send + Sync>;

#[derive(Clone)]
pub struct MockExecutor {
    script: Script,
    /// 收到的全部启动规格（按顺序），供测试断言内存限制注入。
    specs: Arc<Mutex<Vec<ProcessSpec>>>,
}

impl MockExecutor {
    pub fn new(script: impl Fn(&ProcessSpec) -> MockProgram + Send + Sync + 'static) -> Self {
        Self {
            script: Arc::new(script),
            specs: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn specs(&self) -> Vec<ProcessSpec> {
        self.specs.lock().expect("specs 锁被毒化").clone()
    }
}

#[async_trait]
impl ProcessExecutor for MockExecutor {
    fn capabilities(&self) -> ExecutorCapabilities {
        ExecutorCapabilities { memory_limit: true }
    }

    async fn spawn(
        &self,
        spec: &ProcessSpec,
    ) -> Result<SpawnedProcess, judge_core::executor::SpawnError> {
        let program = (self.script)(spec);
        self.specs
            .lock()
            .expect("specs 锁被毒化")
            .push(spec.clone());

        let (stdin_client, mut stdin_child) = tokio::io::duplex(PIPE_BUF);
        let (stdout_client, mut stdout_child) = tokio::io::duplex(PIPE_BUF);
        let (stderr_client, mut stderr_child) = tokio::io::duplex(PIPE_BUF);
        let (tx, rx) = oneshot::channel();
        let cancel = CancellationToken::new();
        let task_cancel = cancel.clone();
        let ignores_cancel = program.ignore_cancel;
        let stdin_is_open = !matches!(spec.stdin, StdinMode::Closed);

        tokio::spawn(async move {
            let mut input = Vec::new();
            if program.drain_stdin && stdin_is_open {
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
            } else {
                drop(stdin_child);
            }

            let stdout = match &program.compute {
                Some(compute) => compute(&input).into_bytes(),
                None => program.stdout.clone(),
            };
            if program.hang {
                let _ = pump(&mut stdout_child, &stdout, &task_cancel).await;
                drop(stdout_child);
                drop(stderr_child);
                task_cancel.cancelled().await;
            } else {
                let (a, b) = tokio::join!(
                    pump(&mut stdout_child, &stdout, &task_cancel),
                    pump(&mut stderr_child, &program.stderr, &task_cancel)
                );
                let _ = (a, b);
                drop(stdout_child);
                drop(stderr_child);
            }
            let _ = tx.send(ExitOutcome {
                exit_code: program.exit_code,
                limit_events: Vec::new(),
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
                ignores_cancel,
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
    ignores_cancel: bool,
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
        if !self.ignores_cancel {
            self.cancel.cancel();
        }
    }

    fn peak_memory_bytes(&self) -> Option<u64> {
        None
    }
}

/// 定位真实工具链：`CLEARNER_TOOLCHAIN_DIR` 优先，否则仓库根的 `.toolchain/ucrt64`。
/// 找不到时返回 `None`，调用方打印「跳过不等于通过」后直接返回。
pub fn real_toolchain_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(application::toolchain::TOOLCHAIN_ENV) {
        let dir = PathBuf::from(dir);
        return application::toolchain::looks_like_toolchain(&dir).then_some(dir);
    }
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = repo.join(".toolchain").join("ucrt64");
    application::toolchain::looks_like_toolchain(&dir).then_some(dir)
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
            let mut c = counter.lock().expect("counter 锁被毒化");
            *c += 1;
            let n = *c;
            drop(c);
            run(n)
        }
    }
}
