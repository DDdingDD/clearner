//! 子进程崩溃对话框抑制（架构 §11.2；TBD-14）。
//!
//! 学生程序访问冲突 / 栈溢出时，默认的 WER 可能在**桌面**上弹出「程序已停止工作」对话框并拖延数秒。
//! `SetErrorMode` 设置的错误模式会被 `CreateProcessW` 创建的子进程继承；我们在创建进程的瞬间
//! 打开三盏灯，创建完成后立即恢复父进程原值（[`ErrorModeGuard`] 的 Drop）。
//!
//! 注意：绝不能加 `CREATE_DEFAULT_ERROR_MODE`，否则子进程会重置为默认错误模式。

use windows::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX, SetErrorMode,
    THREAD_ERROR_MODE,
};

/// 临时设置错误模式并在 Drop 时恢复。
#[derive(Debug)]
pub struct ErrorModeGuard(THREAD_ERROR_MODE);

/// 打开「不弹 WER / 不弹关键错误 / 不弹打开文件错误框」，返回恢复用的 guard。
pub fn suppress_dialogs() -> ErrorModeGuard {
    let previous = unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX)
    };
    ErrorModeGuard(previous)
}

impl Drop for ErrorModeGuard {
    fn drop(&mut self) {
        unsafe {
            SetErrorMode(self.0);
        }
    }
}
