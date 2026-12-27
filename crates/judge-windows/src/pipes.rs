//! 命名管道：服务端 overlapped（交给 tokio），客户端同步可继承（交给子进程）（架构 §11.2；TBD-15）。
//!
//! 每个被评测进程三路管道各一条：`\\.\pipe\clearner-<pid>-<label>-<uuid>`。服务端以
//! `FILE_FLAG_OVERLAPPED` 创建，之后用 `tokio::net::windows::named_pipe::NamedPipeServer::from_raw_handle`
//! 注册到 reactor，三路读写 + 等待退出可以同时在 `select!` 里进行。客户端用 `CreateFileW` 以同步、
//! 可继承方式打开，只通过 `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` 传给子进程。
//!
//! 不用匿名管道（`CreatePipe`）的原因：匿名管道没有 overlapped 服务端，读 stderr 会阻塞线程。

use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED,
    FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::{
    CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::core::{Error, PCWSTR};

use crate::handle::{OwnedHandle, describe_error};

/// 每路管道的缓冲区：与 SRS 7.7 的 1 MiB 输出上限相比很小，学生程序必须被持续读取才能继续写。
pub const PIPE_BUFFER_BYTES: u32 = 64 << 10;

/// 管道方向（以子进程视角）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipeDirection {
    /// 子进程读（我们的 stdin 写端 → 服务端）。
    ChildReads,
    /// 子进程写（子进程的 stdout/stderr → 服务端）。
    ChildWrites,
}

/// 一条管道的两端：服务端留在我们这里，客户端给子进程。
#[derive(Debug)]
pub struct PipePair {
    /// overlapped 服务端（不可继承），稍后包成 tokio `NamedPipeServer`。
    pub server: OwnedHandle,
    /// 同步客户端（可继承），放进 `STARTUPINFOEXW` 的句柄列表。
    pub client: OwnedHandle,
}

/// 生成管道名；`label` 中非 `[A-Za-z0-9._-]` 的字符替换为 `_`，避免破坏 `\\.\pipe\` 命名空间。
pub fn pipe_name(label: &str) -> String {
    let pid = std::process::id();
    let safe: String = label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!(r"\\.\pipe\clearner-{pid}-{safe}-{}", uuid::Uuid::new_v4())
}

/// 继承属性：子进程通过句柄列表只继承这三个句柄。
fn inheritable() -> SECURITY_ATTRIBUTES {
    SECURITY_ATTRIBUTES {
        nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(u32::MAX),
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: true.into(),
    }
}

/// 创建一条管道：服务端 overlapped + 仅此一个实例 + 拒绝远程客户端；客户端同步。
pub fn create_pipe(name: &str, direction: PipeDirection) -> Result<PipePair, String> {
    let wide = crate::env::wide_null(name);
    let server = unsafe {
        CreateNamedPipeW(
            PCWSTR(wide.as_ptr()),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            PIPE_BUFFER_BYTES,
            PIPE_BUFFER_BYTES,
            0,
            None,
        )
    };
    if server.is_invalid() {
        return Err(describe_error("CreateNamedPipeW", &Error::from_thread()));
    }
    // SAFETY: `CreateNamedPipeW` 刚返回的新句柄。
    let server = unsafe { OwnedHandle::from_raw(server) };

    let access = match direction {
        PipeDirection::ChildReads => GENERIC_READ.0,
        PipeDirection::ChildWrites => GENERIC_WRITE.0,
    };
    let client = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            Some(&inheritable()),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .map_err(|e| describe_error("CreateFileW(pipe client)", &e))?;
    // SAFETY: `CreateFileW` 刚返回的新句柄。
    let client = unsafe { OwnedHandle::from_raw(client) };

    Ok(PipePair { server, client })
}

/// `StdinMode::Closed` 时给子进程的 stdin：`NUL` 设备，读到 EOF；可继承。
pub fn open_null_read() -> Result<OwnedHandle, String> {
    let wide = crate::env::wide_null("NUL");
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            Some(&inheritable()),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .map_err(|e| describe_error("CreateFileW(NUL)", &e))?;
    // SAFETY: `CreateFileW` 刚返回的新句柄。
    Ok(unsafe { OwnedHandle::from_raw(handle) })
}

/// 用于 `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` 的句柄数组。
pub struct HandleList {
    handles: Vec<HANDLE>,
}

impl HandleList {
    pub fn new(handles: impl IntoIterator<Item = HANDLE>) -> Self {
        let handles: Vec<HANDLE> = handles.into_iter().filter(|h| !h.is_invalid()).collect();
        Self { handles }
    }

    pub fn as_ptr(&self) -> *const HANDLE {
        self.handles.as_ptr()
    }

    pub fn len_bytes(&self) -> usize {
        std::mem::size_of_val(self.handles.as_slice())
    }
}
