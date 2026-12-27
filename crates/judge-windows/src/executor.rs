//! [`ProcessExecutor`] 的 Windows 实现（架构 §11.2；TBD-03、TBD-13、TBD-15）。
//!
//! - `spawn`：Job → 管道 → `CreateProcessW`（见 [`crate::spawn`]），再把三路服务端管道端包成 tokio
//!   `NamedPipeServer`；`StdinMode::Closed` 时 stdin 是 `NUL`，写端直接给 `tokio::io::sink()`。
//! - `wait`：阻塞线程上 `WaitForSingleObject(INFINITE)`（放进 `spawn_blocking`，对 `select!` 可取消，
//!   结果缓存在句柄里）；启用内存上限时每 50 ms 收一次 Job 完成端口上的内存超限消息，收到即
//!   `TerminateJobObject` 并上报 MLE，进程退出后再补收一次（TBD-03，默认开启）。
//!   首次观察到超限的时刻记在句柄里：端口上的消息取走就没了，而 `wait` 会被上层 `select!` 反复取消重建。
//! - `terminate_tree`：`TerminateJobObject` + 阻塞线程上有上限地等待 Job 清空。
//! - stdin 关闭：tokio 对管道的 `poll_shutdown` 是空操作，所以 [`StdinWriter`] 用 `FlushFileBuffers`
//!   等子进程把数据读走，再关闭服务端句柄让子进程读到 EOF（否则子进程会永远挂在 `scanf` 上）。

use std::io;
use std::os::windows::io::AsRawHandle;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use judge_core::executor::{ExecutorCapabilities, ProcessHandle};
use judge_core::priority::LimitEvent;
use judge_core::protocol::LimitKind;
use judge_core::{ExitOutcome, ProcessExecutor, ProcessSpec, SpawnError, SpawnedProcess};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::task::JoinHandle;
use windows::Win32::Foundation::{HANDLE, STILL_ACTIVE};
use windows::Win32::Storage::FileSystem::FlushFileBuffers;
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};

use crate::handle::{OwnedHandle, describe_error, duplicate_raw};
use crate::job::{Job, TREE_EXIT_TIMEOUT, wait_blocking};
use crate::spawn;

/// 内存上限消息的轮询间隔（TBD-03）：消息有通知机制但没有可等待的句柄，仍需定时收。
const MEMORY_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Windows 执行器。线程安全，可被 `JudgeService` 反复调用；每次 `spawn` 新建一个 Job。
pub struct WindowsExecutor {
    memory_limit: bool,
    spawn_count: AtomicU64,
}

impl WindowsExecutor {
    /// 默认启用内存上限（TBD-03 阶段 0 实测结论：Job 提交内存上限 + 完成端口超限消息，见 [`Job`]）。
    #[must_use]
    pub fn new() -> Self {
        Self {
            memory_limit: true,
            spawn_count: AtomicU64::new(0),
        }
    }

    /// 是否把 `ProcessSpec::memory_limit_bytes` 映射到 Job 的提交内存上限并上报 MLE。
    #[must_use]
    pub fn with_memory_limit(mut self, enabled: bool) -> Self {
        self.memory_limit = enabled;
        self
    }

    /// 已启动的进程数（测试/诊断用）。
    pub fn spawn_count(&self) -> u64 {
        self.spawn_count.load(Ordering::Relaxed)
    }
}

impl Default for WindowsExecutor {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl ProcessExecutor for WindowsExecutor {
    fn capabilities(&self) -> ExecutorCapabilities {
        ExecutorCapabilities {
            memory_limit: self.memory_limit,
        }
    }

    async fn spawn(&self, spec: &ProcessSpec) -> Result<SpawnedProcess, SpawnError> {
        let memory_limit = if self.memory_limit {
            spec.memory_limit_bytes
        } else {
            None
        };
        let job = Job::create(memory_limit).map_err(SpawnError::SpawnFailed)?;
        let child = spawn::spawn(spec, &job)?;
        self.spawn_count.fetch_add(1, Ordering::Relaxed);

        let stdin: Box<dyn AsyncWrite + Unpin + Send> = match child.stdin_server {
            Some(server) => Box::new(StdinWriter::new(wrap_server(server).await?)),
            None => Box::new(tokio::io::sink()),
        };
        let stdout: Box<dyn AsyncRead + Unpin + Send> =
            Box::new(wrap_server(child.stdout_server).await?);
        let stderr: Box<dyn AsyncRead + Unpin + Send> =
            Box::new(wrap_server(child.stderr_server).await?);

        Ok(SpawnedProcess {
            stdin,
            stdout,
            stderr,
            handle: Box::new(WindowsProcess {
                process: child.process,
                job,
                started: Instant::now(),
                waiter: None,
                outcome: None,
                memory_exceeded_at: None,
            }),
        })
    }
}

/// 把 overlapped 服务端句柄交给 tokio 并完成连接（客户端端早在 `CreateFileW` 时就已连上，
/// 所以这里的 `ConnectNamedPipe` 立即返回）。
async fn wrap_server(server: OwnedHandle) -> Result<NamedPipeServer, SpawnError> {
    // SAFETY: 句柄以 `FILE_FLAG_OVERLAPPED` 创建、只有我们一个所有者，且当前在 tokio 运行时内。
    let pipe = unsafe { NamedPipeServer::from_raw_handle(server.into_raw().0) }
        .map_err(|e| SpawnError::SpawnFailed(format!("注册命名管道失败: {e}")))?;
    pipe.connect()
        .await
        .map_err(|e| SpawnError::SpawnFailed(format!("连接命名管道失败: {e}")))?;
    Ok(pipe)
}

/// 带「刷新 + 断开」语义的 stdin 写端。
struct StdinWriter {
    pipe: Option<NamedPipeServer>,
    closing: Option<JoinHandle<()>>,
}

impl StdinWriter {
    fn new(pipe: NamedPipeServer) -> Self {
        Self {
            pipe: Some(pipe),
            closing: None,
        }
    }
}

impl AsyncWrite for StdinWriter {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        match this.pipe.as_mut() {
            Some(pipe) if this.closing.is_none() => Pin::new(pipe).poll_write(cx, buf),
            _ => Poll::Ready(Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "stdin 已关闭",
            ))),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        match this.pipe.as_mut() {
            Some(pipe) => Pin::new(pipe).poll_flush(cx),
            None => Poll::Ready(Ok(())),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if this.closing.is_none() {
            let Some(pipe) = this.pipe.as_ref() else {
                return Poll::Ready(Ok(()));
            };
            let dup = match duplicate_raw(HANDLE(pipe.as_raw_handle())) {
                Ok(dup) => dup,
                Err(err) => {
                    this.pipe = None;
                    return Poll::Ready(Err(io::Error::other(describe_error(
                        "DuplicateHandle",
                        &err,
                    ))));
                }
            };
            this.closing = Some(tokio::task::spawn_blocking(move || {
                // 阻塞到子进程把数据读走（或管道断开）；用副本，阻塞线程不依赖 tokio 对象的生存期。
                unsafe {
                    let _ = FlushFileBuffers(dup.raw());
                }
                drop(dup);
            }));
        }
        let Some(closing) = this.closing.as_mut() else {
            return Poll::Pending;
        };
        match Pin::new(closing).poll(cx) {
            Poll::Ready(_) => {
                // 刷新完成后数据已被子进程读走，此时关闭服务端句柄：子进程下一次 ReadFile 得到
                // ERROR_BROKEN_PIPE（CRT 视为 EOF）。注意不能用 DisconnectNamedPipe —— 那会让子进程
                // 得到 ERROR_PIPE_NOT_CONNECTED，`sort`/`scanf` 会当成读错误而不是 EOF（实测）。
                drop(this.pipe.take());
                Poll::Ready(Ok(()))
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

/// 一个被启动的进程树（主进程句柄 + Job）。
pub struct WindowsProcess {
    process: OwnedHandle,
    job: Job,
    started: Instant,
    waiter: Option<JoinHandle<()>>,
    outcome: Option<ExitOutcome>,
    /// 首次观察到内存超限消息的时刻（ms）。完成端口上的消息只能取走一次，而 `wait` 会被上层
    /// `select!` 取消后重新调用，所以必须记在句柄里而不是局部变量里（TBD-03）。
    memory_exceeded_at: Option<u64>,
}

#[async_trait]
impl ProcessHandle for WindowsProcess {
    async fn wait(&mut self) -> ExitOutcome {
        if let Some(outcome) = &self.outcome {
            return outcome.clone();
        }
        if self.waiter.is_none() {
            let process = match self.process.duplicate() {
                Ok(handle) => handle,
                Err(err) => {
                    return self.cache_internal_error(&describe_error("DuplicateHandle", &err));
                }
            };
            self.waiter = Some(tokio::task::spawn_blocking(move || {
                unsafe {
                    WaitForSingleObject(process.raw(), INFINITE);
                }
                drop(process);
            }));
        }

        let mut joined = false;
        {
            let Self {
                job,
                waiter,
                started,
                memory_exceeded_at,
                ..
            } = self;
            let waiter = waiter.as_mut().expect("等待任务已启动");
            loop {
                let exited = tokio::select! {
                    biased;
                    _ = &mut *waiter => true,
                    () = tokio::time::sleep(MEMORY_POLL_INTERVAL) => false,
                };
                if exited {
                    joined = true;
                    break;
                }
                if memory_exceeded_at.is_none() && job.take_memory_violation() {
                    *memory_exceeded_at = Some(elapsed_ms(*started));
                    if let Err(detail) = job.terminate() {
                        tracing::warn!(%detail, "内存超限后 TerminateJobObject 失败");
                    }
                    // 进程随即退出，不在本轮等它：等待期间若被上层取消，记下的时刻仍会保留，
                    // 下一轮调用按它给出 MLE。
                    break;
                }
            }
        }
        if joined {
            self.waiter = None;
        } else if let Some(waiter) = self.waiter.take() {
            // 被我们终止的进程马上退出，这里只是收下阻塞线程的结果。
            let _ = waiter.await;
        }
        // 进程可能在两次轮询之间就触发上限并退出：退出后再收一次消息，时间按进程结束算。
        if self.memory_exceeded_at.is_none() && self.job.take_memory_violation() {
            self.memory_exceeded_at = Some(elapsed_ms(self.started));
        }

        let exit_code = self.exit_code();
        let limit_events = self
            .memory_exceeded_at
            .map(|at_ms| {
                vec![LimitEvent {
                    kind: LimitKind::Mle,
                    at_ms,
                    channel: None,
                }]
            })
            .unwrap_or_default();
        let outcome = ExitOutcome {
            exit_code,
            limit_events,
        };
        self.outcome = Some(outcome.clone());
        outcome
    }

    async fn terminate_tree(&mut self) {
        if let Err(detail) = self.job.terminate() {
            tracing::warn!(%detail, "TerminateJobObject 失败");
        }
        match self.job.duplicate_handle() {
            Ok(job) => {
                let empty = tokio::task::spawn_blocking(move || {
                    wait_blocking(job.raw(), TREE_EXIT_TIMEOUT)
                })
                .await
                .unwrap_or(false);
                if !empty {
                    tracing::warn!(active = ?self.job.active_processes(), "Job 未在限时内清空");
                }
            }
            Err(err) => tracing::warn!("{}", describe_error("DuplicateHandle", &err)),
        }
    }

    fn peak_memory_bytes(&self) -> Option<u64> {
        self.job.peak_process_memory()
    }
}

impl WindowsProcess {
    /// 已退出时返回退出码（NTSTATUS 以负数 i32 保留），仍在运行返回 `None`。
    fn exit_code(&self) -> Option<i32> {
        let mut code = 0u32;
        unsafe { GetExitCodeProcess(self.process.raw(), &mut code) }.ok()?;
        if i32::try_from(code).is_ok_and(|c| c == STILL_ACTIVE.0) {
            return None;
        }
        Some(code.cast_signed())
    }

    fn cache_internal_error(&mut self, detail: &str) -> ExitOutcome {
        tracing::error!(%detail, "执行器内部错误");
        let outcome = ExitOutcome {
            exit_code: None,
            limit_events: Vec::new(),
        };
        self.outcome = Some(outcome.clone());
        outcome
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}
