//! `judge-windows`：Windows 平台的进程执行器（ADR-016，架构 §11.2）。
//!
//! 把 `judge-core` 的 [`judge_core::ProcessExecutor`] 落到 Win32：
//! - [`spawn`]：`CreateProcessW`（挂起 → 入 Job → 恢复）+ `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`；
//! - [`job`]：Job Object（`KILL_ON_JOB_CLOSE`、UI 限制、可选进程内存上限）；
//! - [`pipes`]：overlapped 命名管道服务端交给 tokio，同步客户端交给子进程；
//! - [`env`] / [`command_line`]：环境块与 MS CRT 命令行转义；
//! - [`wer`]：崩溃对话框抑制；
//! - [`executor`]：[`WindowsExecutor`]，含 stdin EOF 的刷新/断开语义。
//!
//! 本 crate 只在 Windows 上有内容（`cfg(windows)`），其它平台编译为空壳以便 Linux 上跑
//! workspace 级 `cargo check`。所有 `unsafe` 都集中在这里（架构 §4.4）。
#![cfg(windows)]
// Win32 的出参几乎都是 `*mut T`，把局部变量的引用直接传进去是调用约定的一部分，不逐一改成 `&raw mut`。
#![allow(clippy::borrow_as_ptr)]

pub mod command_line;
pub mod env;
pub mod executor;
pub mod handle;
pub mod job;
pub mod pipes;
pub mod process;
pub mod spawn;
pub mod wer;

pub use executor::{WindowsExecutor, WindowsProcess};
