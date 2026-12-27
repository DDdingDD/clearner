//! `judge-cli` 库部分：阶段 0 判题样机的三条命令都可复用（`run` / `selftest` / `probe`）。
//!
//! - [`toolchain`]：定位 GCC 工具链、构造 `JudgeService`（显式参数 → 环境变量 → 仓库默认位置）；
//! - [`fixtures`]：`tests/fixtures/*/fixture.json` 的 schema、加载与整矩阵运行（`selftest`）；
//! - [`probe`]：TBD 探针（格式符矩阵、DLL 导入、诊断语言、非 ASCII 路径、冷/热编译耗时）；
//! - [`run`]：单个请求跑一遍并输出 `JudgeReport` JSON。
//!
//! 非 Windows 平台只保证能编译（`judge-windows` 在那里是空 crate）：`toolchain::build_service`
//! 返回错误而不是 panic。

pub mod fixtures;
pub mod probe;
pub mod run;
pub mod toolchain;
