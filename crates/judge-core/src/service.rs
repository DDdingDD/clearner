//! `JudgeService`：一次判题任务的完整流程（架构 10.2–10.5）。
//!
//! ```text
//! 校验请求 → 任务目录 → 编译（10 s）→ CE / COMPILE_TIMEOUT / SYSTEM_ERROR 分类
//! → 逐用例运行（2 s，stdout+stderr 1 MiB）→ RUN 全跑 / SUBMIT 首败即停 → 清理 → JudgeReport
//! ```
//!
//! 关键约束：
//! - 判题源码**只来自请求字节**（ADR-017），写到 `<temp_root>/<task_id>/main.c`；
//! - 编译/运行用绝对路径，环境块从零构造；学生程序环境**不含 PATH**（ADR-016）；
//! - 所有终态走同一条清理路径；`SYSTEM_ERROR` 必带 `systemErrorCode`；
//! - 每一步都响应取消与任务总墙钟（60 s），进程树由执行器保证被终止。
//!
//! 实现说明：`tokio::select!` 的分支处理器在其它分支的 future 仍存活时执行，因此处理器里
//! **只改状态**，`terminate_tree()` 等需要 `&mut handle` 的调用一律放到 `select!` 之后。

// `tokio::select!` 里 `_ = future => { ... }` 是标准写法，不改成 `() = ...`。
#![allow(clippy::ignored_unit_patterns)]

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::io::{AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use crate::diagnostics;
use crate::error::{OperationError, OperationErrorCode, SystemErrorCode};
use crate::executor::{ExitOutcome, ProcessExecutor, ProcessSpec, SpawnError, StdinMode};
use crate::feedback::{self, HintContext};
use crate::normalize;
use crate::priority::{self, CaseObservation, LimitEvent};
use crate::protocol::{
    CaseResult, CaseStatus, CompileDiagnostic, JudgeEvent, JudgeMode, JudgeReport, JudgeRequest,
    JudgeStage, LimitKind, OutputChannel, PROTOCOL_VERSION, TaskStatus, TestCase,
};

/// 冻结的编译参数（阶段 0 实测后确定，见 docs/phase-0-report.md）：
/// `-std=c17` 严格模式；`-O0` 便于报错定位；`-static` 让学生 exe 只依赖 UCRT，无需工具链 DLL；
/// `-D__USE_MINGW_ANSI_STDIO=1` 让 printf/scanf 走 mingw 的 C99 实现 —— ucrt64 默认的 UCRT
/// `printf` 把 `long double` 当成 `double`，`%Lf` 输出全 0（TBD-02 实测）。
pub const DEFAULT_COMPILE_FLAGS: &[&str] = &[
    "-std=c17",
    "-O0",
    "-Wall",
    "-Wextra",
    "-static-libgcc",
    "-static",
    "-D__USE_MINGW_ANSI_STDIO=1",
    "-fmessage-length=0",
    "-fdiagnostics-color=never",
];

/// 源码文件名（SRS 7.8：诊断中的源文件恒为 `main.c`）。
pub const SOURCE_FILE_NAME: &str = "main.c";
/// 学生程序文件名。
pub const EXE_FILE_NAME: &str = "main.exe";

/// 读取管道的块大小。
const READ_CHUNK: usize = 16 * 1024;
/// 写 stdin 的块大小。
const WRITE_CHUNK: usize = 64 * 1024;
/// 进程退出后继续排空管道的上限（防止孙进程持有管道写端导致永不 EOF）。
const DRAIN_GRACE: Duration = Duration::from_secs(1);
/// 调用 `terminate_tree` 后等待进程树退出的上限；超时视为执行器故障 → `SYSTEM_ERROR`。
const TERMINATE_GRACE: Duration = Duration::from_secs(3);
/// 清理任务目录的重试间隔；总时限由 `cleanup_timeout` 控制（JDG-011）。
const CLEANUP_RETRY_DELAY: Duration = Duration::from_millis(50);

// ------------------------------------------------------------------ 配置

/// 工具链位置与参数；由桌面端按安装目录构造，不从 PATH 发现编译器。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolchainConfig {
    pub compiler: PathBuf,
    /// gcc 同目录的 `bin/`：编译期 cc1 依赖的 DLL 在这里，需要放进编译子进程的 PATH。
    pub bin_dir: PathBuf,
    pub flags: Vec<String>,
    /// 学生程序运行所需的最小环境（通常是 `SYSTEMROOT`、`WINDIR`）。
    pub base_env: Vec<(String, String)>,
}

impl ToolchainConfig {
    pub fn new(compiler: PathBuf, flags: Vec<String>, base_env: Vec<(String, String)>) -> Self {
        let bin_dir = compiler
            .parent()
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
        Self {
            compiler,
            bin_dir,
            flags,
            base_env,
        }
    }

    /// 默认参数 + 给定基础环境。
    #[must_use]
    pub fn with_default_flags(compiler: PathBuf, base_env: Vec<(String, String)>) -> Self {
        Self::new(
            compiler,
            DEFAULT_COMPILE_FLAGS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            base_env,
        )
    }

    /// 编译命令行：`gcc <flags> -o <exe> <source>`（全部绝对路径）。
    pub fn compile_command(&self, source: &Path, output: &Path) -> (PathBuf, Vec<String>) {
        let mut args = self.flags.clone();
        args.push("-o".to_string());
        args.push(output.to_string_lossy().into_owned());
        args.push(source.to_string_lossy().into_owned());
        (self.compiler.clone(), args)
    }

    /// 编译子进程环境：基础环境 + 工具链 `bin` 的 PATH + 任务 tmp + 英文诊断。
    pub fn compile_env(&self, task_tmp: &Path) -> Vec<(String, String)> {
        let mut env = self.base_env.clone();
        env.push((
            "PATH".to_string(),
            self.bin_dir.to_string_lossy().into_owned(),
        ));
        env.push(("TEMP".to_string(), task_tmp.to_string_lossy().into_owned()));
        env.push(("TMP".to_string(), task_tmp.to_string_lossy().into_owned()));
        env.push(("LC_ALL".to_string(), "C".to_string()));
        env.push(("LANG".to_string(), "C".to_string()));
        env
    }

    /// 学生程序环境：**只有**基础环境，没有 PATH、没有 TEMP。
    pub fn runtime_env(&self) -> Vec<(String, String)> {
        self.base_env.clone()
    }
}

// ------------------------------------------------------------------ 事件接收方

/// 事件接收方。桌面端用 channel/send 实现；测试与 CLI 用 `EventCollector`。
pub trait EventSink: Send + Sync {
    fn emit(&self, event: &JudgeEvent);
}

impl<F: Fn(&JudgeEvent) + Send + Sync> EventSink for F {
    fn emit(&self, event: &JudgeEvent) {
        self(event);
    }
}

/// 把事件收集到内存（测试 / CLI `--events` 用）。
#[derive(Debug, Default, Clone)]
pub struct EventCollector {
    events: Arc<Mutex<Vec<JudgeEvent>>>,
}

impl EventCollector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn into_events(self) -> Vec<JudgeEvent> {
        self.events.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

impl EventSink for EventCollector {
    fn emit(&self, event: &JudgeEvent) {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(event.clone());
        }
    }
}

/// 什么都不做。
pub struct NoopSink;
impl EventSink for NoopSink {
    fn emit(&self, _event: &JudgeEvent) {}
}

// ------------------------------------------------------------------ 服务

/// 判题服务。
pub struct JudgeService {
    executor: Arc<dyn ProcessExecutor>,
    toolchain: ToolchainConfig,
    temp_root: PathBuf,
    cleanup_timeout: Duration,
}

impl JudgeService {
    pub fn new(
        executor: Arc<dyn ProcessExecutor>,
        toolchain: ToolchainConfig,
        temp_root: PathBuf,
    ) -> Self {
        Self {
            executor,
            toolchain,
            temp_root,
            cleanup_timeout: Duration::from_secs(5),
        }
    }

    pub fn toolchain(&self) -> &ToolchainConfig {
        &self.toolchain
    }

    pub fn temp_root(&self) -> &Path {
        &self.temp_root
    }

    /// 执行一次判题。
    ///
    /// 返回 `Err(OperationError)` 只发生在**进入判题之前**（协议版本、源码超限、内容损坏、taskId 非法）；
    /// 一旦进入判题，所有结论 —— 包括 `SYSTEM_ERROR` —— 都通过 `JudgeReport.status` 表达（SRS 7.9）。
    pub async fn run(
        &self,
        request: &JudgeRequest,
        cancel: CancellationToken,
        sink: &dyn EventSink,
    ) -> Result<JudgeReport, OperationError> {
        validate(request)?;
        let started = Instant::now();
        let task_deadline = started + request.limits.task_timeout;
        let mut seq = Sequence::default();
        let mut report = ReportBuilder::new(request, now_rfc3339());

        sink.emit(&JudgeEvent::JudgeStarted {
            task_id: request.task_id.clone(),
            sequence: seq.next(),
            mode: request.mode,
        });
        sink.emit(&JudgeEvent::JudgeStageChanged {
            task_id: request.task_id.clone(),
            sequence: seq.next(),
            stage: JudgeStage::Saving,
        });

        let (guard, mut status, mut system_error) =
            match TaskDir::create(&self.temp_root, &request.task_id) {
                Ok(guard) => {
                    let dirs = guard.dirs();
                    let (status, system_error) = self
                        .judge(
                            request,
                            &dirs,
                            task_deadline,
                            &cancel,
                            &mut report,
                            &mut seq,
                            sink,
                        )
                        .await;
                    (Some(guard), status, system_error)
                }
                Err(err) => (
                    None,
                    TaskStatus::SystemError,
                    Some((
                        SystemErrorCode::InternalError,
                        format!("创建任务目录失败: {err}"),
                    )),
                ),
            };

        // 统一清理（架构 10.5）：非系统错误路径带重试异步删除，失败 → CLEANUP_TIMEOUT；
        // 已是系统错误时保留原错误码，交给 Drop 同步兜底删除。建目录失败没有 guard，仍走公共终结事件。
        if let Some(guard) = guard {
            if matches!(status, TaskStatus::SystemError) {
                drop(guard);
            } else {
                match guard.cleanup(self.cleanup_timeout).await {
                    Ok(()) => {}
                    Err(err) => {
                        status = TaskStatus::SystemError;
                        system_error = Some((
                            SystemErrorCode::CleanupTimeout,
                            format!("清理任务目录失败: {err}"),
                        ));
                    }
                }
            }
        }
        if let Some((code, message)) = &system_error {
            sink.emit(&JudgeEvent::JudgeFailed {
                task_id: request.task_id.clone(),
                sequence: seq.next(),
                system_error_code: *code,
                message: message.clone(),
            });
        }
        let final_report = report.finish(status, system_error, started);
        sink.emit(&JudgeEvent::JudgeFinished {
            task_id: request.task_id.clone(),
            sequence: seq.next(),
            final_report: final_report.clone(),
        });
        Ok(final_report)
    }

    /// 编译 + 运行用例；返回 `(任务级状态, 系统错误)`。
    #[allow(clippy::too_many_lines, clippy::too_many_arguments)]
    async fn judge(
        &self,
        request: &JudgeRequest,
        dirs: &TaskDirs,
        task_deadline: Instant,
        cancel: &CancellationToken,
        report: &mut ReportBuilder,
        seq: &mut Sequence,
        sink: &dyn EventSink,
    ) -> (TaskStatus, Option<(SystemErrorCode, String)>) {
        if let Err(err) = write_source(dirs, &request.source) {
            return (
                TaskStatus::SystemError,
                Some((
                    SystemErrorCode::DiskFull,
                    format!("写入任务目录失败: {err}"),
                )),
            );
        }
        // 编译器缺失：不是学生错误（SRS 7.6 `SYSTEM_ERROR` 定义）。
        if !self.toolchain.compiler.is_file() {
            return (
                TaskStatus::SystemError,
                Some((
                    SystemErrorCode::ToolchainUnavailable,
                    format!("编译器不存在: {}", self.toolchain.compiler.display()),
                )),
            );
        }
        sink.emit(&JudgeEvent::JudgeStageChanged {
            task_id: request.task_id.clone(),
            sequence: seq.next(),
            stage: JudgeStage::Compiling,
        });
        match self
            .compile(request, dirs, task_deadline, cancel, report)
            .await
        {
            CompileOutcome::Ok => {}
            CompileOutcome::Cancelled => return (TaskStatus::Cancelled, None),
            CompileOutcome::CompileTimeout => return (TaskStatus::CompileTimeout, None),
            CompileOutcome::CompileError => return (TaskStatus::Ce, None),
            CompileOutcome::System(code, message) => {
                return (TaskStatus::SystemError, Some((code, message)));
            }
        }

        sink.emit(&JudgeEvent::JudgeStageChanged {
            task_id: request.task_id.clone(),
            sequence: seq.next(),
            stage: JudgeStage::Running,
        });
        let cases = request.selected_cases();
        let mut interrupt: Option<Interrupt> = None;
        for case in &cases {
            match self
                .run_case(request, case, dirs, task_deadline, cancel)
                .await
            {
                Ok(result) => {
                    sink.emit(&JudgeEvent::CaseFinished {
                        task_id: request.task_id.clone(),
                        sequence: seq.next(),
                        case_result: result.clone(),
                    });
                    let stop = request.mode == JudgeMode::Submit && result.status.is_failure();
                    report.case_results.push(result);
                    if stop {
                        break;
                    }
                }
                Err(i) => {
                    interrupt = Some(i);
                    break;
                }
            }
        }
        match interrupt {
            None => (
                priority::aggregate_task(&report.case_results, request.mode),
                None,
            ),
            Some(Interrupt::Cancelled) => (TaskStatus::Cancelled, None),
            Some(Interrupt::TaskDeadline) => (
                TaskStatus::SystemError,
                Some((
                    SystemErrorCode::TaskDeadlineExceeded,
                    format!(
                        "判题超过任务总时长上限 {} ms",
                        request.limits.task_timeout.as_millis()
                    ),
                )),
            ),
            Some(Interrupt::System(code, message)) => {
                (TaskStatus::SystemError, Some((code, message)))
            }
        }
    }

    /// 编译阶段。诊断最多保留 `diagnostics_limit_bytes` 字节，超出置 truncated 并保留原始字节数。
    #[allow(clippy::too_many_lines)]
    async fn compile(
        &self,
        request: &JudgeRequest,
        dirs: &TaskDirs,
        task_deadline: Instant,
        cancel: &CancellationToken,
        report: &mut ReportBuilder,
    ) -> CompileOutcome {
        let (program, args) = self.toolchain.compile_command(&dirs.source, &dirs.exe);
        let spec = ProcessSpec {
            program,
            args,
            cwd: dirs.root.clone(),
            env: self.toolchain.compile_env(&dirs.tmp),
            stdin: StdinMode::Closed,
            memory_limit_bytes: None,
            label: format!("{}-compile", request.task_id),
        };
        let mut proc = match self.executor.spawn(&spec).await {
            Ok(p) => p,
            Err(SpawnError::ProgramMissing(path)) => {
                return CompileOutcome::System(
                    SystemErrorCode::ToolchainUnavailable,
                    format!("无法启动编译器（不存在）: {}", path.display()),
                );
            }
            Err(SpawnError::SpawnFailed(message)) => {
                return CompileOutcome::System(
                    SystemErrorCode::ToolchainUnavailable,
                    format!("无法启动编译器: {message}"),
                );
            }
        };
        let compile_deadline = Instant::now() + request.limits.compile_timeout;
        let mut stderr = CappedBuffer::new(request.limits.diagnostics_limit_bytes);
        let mut stdout = CappedBuffer::new(request.limits.diagnostics_limit_bytes);
        let mut chunk_out = vec![0u8; READ_CHUNK];
        let mut chunk_err = vec![0u8; READ_CHUNK];
        let mut outcome: Option<ExitOutcome> = None;
        let mut timed_out = false;
        let mut cancelled = false;
        let mut deadline_hit = false;
        let mut terminate_deadline: Option<Instant> = None;
        let mut drain_deadline: Option<Instant> = None;

        loop {
            let exit_known = outcome.is_some();
            let stopping = cancelled || timed_out || deadline_hit;
            // 已知退出结果后：正在终止、两路都已 EOF、或排空宽限期已到 → 结束循环
            if exit_known
                && (stopping
                    || (stderr.is_eof() && stdout.is_eof())
                    || drain_deadline.is_some_and(|d| Instant::now() >= d))
            {
                break;
            }
            // terminate_tree 之后仍有进程不退出（执行器故障）→ 结束循环，交给上层报 SYSTEM_ERROR
            if terminate_deadline.is_some_and(|d| Instant::now() >= d) {
                break;
            }
            // 退出已知但管道未 EOF 时最多再等 DRAIN_GRACE；此时 drain_deadline 必已设置
            let drain_until = drain_deadline.map_or(
                tokio::time::Instant::from_std(task_deadline),
                tokio::time::Instant::from_std,
            );
            // terminate_tree 之后仍有进程不退出时也不能只等 wait()，否则这个期限永远无法触发。
            let terminate_until = terminate_deadline.map_or(
                tokio::time::Instant::from_std(task_deadline),
                tokio::time::Instant::from_std,
            );
            tokio::select! {
                biased;
                _ = cancel.cancelled(), if !stopping => {
                    cancelled = true;
                }
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(task_deadline)), if !stopping => {
                    deadline_hit = true;
                }
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(compile_deadline)), if !exit_known && !stopping => {
                    timed_out = true;
                }
                read = proc.stdout.read(&mut chunk_out), if !stdout.is_eof() && !stopping => {
                    match read {
                        Ok(0) => stdout.set_eof(),
                        Ok(n) => stdout.extend(&chunk_out[..n]),
                        Err(err) if is_pipe_closed(&err) => stdout.set_eof(),
                        Err(err) => return CompileOutcome::System(SystemErrorCode::InternalError, format!("读取编译器 stdout 失败: {err}")),
                    }
                }
                read = proc.stderr.read(&mut chunk_err), if !stderr.is_eof() && !stopping => {
                    match read {
                        Ok(0) => stderr.set_eof(),
                        Ok(n) => stderr.extend(&chunk_err[..n]),
                        Err(err) if is_pipe_closed(&err) => stderr.set_eof(),
                        Err(err) => return CompileOutcome::System(SystemErrorCode::InternalError, format!("读取编译器 stderr 失败: {err}")),
                    }
                }
                exit = proc.handle.wait(), if !exit_known => {
                    outcome = Some(exit);
                }
                _ = tokio::time::sleep_until(terminate_until), if stopping && !exit_known => {
                    break;
                }
                _ = tokio::time::sleep_until(drain_until), if exit_known && !stopping => {
                    break;
                }
            }
            // 状态变化后的动作统一放在 select! 之外（其它分支的 future 仍借着 proc）。
            if (cancelled || timed_out || deadline_hit) && terminate_deadline.is_none() {
                proc.handle.terminate_tree().await;
                terminate_deadline = Some(Instant::now() + TERMINATE_GRACE);
            }
            if outcome.is_some() && terminate_deadline.is_none() && drain_deadline.is_none() {
                drain_deadline = Some(Instant::now() + DRAIN_GRACE);
            }
        }
        proc.handle.terminate_tree().await;

        let Some(exit) = outcome else {
            return CompileOutcome::System(
                SystemErrorCode::InternalError,
                "编译进程终止后未返回退出结果".to_string(),
            );
        };
        if cancelled {
            return CompileOutcome::Cancelled;
        }
        if deadline_hit {
            return CompileOutcome::System(
                SystemErrorCode::TaskDeadlineExceeded,
                "编译阶段超过任务总时长上限".to_string(),
            );
        }
        if timed_out {
            report.compile_diagnostics_original_bytes = stderr.total_bytes;
            return CompileOutcome::CompileTimeout;
        }
        report.compile_exit_code = exit.exit_code;
        report.compile_diagnostics_original_bytes = stderr.total_bytes;
        report.compile_diagnostics_truncated = stderr.truncated();
        let text = stderr.text();
        let parsed = diagnostics::parse(&text, SOURCE_FILE_NAME);
        let student_error = parsed.is_student_compile_error();
        let compiler_ice = parsed.has_internal_compiler_error;
        let parsed_diagnostics_is_empty = parsed.diagnostics.is_empty();
        report.compile_diagnostics = with_explanations(parsed.diagnostics);
        match exit.exit_code {
            Some(0) if dirs.exe.is_file() => CompileOutcome::Ok,
            Some(0) => CompileOutcome::System(
                SystemErrorCode::InternalError,
                "编译器返回 0 但未生成可执行文件".to_string(),
            ),
            Some(code) => {
                if compiler_ice {
                    return CompileOutcome::System(
                        SystemErrorCode::InternalError,
                        format!("GCC 内部错误（ICE），退出码 {code}；这不是学生代码的问题"),
                    );
                }
                if student_error {
                    return CompileOutcome::CompileError;
                }
                // 没有指向 main.c 的错误：不是学生代码的问题。gcc 在 cc1 无法启动时会**静默**退出 1，
                // 所以「失败却没有任何诊断」一律按工具链不可用处理；其它情况（如 ld 打不开输出文件）归内部错误。
                let toolchain_markers =
                    diagnostics::looks_like_toolchain_failure(&text, &stdout.text());
                let sub = if parsed_diagnostics_is_empty || toolchain_markers {
                    SystemErrorCode::ToolchainUnavailable
                } else {
                    SystemErrorCode::InternalError
                };
                // TBD-12（D33，方案 A）：不改上述状态分类，只把实测的 MSYS2 ANSI 路径失败
                // 写成可操作的诊断；普通工具链故障仍用原 message。
                let message = if diagnostics::looks_like_ansi_path_failure(&text, &stdout.text()) {
                    format!(
                        "编译器退出码 {code}，但没有指向 {SOURCE_FILE_NAME} 的错误诊断；若安装目录 / 数据目录含当前系统 ANSI 代码页无法表示的字符，这是 TBD-12 的已知限制（MSYS2 的 as / ld 无法处理这类路径）。请使用纯 ASCII 的 Windows 用户名和安装路径，或把系统区域设置改为中文（简体，中国）；修复指引见设置 → 工具链。编译器输出: {}",
                        preview(&text)
                    )
                } else {
                    format!(
                        "编译器退出码 {code}，但没有指向 {SOURCE_FILE_NAME} 的错误诊断: {}",
                        preview(&text)
                    )
                };
                CompileOutcome::System(sub, message)
            }
            None => CompileOutcome::System(
                SystemErrorCode::InternalError,
                "未取得编译器退出码".to_string(),
            ),
        }
    }

    /// 运行单个用例。返回 `Err` 表示整个任务被中断（取消 / 总墙钟 / 系统错误）。
    #[allow(clippy::too_many_lines)]
    async fn run_case(
        &self,
        request: &JudgeRequest,
        case: &TestCase,
        dirs: &TaskDirs,
        task_deadline: Instant,
        cancel: &CancellationToken,
    ) -> Result<CaseResult, Interrupt> {
        let limits = &request.limits;
        let case_dir = dirs.case_dir(case.number);
        if let Err(err) = std::fs::create_dir_all(&case_dir) {
            return Err(Interrupt::System(
                SystemErrorCode::DiskFull,
                format!("创建用例目录失败: {err}"),
            ));
        }
        let input = case.input.as_bytes();
        let spec = ProcessSpec {
            program: dirs.exe.clone(),
            args: Vec::new(),
            cwd: case_dir,
            env: self.toolchain.runtime_env(),
            stdin: if input.is_empty() {
                StdinMode::Closed
            } else {
                StdinMode::Bytes(input.to_vec())
            },
            // 只有平台声明支持可靠内存限制时才传入（SRS 7.7：未启用的平台不得产生 MLE）。
            memory_limit_bytes: if self.executor.capabilities().memory_limit {
                limits.memory_limit_bytes
            } else {
                None
            },
            label: format!("{}-case-{}", request.task_id, case.number),
        };
        let spawn_at = Instant::now();
        let mut proc = match self.executor.spawn(&spec).await {
            Ok(p) => p,
            Err(SpawnError::ProgramMissing(path)) => {
                return Err(Interrupt::System(
                    SystemErrorCode::InternalError,
                    format!("学生程序不存在: {}", path.display()),
                ));
            }
            Err(SpawnError::SpawnFailed(message)) => {
                return Err(Interrupt::System(
                    SystemErrorCode::InternalError,
                    format!("启动学生程序失败: {message}"),
                ));
            }
        };
        let case_deadline = spawn_at + limits.case_timeout;
        let output_limit = limits.output_limit_bytes;
        let mut stdout = OutputCapture::default();
        let mut stderr = OutputCapture::default();
        let mut chunk_out = vec![0u8; READ_CHUNK];
        let mut chunk_err = vec![0u8; READ_CHUNK];
        let mut queue: &[u8] = input;
        let mut stdin_closed = input.is_empty();
        let mut outcome: Option<ExitOutcome> = None;
        let mut local_limits: Vec<LimitEvent> = Vec::new();
        let mut finished_at: Option<Instant> = None;
        let mut terminate_deadline: Option<Instant> = None;
        let mut drain_deadline: Option<Instant> = None;
        let mut interrupt: Option<Interrupt> = None;
        let mut io_error: Option<String> = None;
        let mut terminating = false;
        let far_future = tokio::time::Instant::from_std(task_deadline);

        loop {
            let exit_known = outcome.is_some();
            // 结束条件：已拿到退出结果且（正在终止 / 两路都已 EOF / 排空宽限期到）；或终止宽限期到（执行器故障）。
            if exit_known
                && (terminating
                    || stdout.eof && stderr.eof
                    || drain_deadline.is_some_and(|d| Instant::now() >= d))
            {
                break;
            }
            if terminate_deadline.is_some_and(|d| Instant::now() >= d) {
                break;
            }
            let limit_hit = !local_limits.is_empty();
            tokio::select! {
                biased;
                _ = cancel.cancelled(), if interrupt.is_none() => {
                    interrupt = Some(Interrupt::Cancelled);
                }
                _ = tokio::time::sleep_until(far_future), if interrupt.is_none() => {
                    interrupt = Some(Interrupt::TaskDeadline);
                }
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(case_deadline)), if !exit_known && !limit_hit && interrupt.is_none() => {
                    local_limits.push(LimitEvent { kind: LimitKind::Tle, at_ms: elapsed_ms(spawn_at), channel: None });
                }
                read = proc.stdout.read(&mut chunk_out), if !stdout.eof && !limit_hit => {
                    match read {
                        Ok(0) => stdout.eof = true,
                        Ok(n) => {
                            if stdout.push(&chunk_out[..n], output_limit, stderr.total_bytes) {
                                local_limits.push(LimitEvent { kind: LimitKind::Ole, at_ms: elapsed_ms(spawn_at), channel: Some(OutputChannel::Stdout) });
                            }
                        }
                        Err(err) if is_pipe_closed(&err) => stdout.eof = true,
                        Err(err) => io_error = Some(format!("读取学生程序 stdout 失败: {err}")),
                    }
                }
                read = proc.stderr.read(&mut chunk_err), if !stderr.eof && !limit_hit => {
                    match read {
                        Ok(0) => stderr.eof = true,
                        Ok(n) => {
                            if stderr.push(&chunk_err[..n], output_limit, stdout.total_bytes) {
                                local_limits.push(LimitEvent { kind: LimitKind::Ole, at_ms: elapsed_ms(spawn_at), channel: Some(OutputChannel::Stderr) });
                            }
                        }
                        Err(err) if is_pipe_closed(&err) => stderr.eof = true,
                        Err(err) => io_error = Some(format!("读取学生程序 stderr 失败: {err}")),
                    }
                }
                step = stdin_step(proc.stdin.as_mut(), &mut queue), if !stdin_closed => {
                    if matches!(step, StdinStep::Shutdown) {
                        stdin_closed = true;
                    }
                }
                exit = proc.handle.wait(), if !exit_known => {
                    outcome = Some(exit);
                    finished_at = Some(Instant::now());
                }
                _ = tokio::time::sleep_until(drain_deadline.map_or(far_future, tokio::time::Instant::from_std)), if exit_known && !(stdout.eof && stderr.eof) => {
                    break;
                }
                // 终止后进程仍不退出：宽限期到即放弃等待（执行器故障 → SYSTEM_ERROR）。
                _ = tokio::time::sleep_until(terminate_deadline.map_or(far_future, tokio::time::Instant::from_std)), if terminating && !exit_known => {
                    break;
                }
            }
            let need_terminate = !terminating
                && (interrupt.is_some() || io_error.is_some() || !local_limits.is_empty());
            if need_terminate {
                terminating = true;
                proc.handle.terminate_tree().await;
                terminate_deadline = Some(Instant::now() + TERMINATE_GRACE);
            }
            if outcome.is_some() && drain_deadline.is_none() && !terminating {
                drain_deadline = Some(Instant::now() + DRAIN_GRACE);
            }
        }
        // 幂等：确保子孙进程也被清理（循环内已等到退出结果；这里不再 wait，避免执行器故障时卡住）。
        proc.handle.terminate_tree().await;
        drop(proc);

        if let Some(interrupt) = interrupt {
            return Err(interrupt);
        }
        if let Some(message) = io_error {
            return Err(Interrupt::System(SystemErrorCode::InternalError, message));
        }
        let Some(outcome) = outcome else {
            return Err(Interrupt::System(
                SystemErrorCode::InternalError,
                "终止学生进程树后仍未取得退出结果".to_string(),
            ));
        };
        if outcome.exit_code.is_none() && local_limits.is_empty() && outcome.limit_events.is_empty()
        {
            return Err(Interrupt::System(
                SystemErrorCode::InternalError,
                "执行器未报告退出码".to_string(),
            ));
        }
        let mut limit_events = local_limits;
        limit_events.extend(outcome.limit_events.clone());
        let duration_ms =
            finished_at.map_or_else(|| elapsed_ms(spawn_at), |t| ms_between(spawn_at, t));
        let output_match = normalize::outputs_match(case.expected_stdout.as_bytes(), &stdout.data);
        let status = priority::classify_case(&CaseObservation {
            exit_code: outcome.exit_code,
            output_match,
            limit_events: limit_events.clone(),
        });
        let selected = priority::select_limit_event(&limit_events);
        let limit_channel = selected
            .filter(|e| e.kind == LimitKind::Ole)
            .and_then(|e| e.channel);
        let display_cap = limits.display_limit_bytes;
        let (stdout_slice, stdout_truncated) =
            normalize::truncate_for_display(&stdout.data, display_cap);
        let (stderr_slice, stderr_truncated) =
            normalize::truncate_for_display(&stderr.data, display_cap);
        let invalid_utf8 = normalize::has_invalid_utf8(&stdout.data);
        let first_diff = if case.is_public && status == CaseStatus::Wa {
            normalize::first_difference(case.expected_stdout.as_bytes(), &stdout.data)
        } else {
            None
        };
        let hint = feedback::hint_for(
            status,
            &HintContext {
                exit_code: outcome.exit_code,
                limit_channel,
                is_public: case.is_public,
                has_invalid_utf8: invalid_utf8,
                first_diff_line: first_diff.as_ref().map(|d| d.line),
            },
        );
        let public = case.is_public;
        Ok(CaseResult {
            case_number: case.number,
            is_public: case.is_public,
            status,
            duration_ms,
            limit_event_at_ms: selected.map(|e| e.at_ms),
            exit_code: outcome.exit_code,
            truncated: stdout_truncated || stderr_truncated,
            stdout_original_bytes: stdout.total_bytes,
            stderr_original_bytes: stderr.total_bytes,
            input: public.then(|| case.input.clone()),
            expected: public.then(|| case.expected_stdout.clone()),
            stdout: public.then(|| normalize::decode_for_display(stdout_slice)),
            stderr: public.then(|| normalize::decode_for_display(stderr_slice)),
            first_diff,
            hint,
            limit_channel,
        })
    }
}

// ------------------------------------------------------------------ 内部类型

/// 任务在用例之间被中断的原因。
#[derive(Debug)]
enum Interrupt {
    Cancelled,
    TaskDeadline,
    System(SystemErrorCode, String),
}

enum CompileOutcome {
    Ok,
    CompileError,
    CompileTimeout,
    Cancelled,
    System(SystemErrorCode, String),
}

/// 单调递增的事件序号。
#[derive(Default)]
struct Sequence(u64);

impl Sequence {
    fn next(&mut self) -> u64 {
        self.0 = self.0.saturating_add(1);
        self.0
    }
}

/// 逐步构建 `JudgeReport` 的公共字段。
struct ReportBuilder {
    protocol_version: u32,
    task_id: String,
    user_id: String,
    problem_id: String,
    content_version: String,
    mode: JudgeMode,
    started_at: String,
    compile_exit_code: Option<i32>,
    compile_diagnostics: Vec<CompileDiagnostic>,
    compile_diagnostics_truncated: bool,
    compile_diagnostics_original_bytes: u64,
    case_results: Vec<CaseResult>,
    /// 本次选中的全部用例，用于把未执行者补成 SKIPPED。
    cases: Vec<TestCase>,
}

impl ReportBuilder {
    fn new(request: &JudgeRequest, started_at: String) -> Self {
        Self {
            protocol_version: request.protocol_version,
            task_id: request.task_id.clone(),
            user_id: request.user_id.clone(),
            problem_id: request.problem_id.clone(),
            content_version: request.content_version.clone(),
            mode: request.mode,
            started_at,
            compile_exit_code: None,
            compile_diagnostics: Vec::new(),
            compile_diagnostics_truncated: false,
            compile_diagnostics_original_bytes: 0,
            case_results: Vec::new(),
            cases: request.selected_cases().into_iter().cloned().collect(),
        }
    }

    /// 收口报告。不变量：`caseResults` 与选中用例一一对应、顺序一致 ——
    /// 未执行的用例（首败即停 / 取消 / 总墙钟 / 编译失败 / 系统错误）一律记为 SKIPPED（SRS 7.6），
    /// 前端可以始终按用例列表逐行渲染。
    fn finish(
        mut self,
        status: TaskStatus,
        system_error: Option<(SystemErrorCode, String)>,
        started: Instant,
    ) -> JudgeReport {
        for case in &self.cases[self.case_results.len()..] {
            self.case_results.push(CaseResult::skipped(case));
        }
        let failed = self.case_results.iter().find(|r| r.status.is_failure());
        JudgeReport {
            protocol_version: self.protocol_version,
            task_id: self.task_id,
            user_id: self.user_id,
            problem_id: self.problem_id,
            content_version: self.content_version,
            mode: self.mode,
            status,
            failed_case_number: failed.map(|r| r.case_number),
            limit_event_at_ms: failed.and_then(|r| r.limit_event_at_ms),
            compile_exit_code: self.compile_exit_code,
            compile_diagnostics: self.compile_diagnostics,
            compile_diagnostics_truncated: self.compile_diagnostics_truncated,
            compile_diagnostics_original_bytes: self.compile_diagnostics_original_bytes,
            case_results: self.case_results,
            persisted: true,
            system_error_code: system_error.as_ref().map(|(c, _)| *c),
            system_error_message: system_error.map(|(_, m)| m),
            started_at: self.started_at,
            finished_at: now_rfc3339(),
            duration_ms: ms_between(started, Instant::now()),
        }
    }
}

/// 任务目录 `<temp_root>/<task_id>/{main.c, main.exe, tmp/, cases/<n>/}`，Drop 时兜底删除。
struct TaskDir {
    root: PathBuf,
    armed: bool,
}

impl TaskDir {
    fn create(temp_root: &Path, task_id: &str) -> std::io::Result<Self> {
        std::fs::create_dir_all(temp_root)?;
        let root = temp_root.join(task_id);
        if root.exists() {
            std::fs::remove_dir_all(&root)?;
        }
        std::fs::create_dir_all(root.join("tmp"))?;
        std::fs::create_dir_all(root.join("cases"))?;
        Ok(Self { root, armed: true })
    }

    fn dirs(&self) -> TaskDirs {
        TaskDirs {
            root: self.root.clone(),
            source: self.root.join(SOURCE_FILE_NAME),
            exe: self.root.join(EXE_FILE_NAME),
            tmp: self.root.join("tmp"),
            cases: self.root.join("cases"),
        }
    }

    /// 正常路径：带重试的异步清理；失败返回错误（调用方判 `CLEANUP_TIMEOUT`）。
    async fn cleanup(mut self, timeout: Duration) -> Result<(), String> {
        self.armed = false;
        let deadline = Instant::now() + timeout;
        let last_err = loop {
            match tokio::fs::remove_dir_all(&self.root).await {
                Ok(()) => return Ok(()),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(err) => {
                    let now = Instant::now();
                    if now >= deadline {
                        break err.to_string();
                    }
                    let remaining = deadline.saturating_duration_since(now);
                    tokio::time::sleep(CLEANUP_RETRY_DELAY.min(remaining)).await;
                }
            }
        };
        Err(last_err)
    }
}

impl Drop for TaskDir {
    fn drop(&mut self) {
        if self.armed && self.root.exists() {
            // 提前返回（取消 / 系统错误）的情形：正常路径已把 armed 置 false。
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

#[derive(Debug, Clone)]
struct TaskDirs {
    root: PathBuf,
    source: PathBuf,
    exe: PathBuf,
    tmp: PathBuf,
    cases: PathBuf,
}

impl TaskDirs {
    fn case_dir(&self, number: u32) -> PathBuf {
        self.cases.join(number.to_string())
    }
}

fn write_source(dirs: &TaskDirs, source: &str) -> std::io::Result<()> {
    std::fs::write(&dirs.source, source.as_bytes())
}

/// 有上限的缓冲：超过上限的字节丢弃但计数（SRS 7.7 诊断保留上限 64 KiB）。
struct CappedBuffer {
    data: Vec<u8>,
    total_bytes: u64,
    cap: usize,
    eof: bool,
}

impl CappedBuffer {
    fn new(cap: u64) -> Self {
        Self {
            data: Vec::new(),
            total_bytes: 0,
            cap: usize::try_from(cap).unwrap_or(usize::MAX),
            eof: false,
        }
    }

    fn extend(&mut self, bytes: &[u8]) {
        self.total_bytes += bytes.len() as u64;
        let room = self.cap.saturating_sub(self.data.len());
        let take = room.min(bytes.len());
        self.data.extend_from_slice(&bytes[..take]);
    }

    fn truncated(&self) -> bool {
        self.total_bytes > self.cap as u64
    }

    fn is_eof(&self) -> bool {
        self.eof
    }

    fn set_eof(&mut self) {
        self.eof = true;
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.data).into_owned()
    }
}

/// 学生程序单路输出：保留到上限为止（用于判定），`total_bytes` 记录真实总量。
#[derive(Default)]
struct OutputCapture {
    data: Vec<u8>,
    total_bytes: u64,
    eof: bool,
}

impl OutputCapture {
    /// 并入刚读到的字节。上限按 stdout + stderr **合计**（SRS 7.7）：
    /// `other_total` 是另一路目前已捕获的字节数。返回本块是否使总量**达到**上限。
    fn push(&mut self, bytes: &[u8], output_limit: u64, other_total: u64) -> bool {
        let before = self.total_bytes + other_total;
        self.total_bytes += bytes.len() as u64;
        let room = usize::try_from(output_limit.saturating_sub(before)).unwrap_or(usize::MAX);
        let take = room.min(bytes.len());
        self.data.extend_from_slice(&bytes[..take]);
        before + bytes.len() as u64 >= output_limit
    }
}

enum StdinStep {
    /// stdin 已关闭（EOF 已发出，或对端已关闭导致断管）。
    Shutdown,
    /// 写入了一块，队列已前进。
    Progress,
}

/// 写一块 stdin；队列空则关闭（EOF）。子进程不读导致断管时也视为关闭。
async fn stdin_step<W: AsyncWrite + Unpin + ?Sized>(stdin: &mut W, queue: &mut &[u8]) -> StdinStep {
    if queue.is_empty() {
        let _ = stdin.shutdown().await;
        return StdinStep::Shutdown;
    }
    let take = queue.len().min(WRITE_CHUNK);
    match stdin.write(&queue[..take]).await {
        Ok(0) | Err(_) => StdinStep::Shutdown,
        Ok(n) => {
            *queue = &queue[n..];
            StdinStep::Progress
        }
    }
}

/// 管道对端已关闭的读错误（tokio 在 Windows 上通常直接给 `Ok(0)`，这里兜底）。
fn is_pipe_closed(err: &std::io::Error) -> bool {
    matches!(err.kind(), std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::UnexpectedEof)
        || raw_os_error_is(err, 232) // ERROR_NO_DATA
        || raw_os_error_is(err, 109) // ERROR_BROKEN_PIPE
}

fn raw_os_error_is(err: &std::io::Error, code: i32) -> bool {
    err.raw_os_error() == Some(code)
}

fn with_explanations(mut diagnostics: Vec<CompileDiagnostic>) -> Vec<CompileDiagnostic> {
    for d in &mut diagnostics {
        d.explanation = feedback::explain_diagnostic(&d.message).map(str::to_string);
    }
    diagnostics
}

fn preview(text: &str) -> String {
    let mut s: String = text.chars().take(300).collect();
    if text.chars().count() > 300 {
        s.push('…');
    }
    s
}

fn elapsed_ms(since: Instant) -> u64 {
    ms_between(since, Instant::now())
}

fn ms_between(from: Instant, to: Instant) -> u64 {
    u64::try_from(to.saturating_duration_since(from).as_millis()).unwrap_or(u64::MAX)
}

fn now_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

/// 进入判题前的校验（SRS 7.9：这些情况返回操作错误，不产生 `JudgeReport`）。
fn validate(request: &JudgeRequest) -> Result<(), OperationError> {
    if request.protocol_version != PROTOCOL_VERSION {
        return Err(
            OperationError::from_code(OperationErrorCode::InternalError).with_detail(
                serde_json::json!({
                    "expectedProtocolVersion": PROTOCOL_VERSION,
                    "actualProtocolVersion": request.protocol_version,
                }),
            ),
        );
    }
    if !is_safe_task_id(&request.task_id) {
        return Err(
            OperationError::from_code(OperationErrorCode::InternalError).with_detail(
                serde_json::json!({ "reason": "非法 taskId", "taskId": request.task_id }),
            ),
        );
    }
    let bytes = request.source.len();
    if bytes as u64 > request.limits.source_judge_limit_bytes {
        return Err(OperationError::source_judge_limit(
            bytes,
            request.limits.source_judge_limit_bytes,
        ));
    }
    let cases = request.selected_cases();
    if cases.is_empty() {
        return Err(
            OperationError::from_code(OperationErrorCode::ContentCorrupt).with_detail(
                serde_json::json!({ "reason": "当前模式没有可执行的用例", "mode": request.mode }),
            ),
        );
    }
    let mut seen = HashSet::new();
    if cases
        .iter()
        .any(|c| c.number == 0 || !seen.insert(c.number))
    {
        return Err(
            OperationError::from_code(OperationErrorCode::ContentCorrupt)
                .with_detail(serde_json::json!({ "reason": "用例编号必须唯一且大于 0" })),
        );
    }
    Ok(())
}

/// taskId 直接当目录名用：只允许 ASCII 字母数字、`-`、`_`，长度 1..=64。
fn is_safe_task_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolchain_env_blocks_are_built_from_scratch() {
        let bin_dir = std::env::temp_dir()
            .join("app")
            .join("toolchain")
            .join("bin");
        let tc = ToolchainConfig::with_default_flags(
            bin_dir.join("gcc.exe"),
            vec![
                ("SYSTEMROOT".into(), r"C:\Windows".into()),
                ("WINDIR".into(), r"C:\Windows".into()),
            ],
        );
        assert_eq!(tc.bin_dir, bin_dir);
        let (_, args) = tc.compile_command(Path::new(r"C:\t\main.c"), Path::new(r"C:\t\main.exe"));
        assert_eq!(&args[..DEFAULT_COMPILE_FLAGS.len()], DEFAULT_COMPILE_FLAGS);
        assert_eq!(
            &args[DEFAULT_COMPILE_FLAGS.len()..],
            &[
                "-o".to_string(),
                r"C:\t\main.exe".to_string(),
                r"C:\t\main.c".to_string()
            ]
        );

        let compile = tc.compile_env(Path::new(r"C:\t\tmp"));
        assert!(compile.contains(&("PATH".to_string(), bin_dir.to_string_lossy().into_owned(),)));
        assert!(compile.contains(&("LC_ALL".to_string(), "C".to_string())));
        assert_eq!(compile.iter().filter(|(k, _)| k == "TMP").count(), 1);

        let runtime = tc.runtime_env();
        assert_eq!(runtime.len(), 2);
        assert!(
            !runtime.iter().any(|(k, _)| k == "PATH" || k == "TEMP"),
            "学生程序环境不得含 PATH/TEMP"
        );
    }

    #[test]
    fn capped_buffer_counts_dropped_bytes() {
        let mut buf = CappedBuffer::new(4);
        buf.extend(b"abcdef");
        assert_eq!(buf.data, b"abcd");
        assert_eq!(buf.total_bytes, 6);
        assert!(buf.truncated());
        assert_eq!(buf.text(), "abcd");
        buf.extend(b"");
        assert_eq!(buf.total_bytes, 6);
    }

    #[test]
    fn output_capture_reports_reaching_limit() {
        let mut out = OutputCapture::default();
        let mut err = OutputCapture::default();
        // 总量 0 + 3 < 5：未达到
        assert!(!out.push(b"abc", 5, 0));
        // stderr 再占 1 字节（合计 4），然后由 stdout 推到 5 → 达到（合计口径）
        assert!(!err.push(b"d", 5, out.total_bytes));
        assert!(out.push(b"f", 5, err.total_bytes));
        assert_eq!(out.data, b"abcf", "达到上限前的字节都保留");
        assert_eq!(out.total_bytes, 4);
        assert_eq!(err.total_bytes, 1);
        // 刚好等于上限也算达到
        let mut exact = OutputCapture::default();
        assert!(exact.push(b"1234", 4, 0));
        assert_eq!(exact.data, b"1234");
        // 超出部分不计入 data，但计入 total_bytes
        let mut big = OutputCapture::default();
        assert!(big.push(&[b'x'; 10], 4, 0));
        assert_eq!(big.data.len(), 4);
        assert_eq!(big.total_bytes, 10);
    }

    #[test]
    fn task_id_must_be_a_safe_directory_name() {
        assert!(is_safe_task_id("task-1_abc"));
        assert!(!is_safe_task_id(""));
        assert!(!is_safe_task_id("../x"));
        assert!(!is_safe_task_id("a/b"));
        assert!(!is_safe_task_id("a\\b"));
        assert!(!is_safe_task_id("任务"));
        assert!(!is_safe_task_id(&"a".repeat(65)));
    }

    /// SRS 7.9：源码超限在进入判题前就返回操作错误，不产生报告。
    #[test]
    fn validate_rejects_oversized_source_before_judging() {
        let err = validate(&sample_request("x".repeat(65_537))).unwrap_err();
        assert_eq!(err.code, OperationErrorCode::SourceJudgeLimit);
        assert!(!err.retryable);
        assert!(validate(&sample_request("int main(void){return 0;}".into())).is_ok());
        let err = validate(&sample_request("x".repeat(65_537))).unwrap_err();
        assert!(err.to_string().contains("SOURCE_JUDGE_LIMIT"));
    }

    #[test]
    fn task_dir_is_removed_on_drop_and_explicit_cleanup() {
        let root =
            std::env::temp_dir().join(format!("clearner-core-test-{}", uuid::Uuid::new_v4()));
        let guard = TaskDir::create(&root, "t").unwrap();
        let dirs = guard.dirs();
        assert!(dirs.tmp.is_dir() && dirs.cases.is_dir());
        drop(guard);
        assert!(!dirs.root.exists(), "Drop 兜底删除");
        let guard = TaskDir::create(&root, "t").unwrap();
        assert!(dirs.root.exists());
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(guard.cleanup(Duration::from_secs(1)))
            .unwrap();
        assert!(!dirs.root.exists(), "显式清理删除");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn cleanup_uses_full_deadline_while_file_is_locked() {
        use std::os::windows::fs::OpenOptionsExt;

        let temp = tempfile::tempdir().unwrap();
        let guard = TaskDir::create(temp.path(), "locked").unwrap();
        let root = guard.root.clone();
        let locked = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(root.join("main.exe"))
            .unwrap();
        let releaser = tokio::task::spawn_blocking(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(locked);
        });

        let started = Instant::now();
        guard.cleanup(Duration::from_secs(2)).await.unwrap();
        assert!(
            started.elapsed() >= Duration::from_millis(350),
            "清理应持续重试到文件锁释放，而不是约 250 ms 后放弃"
        );
        assert!(!root.exists());
        releaser.await.unwrap();
    }

    fn sample_request(source: String) -> JudgeRequest {
        JudgeRequest {
            protocol_version: PROTOCOL_VERSION,
            task_id: "t1".into(),
            user_id: "u".into(),
            problem_id: "p".into(),
            content_version: "v".into(),
            mode: JudgeMode::Run,
            source,
            limits: crate::limits::ResourceLimits::default(),
            test_cases: vec![TestCase {
                number: 1,
                is_public: true,
                input: String::new(),
                expected_stdout: String::new(),
            }],
        }
    }
}
