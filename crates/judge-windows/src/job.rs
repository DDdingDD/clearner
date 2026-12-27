//! Job Object：进程树级别的终止、UI 限制与内存上限（架构 §11.2；TBD-03、TBD-13）。
//!
//! 每个被评测进程独占一个 Job：
//! - `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`：判题进程崩溃/被杀时内核自动回收整棵学生进程树；
//! - `JOBOBJECT_BASIC_UI_RESTRICTIONS` 全部开关：学生程序不能碰剪贴板、桌面、全局 atom、退出窗口等；
//! - 可选 `JOB_OBJECT_LIMIT_PROCESS_MEMORY` + `JOB_OBJECT_LIMIT_JOB_MEMORY`：按**提交内存**计的上限，
//!   超限的分配直接失败（`malloc` 返回 NULL），并由 Job 的完成端口投递
//!   `JOB_OBJECT_MSG_*_MEMORY_LIMIT` —— 这是「内存上限被触发」的准确信号，不受分配粒度影响
//!   （TBD-03 实测结论；开关见 [`crate::executor::WindowsExecutor::with_memory_limit`]）。
//!
//! `TerminateJobObject` 一次杀完整棵树；等待 Job 句柄变为有信号（Win8+）用来确认树已清空。

use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows::Win32::System::IO::{CreateIoCompletionPort, GetQueuedCompletionStatus, OVERLAPPED};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_JOB_MEMORY,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOB_OBJECT_UILIMIT,
    JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    JOBOBJECT_ASSOCIATE_COMPLETION_PORT, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOBOBJECTINFOCLASS,
    JobObjectAssociateCompletionPortInformation, JobObjectBasicAccountingInformation,
    JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, QueryInformationJobObject,
    SetInformationJobObject, TerminateJobObject,
};
use windows::Win32::System::SystemServices::{
    JOB_OBJECT_MSG_JOB_MEMORY_LIMIT, JOB_OBJECT_MSG_PROCESS_MEMORY_LIMIT,
};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::core::{Error, PCWSTR};

use crate::handle::{OwnedHandle, describe_error};

/// 全部 UI 限制开关（架构 §11.2）。
const ALL_UI_LIMITS: JOB_OBJECT_UILIMIT = JOB_OBJECT_UILIMIT(
    JOB_OBJECT_UILIMIT_HANDLES.0
        | JOB_OBJECT_UILIMIT_READCLIPBOARD.0
        | JOB_OBJECT_UILIMIT_WRITECLIPBOARD.0
        | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS.0
        | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS.0
        | JOB_OBJECT_UILIMIT_GLOBALATOMS.0
        | JOB_OBJECT_UILIMIT_DESKTOP.0
        | JOB_OBJECT_UILIMIT_EXITWINDOWS.0,
);

/// 等待进程树退出的上限：`TerminateJobObject` 后内核通常在几十毫秒内完成。
pub const TREE_EXIT_TIMEOUT: Duration = Duration::from_secs(5);

/// 完成端口消息的 key：每个 Job 只关联一个端口，任意固定值即可。
const LIMIT_PORT_KEY: usize = 1;

/// 一个进程树对应的 Job Object。
#[derive(Debug)]
pub struct Job {
    handle: OwnedHandle,
    memory_limit: Option<u64>,
    /// 收 `JOB_OBJECT_MSG_*_MEMORY_LIMIT` 的完成端口；只在设了内存上限时创建。
    limit_port: Option<OwnedHandle>,
}

impl Job {
    /// 创建 Job 并写入限制。`memory_limit` 为 `Some` 时施加进程级 + Job 级提交内存上限。
    pub fn create(memory_limit: Option<u64>) -> Result<Self, String> {
        let raw = unsafe { CreateJobObjectW(None, PCWSTR::null()) }
            .map_err(|e| describe_error("CreateJobObject", &e))?;
        // SAFETY: `CreateJobObjectW` 刚返回的新句柄。
        let handle = unsafe { OwnedHandle::from_raw(raw) };

        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if let Some(limit) = memory_limit {
            // 进程级让单进程的越限分配失败；Job 级让子进程合起来也不能超过同一个上限。
            let bytes = usize::try_from(limit).unwrap_or(usize::MAX);
            limits.BasicLimitInformation.LimitFlags |=
                JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_JOB_MEMORY;
            limits.ProcessMemoryLimit = bytes;
            limits.JobMemoryLimit = bytes;
        }
        set_info(handle.raw(), JobObjectExtendedLimitInformation, &limits)
            .map_err(|e| describe_error("SetInformationJobObject(ExtendedLimit)", &e))?;

        let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: ALL_UI_LIMITS,
        };
        set_info(handle.raw(), JobObjectBasicUIRestrictions, &ui)
            .map_err(|e| describe_error("SetInformationJobObject(BasicUIRestrictions)", &e))?;

        let limit_port = if memory_limit.is_some() {
            Some(
                create_limit_port(handle.raw())
                    .map_err(|e| describe_error("关联 Job 完成端口", &e))?,
            )
        } else {
            None
        };

        Ok(Self {
            handle,
            memory_limit,
            limit_port,
        })
    }

    pub fn raw(&self) -> HANDLE {
        self.handle.raw()
    }

    pub fn memory_limit(&self) -> Option<u64> {
        self.memory_limit
    }

    /// 取走端口里积压的消息，返回是否出现了「内存上限被触发」
    /// （内核在越限分配失败的那一刻投递，轮询它比比较峰值准确得多）。
    pub fn take_memory_violation(&self) -> bool {
        let Some(port) = &self.limit_port else {
            return false;
        };
        let mut violated = false;
        while let Some(message) = pop_message(port.raw()) {
            if message == JOB_OBJECT_MSG_PROCESS_MEMORY_LIMIT
                || message == JOB_OBJECT_MSG_JOB_MEMORY_LIMIT
            {
                violated = true;
            }
        }
        violated
    }

    /// 把（仍处于挂起状态的）进程放进 Job。**失败时调用方绝不能 `ResumeThread`**（架构 §11.2）。
    pub fn assign(&self, process: HANDLE) -> Result<(), String> {
        unsafe { AssignProcessToJobObject(self.handle.raw(), process) }
            .map_err(|e| describe_error("AssignProcessToJobObject", &e))
    }

    /// 终止 Job 内全部进程（含子孙进程）。
    pub fn terminate(&self) -> Result<(), String> {
        unsafe { TerminateJobObject(self.handle.raw(), 1) }
            .map_err(|e| describe_error("TerminateJobObject", &e))
    }

    /// 阻塞等待 Job 内所有进程退出，超时返回 `false`。调用方必须在阻塞线程上调用。
    pub fn wait_empty_blocking(&self, timeout: Duration) -> bool {
        wait_blocking(self.handle.raw(), timeout)
    }

    /// Job 内进程提交内存的峰值字节数（`PeakProcessMemoryUsed`）。
    pub fn peak_process_memory(&self) -> Option<u64> {
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        query_info(
            self.handle.raw(),
            JobObjectExtendedLimitInformation,
            &mut info,
        )
        .ok()?;
        Some(info.PeakProcessMemoryUsed as u64)
    }

    /// 当前仍在 Job 内的进程数（含子子孙进程），用于测试断言与日志。
    pub fn active_processes(&self) -> Option<u32> {
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        query_info(
            self.handle.raw(),
            JobObjectBasicAccountingInformation,
            &mut info,
        )
        .ok()?;
        Some(info.ActiveProcesses)
    }

    /// 复制一份 Job 句柄，供阻塞线程等待时使用。
    pub fn duplicate_handle(&self) -> Result<OwnedHandle, Error> {
        self.handle.duplicate()
    }
}

/// 阻塞等待任意内核句柄变为有信号（Job / 进程），超时返回 `false`。只能在阻塞线程上调用。
pub fn wait_blocking(handle: HANDLE, timeout: Duration) -> bool {
    let ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
    let event = unsafe { WaitForSingleObject(handle, ms) };
    event == WAIT_OBJECT_0
}

/// 给 Job 关联一个完成端口，用来接收 `JOB_OBJECT_MSG_*_MEMORY_LIMIT`。
fn create_limit_port(job: HANDLE) -> Result<OwnedHandle, Error> {
    let port = unsafe { CreateIoCompletionPort(INVALID_HANDLE_VALUE, None, LIMIT_PORT_KEY, 1) }?;
    // SAFETY: `CreateIoCompletionPort` 刚返回的新句柄，所有权归我们。
    let port = unsafe { OwnedHandle::from_raw(port) };
    let info = JOBOBJECT_ASSOCIATE_COMPLETION_PORT {
        CompletionKey: LIMIT_PORT_KEY as *mut core::ffi::c_void,
        CompletionPort: port.raw(),
    };
    set_info(job, JobObjectAssociateCompletionPortInformation, &info)?;
    Ok(port)
}

/// 非阻塞取一条消息；没有消息返回 `None`。消息 ID 在 `lpNumberOfBytesTransferred`，
/// 进程 ID 在 `lpOverlapped`（只是个数字，绝不能解引用）。
fn pop_message(port: HANDLE) -> Option<u32> {
    let mut message = 0u32;
    let mut key = 0usize;
    let mut overlapped: *mut OVERLAPPED = std::ptr::null_mut();
    unsafe { GetQueuedCompletionStatus(port, &mut message, &mut key, &mut overlapped, 0) }.ok()?;
    (key == LIMIT_PORT_KEY).then_some(message)
}

fn set_info<T>(job: HANDLE, class: JOBOBJECTINFOCLASS, info: &T) -> Result<(), Error> {
    unsafe {
        SetInformationJobObject(
            job,
            class,
            std::ptr::from_ref(info).cast(),
            u32::try_from(std::mem::size_of::<T>()).unwrap_or(u32::MAX),
        )
    }
}

fn query_info<T>(job: HANDLE, class: JOBOBJECTINFOCLASS, info: &mut T) -> Result<(), Error> {
    unsafe {
        QueryInformationJobObject(
            Some(job),
            class,
            std::ptr::from_mut(info).cast(),
            u32::try_from(std::mem::size_of::<T>()).unwrap_or(u32::MAX),
            None,
        )
    }
}
