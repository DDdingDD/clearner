//! Win32 句柄的 RAII 封装与错误描述（架构 §11.2）。
//!
//! 整个 crate 只通过 [`OwnedHandle`] 持有内核句柄：Drop 时 `CloseHandle`，需要把所有权交给
//! tokio（`NamedPipeServer::from_raw_handle`）或交给子进程时用 `into_raw`/`raw` 显式表达。

use windows::Win32::Foundation::{
    CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS,
    SetHandleInformation, WIN32_ERROR,
};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::core::Error;

/// 拥有一个内核句柄；Drop 时关闭。
#[derive(Debug)]
pub struct OwnedHandle(HANDLE);

// 内核句柄是进程级资源，跨线程使用是 Win32 的常规做法；只要对象还活着句柄值就有效。
unsafe impl Send for OwnedHandle {}
unsafe impl Sync for OwnedHandle {}

impl OwnedHandle {
    /// 接管一个刚创建的句柄（调用方不再使用原值）。
    ///
    /// # Safety
    ///
    /// `handle` 必须是一个有效的、调用方拥有所有权的内核句柄。
    pub unsafe fn from_raw(handle: HANDLE) -> Self {
        Self(handle)
    }

    pub fn raw(&self) -> HANDLE {
        self.0
    }

    /// 放弃所有权但不关闭（例如句柄要交给 `from_raw_handle`）。
    pub fn into_raw(self) -> HANDLE {
        let raw = self.0;
        std::mem::forget(self);
        raw
    }

    /// 复制一份（`DUPLICATE_SAME_ACCESS`），用于在阻塞线程里等待/刷新时不依赖原对象的生存期。
    pub fn duplicate(&self) -> Result<Self, Error> {
        duplicate_raw(self.0)
    }

    /// 设置句柄是否可被子进程继承（`HANDLE_FLAG_INHERIT`）。
    pub fn set_inheritable(&self, inherit: bool) -> Result<(), Error> {
        let flags = if inherit {
            HANDLE_FLAG_INHERIT
        } else {
            HANDLE_FLAGS(0)
        };
        unsafe { SetHandleInformation(self.0, HANDLE_FLAG_INHERIT.0, flags) }
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: 我们拥有该句柄，且只在这里关闭一次。
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// 复制任意内核句柄（`DUPLICATE_SAME_ACCESS`）。`handle` 在调用期间必须有效。
pub fn duplicate_raw(handle: HANDLE) -> Result<OwnedHandle, Error> {
    let mut target = HANDLE::default();
    unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            handle,
            GetCurrentProcess(),
            &mut target,
            0,
            false,
            DUPLICATE_SAME_ACCESS,
        )?;
    }
    // SAFETY: `DuplicateHandle` 刚返回的新句柄，所有权归我们。
    Ok(unsafe { OwnedHandle::from_raw(target) })
}

/// 若 `err` 是 Win32 调用失败（HRESULT 形如 `0x8007xxxx`），取出低 16 位即 `GetLastError` 的值。
pub fn win32_code(err: &Error) -> Option<WIN32_ERROR> {
    let hresult = err.code().0.cast_unsigned();
    (hresult & 0xFFFF_0000 == 0x8007_0000).then_some(WIN32_ERROR(hresult & 0xFFFF))
}

/// 把 `windows::core::Error` 描述成带 Win32 错误码的中文文本，放进 `SpawnFailed` / 日志。
pub fn describe_error(context: &str, err: &Error) -> String {
    let hresult = err.code().0.cast_unsigned();
    match win32_code(err) {
        Some(code) => format!(
            "{context}失败: {}（Win32 错误码 {}）",
            err.message(),
            code.0
        ),
        None => format!(
            "{context}失败: {}（HRESULT 0x{hresult:08X}）",
            err.message()
        ),
    }
}
