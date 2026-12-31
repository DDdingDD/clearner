//! 进程查询的最小封装 —— 只给测试 / `judge-cli selftest` 核对「进程树已清理」用（SRS E07、NFR-REL-003）：
//! 按 PID 查活、按镜像路径枚举残留进程、读当前进程工作集。
//!
//! 判题流程本身从不按 PID 操作：它只通过 Job Object 终止整棵树（架构 §11.2），
//! 避免 PID 复用误杀。这里只是 `OpenProcess` / `CreateToolhelp32Snapshot` / `GetProcessMemoryInfo`
//! 的只读封装。

use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
};
use windows::core::PWSTR;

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

/// 镜像路径位于任一 `roots` 之下的进程列表（`(pid, 镜像路径)`），供稳定性测试断言
/// 「判题结束后没有残留的编译器 / 学生进程」（SRS NFR-REL-003）。
///
/// 判题流程本身不做进程枚举（只按 Job Object 回收，避免 PID 复用误杀），这里只是
/// `CreateToolhelp32Snapshot` + `QueryFullProcessImageNameW` 的只读封装：打不开、
/// 查不到镜像路径的进程（其它会话、受保护进程）一律跳过，不当作残留。
pub fn running_images_under(roots: &[PathBuf]) -> Vec<(u32, PathBuf)> {
    let roots: Vec<String> = roots
        .iter()
        .filter_map(|root| normalize_root(root))
        .collect();
    let mut found = Vec::new();
    if roots.is_empty() {
        return found;
    }
    // SAFETY: 快照句柄所有权归我们，随后由 `OwnedHandle` 关闭；`entry.dwSize` 按 API 要求初始化。
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return found;
        };
        let snapshot = OwnedHandle::from_raw(snapshot);
        let mut entry = PROCESSENTRY32W {
            dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).unwrap_or(u32::MAX),
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot.raw(), &mut entry).is_ok();
        while more {
            let pid = entry.th32ProcessID;
            if let Some(image) = process_image_path(pid) {
                let comparable = image.to_string_lossy().replace('/', "\\").to_lowercase();
                if roots.iter().any(|root| comparable.starts_with(root)) {
                    found.push((pid, image));
                }
            }
            more = Process32NextW(snapshot.raw(), &mut entry).is_ok();
        }
    }
    found
}

/// 当前进程的工作集字节数，供稳定性测试观察「应用自身内存是否持续增长」。
/// 查询失败返回 `None`（测试应把它当作测量不可用，而不是 0）。
pub fn own_working_set_bytes() -> Option<u64> {
    // SAFETY: `GetCurrentProcess` 返回伪句柄，不需要也不能关闭；`counters.cb` 按 API 要求初始化。
    unsafe {
        let mut counters = PROCESS_MEMORY_COUNTERS {
            cb: u32::try_from(size_of::<PROCESS_MEMORY_COUNTERS>()).unwrap_or(u32::MAX),
            ..Default::default()
        };
        GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb)
            .is_ok()
            .then_some(counters.WorkingSetSize as u64)
    }
}

/// 规范化成可比较小写前缀：绝对化、统一 `\`、去掉尾部斜杠后再补一个，避免
/// `C:\a\tmp` 误匹配 `C:\a\tmp-other`。`absolute` 不要求目录存在。
fn normalize_root(root: &Path) -> Option<String> {
    let absolute = std::path::absolute(root).ok()?;
    let mut text = absolute.to_string_lossy().replace('/', "\\").to_lowercase();
    while text.ends_with('\\') {
        text.pop();
    }
    text.push('\\');
    Some(text)
}

/// 只读查询进程镜像路径；打不开进程或查询失败返回 `None`。
fn process_image_path(pid: u32) -> Option<PathBuf> {
    // SAFETY: `OpenProcess` 成功时返回新句柄，所有权归我们，随后由 `OwnedHandle` 关闭。
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let handle = unsafe { OwnedHandle::from_raw(handle) };
    let mut buffer = [0u16; 1024];
    let mut len = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
    // SAFETY: `buffer` 容量为 `len`；成功时 `len` 是写入的字符数（不含 NUL）。
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle.raw(),
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        )
    };
    if ok.is_err() {
        return None;
    }
    let len = usize::try_from(len).unwrap_or(0).min(buffer.len());
    Some(PathBuf::from(String::from_utf16_lossy(&buffer[..len])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_images_under_finds_current_test_process() {
        let exe = std::env::current_exe().expect("当前测试 exe");
        let dir = exe.parent().expect("exe 应有父目录").to_path_buf();
        let found = running_images_under(&[dir]);
        assert!(
            found.iter().any(|(pid, _)| *pid == std::process::id()),
            "按镜像目录应能找到自己：{found:?}"
        );
    }

    #[test]
    fn running_images_under_with_unrelated_root_is_empty() {
        let found = running_images_under(&[PathBuf::from(r"C:\__clearner_no_such_dir__")]);
        assert!(found.is_empty(), "不相关的根不应匹配任何进程：{found:?}");
    }

    #[test]
    fn normalize_root_does_not_match_sibling_with_longer_name() {
        let root = normalize_root(Path::new(r"C:\a\tmp")).expect("规范化");
        assert_eq!(root, r"c:\a\tmp\");
        assert!(!r"c:\a\tmp-other\main.exe".starts_with(&root));
        assert!(r"c:\a\tmp\judge-1\main.exe".starts_with(&root));
    }

    #[test]
    fn own_working_set_is_positive() {
        assert!(own_working_set_bytes().is_some_and(|bytes| bytes > 0));
    }
}
