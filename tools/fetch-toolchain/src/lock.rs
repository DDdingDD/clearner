//! `packaging/toolchain.lock.json` 的数据模型：精确版本 + 仓库元数据里的 SHA-256 + 许可证。
//!
//! lock 提交进仓库，保证开发机与 CI 拿到位元一致的工具链；哈希来自 MSYS2 包数据库
//! 的 `%SHA256SUM%`，而不是下载后自算自认。

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolchainLock {
    pub profile: String,
    pub generated_at: String,
    /// 生成 lock 时使用的镜像；fetch 时不必与之一致。
    pub repository: String,
    pub packages: Vec<LockedPackage>,
    pub total_compressed_bytes: u64,
    pub total_installed_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockedPackage {
    pub name: String,
    pub version: String,
    pub filename: String,
    pub sha256: String,
    /// SPDX 表达式，来自包数据库 `%LICENSE%`。
    pub license: String,
    pub url: Option<String>,
    pub compressed_bytes: u64,
    pub installed_bytes: u64,
    pub depends: Vec<String>,
}

impl ToolchainLock {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("读取 lock 失败: {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("解析 lock 失败: {}", path.display()))
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        let mut json = serde_json::to_string_pretty(self)?;
        json.push('\n');
        crate::util::write_atomic(path, json.as_bytes())
    }
}
