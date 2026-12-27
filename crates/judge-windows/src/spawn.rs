//! `CreateProcessW` 启动子进程（架构 §11.2；ADR-016；TBD-13）。
//!
//! 顺序固定且不可调换：
//! 1. 建管道（服务端 overlapped；客户端同步可继承）、环境块、命令行；
//! 2. `InitializeProcThreadAttributeList` + `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` 只放行三个标准句柄；
//! 3. 压下错误模式（子进程继承），`CreateProcessW` 以 `CREATE_SUSPENDED | CREATE_NO_WINDOW |
//!    CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT` 创建，`bInheritHandles = TRUE`；
//! 4. 恢复错误模式；`AssignProcessToJobObject` —— **失败则 `TerminateProcess`，绝不 `ResumeThread`**；
//! 5. `ResumeThread`，关闭线程句柄与我们手里的客户端管道端（子进程的副本不受影响）。
//!
//! 程序路径只用 `lpApplicationName`（绝对路径），命令行串里再写一份供 CRT 解析 `argv[0]`；
//! 不搜索 PATH（ADR-017）。

use std::path::Path;

use judge_core::{ProcessSpec, SpawnError, StdinMode};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, HANDLE};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION,
    ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW, TerminateProcess,
    UpdateProcThreadAttribute,
};
use windows::core::{Error, PCWSTR, PWSTR};

use crate::command_line::command_line;
use crate::env::{environment_block, wide_null};
use crate::handle::{OwnedHandle, describe_error, win32_code};
use crate::job::Job;
use crate::pipes::{self, HandleList, PipeDirection, PipePair};
use crate::wer;

/// 启动成功后的成果：进程句柄 + 三路服务端管道端。
pub struct SpawnedChild {
    pub process: OwnedHandle,
    pub pid: u32,
    /// `None` 表示 stdin 是 `NUL`（`StdinMode::Closed`），调用方用 `tokio::io::sink()` 即可。
    pub stdin_server: Option<OwnedHandle>,
    pub stdout_server: OwnedHandle,
    pub stderr_server: OwnedHandle,
}

/// 属性列表缓冲区：`InitializeProcThreadAttributeList` 要求一块按指针大小对齐的内存，这里用 `Vec<usize>`。
struct AttributeList {
    /// 只用于持有 `list` 指向的内存。
    #[expect(dead_code, reason = "字段只为延长缓冲区生存期")]
    buffer: Vec<usize>,
    list: LPPROC_THREAD_ATTRIBUTE_LIST,
}

impl AttributeList {
    /// 只登记一项属性（句柄列表）。缓冲区在 `list` 有效期间不会移动。
    fn new(handles: &HandleList) -> Result<Self, String> {
        let mut size = 0usize;
        // 第一次调用必定失败并写入所需大小，这里忽略其错误。
        let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &mut size) };
        if size == 0 {
            return Err("InitializeProcThreadAttributeList 未返回所需大小".to_string());
        }
        let mut buffer = vec![0usize; size.div_ceil(std::mem::size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(buffer.as_mut_ptr().cast());
        unsafe { InitializeProcThreadAttributeList(Some(list), 1, None, &mut size) }
            .map_err(|e| describe_error("InitializeProcThreadAttributeList", &e))?;
        let this = Self { buffer, list };
        // 从这里起 list 已初始化，`Drop` 会 `DeleteProcThreadAttributeList`。
        unsafe {
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                Some(handles.as_ptr().cast()),
                handles.len_bytes(),
                None,
                None,
            )
        }
        .map_err(|e| describe_error("UpdateProcThreadAttribute", &e))?;
        Ok(this)
    }
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.list) };
    }
}

/// 子进程的三路标准句柄（可继承的客户端），以及留在我们这边的服务端。
struct Stdio {
    /// stdin / stdout / stderr 的客户端句柄；`stdin` 为 `NUL` 时第一个元素是 `NUL`。
    clients: [Option<OwnedHandle>; 3],
    /// stdin 服务端；`None` 表示 stdin 是 `NUL`。
    stdin_server: Option<OwnedHandle>,
    stdout_server: OwnedHandle,
    stderr_server: OwnedHandle,
}

impl Stdio {
    /// 建管道并组装句柄列表。调用方必须在 `CreateProcessW` 之后调用 [`Stdio::into_servers`]。
    fn prepare(label: &str, stdin: &StdinMode) -> Result<Self, SpawnError> {
        let stdin_pair = match stdin {
            StdinMode::Bytes(_) => Some(create_pipe(label, "stdin", PipeDirection::ChildReads)?),
            StdinMode::Closed => None,
        };
        let PipePair {
            server: stdout_server,
            client: stdout_client,
        } = create_pipe(label, "stdout", PipeDirection::ChildWrites)?;
        let PipePair {
            server: stderr_server,
            client: stderr_client,
        } = create_pipe(label, "stderr", PipeDirection::ChildWrites)?;
        let (stdin_server, stdin_client) = match stdin_pair {
            Some(PipePair { server, client }) => (Some(server), client),
            None => (
                None,
                pipes::open_null_read().map_err(SpawnError::SpawnFailed)?,
            ),
        };
        Ok(Self {
            clients: [Some(stdin_client), Some(stdout_client), Some(stderr_client)],
            stdin_server,
            stdout_server,
            stderr_server,
        })
    }

    /// 放进 `STARTUPINFOW` 与句柄列表的三个原始句柄。
    fn child_handles(&self) -> [HANDLE; 3] {
        [
            self.clients[0]
                .as_ref()
                .map_or(HANDLE::default(), OwnedHandle::raw),
            self.clients[1]
                .as_ref()
                .map_or(HANDLE::default(), OwnedHandle::raw),
            self.clients[2]
                .as_ref()
                .map_or(HANDLE::default(), OwnedHandle::raw),
        ]
    }

    /// `CreateProcessW` 之后调用：关闭我们手里的客户端端口（子进程那份不受影响；不关的话
    /// 子进程退出后服务端永远读不到 EOF），只留下三个服务端。
    fn into_servers(mut self) -> (Option<OwnedHandle>, OwnedHandle, OwnedHandle) {
        for client in &mut self.clients {
            drop(client.take());
        }
        (self.stdin_server, self.stdout_server, self.stderr_server)
    }
}

/// 用给定 Job 启动 `spec`。成功时进程已在运行（已 `ResumeThread`），调用方紧接着把服务端管道端
/// 包成 tokio 对象并 `connect()`。
pub fn spawn(spec: &ProcessSpec, job: &Job) -> Result<SpawnedChild, SpawnError> {
    if !spec.program.is_absolute() {
        return Err(SpawnError::SpawnFailed(format!(
            "程序路径必须是绝对路径（ADR-017）: {}",
            spec.program.display()
        )));
    }
    if !spec.cwd.is_dir() {
        return Err(SpawnError::SpawnFailed(format!(
            "工作目录不存在: {}",
            spec.cwd.display()
        )));
    }
    let program = wide_null(&spec.program.to_string_lossy());
    let cwd = wide_null(&spec.cwd.to_string_lossy());
    let mut command = wide_null(&command_line(&spec.program, &spec.args));
    let environment = environment_block(&spec.env);

    // 1. 管道 + 2. 句柄列表（只放三个标准句柄；Job 句柄与服务端管道端都不可继承）
    let stdio = Stdio::prepare(&spec.label, &spec.stdin)?;
    let child_handles = stdio.child_handles();
    let handles = HandleList::new(child_handles);
    let attributes = AttributeList::new(&handles).map_err(SpawnError::SpawnFailed)?;

    // 3. CreateProcess（挂起）
    let startup = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            cb: u32::try_from(std::mem::size_of::<STARTUPINFOEXW>()).unwrap_or(u32::MAX),
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: child_handles[0],
            hStdOutput: child_handles[1],
            hStdError: child_handles[2],
            ..Default::default()
        },
        lpAttributeList: attributes.list,
    };
    let flags = CREATE_SUSPENDED
        | CREATE_NO_WINDOW
        | CREATE_UNICODE_ENVIRONMENT
        | EXTENDED_STARTUPINFO_PRESENT;
    let mut info = PROCESS_INFORMATION::default();
    let created = {
        let _mode = wer::suppress_dialogs();
        unsafe {
            CreateProcessW(
                PCWSTR(program.as_ptr()),
                Some(PWSTR(command.as_mut_ptr())),
                None,
                None,
                true,
                flags,
                Some(environment.as_ptr().cast()),
                PCWSTR(cwd.as_ptr()),
                &startup.StartupInfo,
                &mut info,
            )
        }
    };
    created.map_err(|e| map_create_error(&spec.program, &e))?;
    // SAFETY: `CreateProcessW` 刚输出的两个句柄，所有权归我们。
    let process = unsafe { OwnedHandle::from_raw(info.hProcess) };
    let thread = unsafe { OwnedHandle::from_raw(info.hThread) };

    // 4. Job：失败则杀掉挂起的进程，绝不 Resume（架构 §11.2）
    if let Err(detail) = job.assign(process.raw()) {
        unsafe {
            let _ = TerminateProcess(process.raw(), 1);
        }
        tracing::error!(pid = info.dwProcessId, %detail, "AssignProcessToJobObject 失败，已终止挂起的进程");
        return Err(SpawnError::SpawnFailed(format!(
            "AssignProcessToJobObject 失败: {detail}"
        )));
    }

    // 5. Resume
    if unsafe { ResumeThread(thread.raw()) } == u32::MAX {
        unsafe {
            let _ = TerminateProcess(process.raw(), 1);
        }
        return Err(SpawnError::SpawnFailed(describe_error(
            "ResumeThread",
            &Error::from_thread(),
        )));
    }
    drop(thread);
    drop(attributes);
    let (stdin_server, stdout_server, stderr_server) = stdio.into_servers();

    Ok(SpawnedChild {
        process,
        pid: info.dwProcessId,
        stdin_server,
        stdout_server,
        stderr_server,
    })
}

fn create_pipe(label: &str, which: &str, direction: PipeDirection) -> Result<PipePair, SpawnError> {
    let name = pipes::pipe_name(&format!("{label}-{which}"));
    pipes::create_pipe(&name, direction).map_err(SpawnError::SpawnFailed)
}

/// `ERROR_FILE_NOT_FOUND` / `ERROR_PATH_NOT_FOUND` → `ProgramMissing`，其余 → `SpawnFailed`
/// （judge-core 据此区分 `TOOLCHAIN_UNAVAILABLE` 与 `INTERNAL_ERROR`，SRS 7.9）。
fn map_create_error(program: &Path, err: &Error) -> SpawnError {
    match win32_code(err) {
        Some(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) => {
            SpawnError::ProgramMissing(program.to_path_buf())
        }
        _ => SpawnError::SpawnFailed(describe_error("CreateProcessW", err)),
    }
}
