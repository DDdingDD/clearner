//! 按 PID 查询进程是否还活着 —— 只给测试 / `judge-cli selftest` 核对「进程树已清理」用（SRS E07）。
//!
//! 判题流程本身从不按 PID 操作：它只通过 Job Object 终止整棵树（架构 §11.2），
//! 避免 PID 复用误杀。这里只是 `OpenProcess` + `WaitForSingleObject(0)` 的最小封装。

use std::time::Duration;

use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};

use crate::handle::OwnedHandle;
use crate::job::wait_blocking;

/// 进程 `pid` 是否仍在运行。PID 已释放、无权限打开、等待失败、进程已退出都算「不在」。
pub fn is_alive(pid: u32) -> bool {
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }) else {
        return false;
    };
    // SAFETY: `OpenProcess` 刚返回的新句柄，所有权归我们，随后由 `OwnedHandle` 关闭。
    let handle = unsafe { OwnedHandle::from_raw(handle) };
    // 有信号 = 已退出
    !wait_blocking(handle.raw(), Duration::ZERO)
}
