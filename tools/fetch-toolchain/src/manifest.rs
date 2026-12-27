//! `packaging/toolchain-manifest.json` 的数据模型。
//!
//! manifest 只声明「要什么、从哪里拿、裁掉什么」；精确版本与哈希由 `resolve` 写进
//! `packaging/toolchain.lock.json`（SRS TBD-01 / TBD-18）。

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolchainManifest {
    /// profile 名，例如 `msys2-ucrt64`；lock 与 `.toolchain/report.json` 都会带上它，防止混用。
    pub profile: String,
    /// 来源声明；首版只有 MSYS2 包集。
    pub source: Msys2Source,
    /// 包内顶层目录前缀，解压时剥离，例如 `ucrt64/`。
    pub strip_prefix: String,
    pub layout: Layout,
    /// 裁剪规则（glob：支持 `*`、`**`、`?`、`{a,b}`），匹配到的文件在解压后删除。
    pub prune: Vec<String>,
    /// `lib/` 下要保留的静态/导入库名单；不在名单内的 `lib/*.a` 一律裁掉
    /// （mingw-w64-crt 带 900 多个 Windows API 导入库，初学 C 程序只会用到十几个）。
    pub keep_libs: Vec<String>,
    /// 上游源码获取地址，按组件（去掉包前缀后的短名）归类；`_default` 为兜底。
    /// 用于生成 licenses.txt（GPL 对应源码义务，SRS TBD-18）。
    pub source_code: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Msys2Source {
    /// 固定为 `msys2`。
    pub kind: String,
    /// 仓库相对路径，例如 `mingw/ucrt64`。
    pub repo: String,
    /// 包数据库文件名（zstd 压缩的 tar），例如 `ucrt64.db`。
    pub database: String,
    /// 根包名；依赖闭包沿 `%DEPENDS%` 自动求出。
    pub root_packages: Vec<String>,
    /// 只追踪带此前缀的依赖，忽略 `so:` 与其他环境的包。
    pub package_prefix: String,
    /// 镜像列表，按顺序尝试；末尾需带 `/`。
    pub mirrors: Vec<String>,
}

/// 工具链目录布局（相对 `.toolchain/`）。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Layout {
    /// gcc 所在的 bin 目录，例如 `ucrt64/bin`。
    pub bin: String,
    /// gcc 可执行文件，例如 `ucrt64/bin/gcc.exe`。
    pub gcc: String,
    /// objdump 可执行文件，probe 用它列出学生 exe 的 DLL 导入（SRS TBD-11）。
    pub objdump: String,
}

impl ToolchainManifest {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("读取 manifest 失败: {}", path.display()))?;
        let manifest: ToolchainManifest = serde_json::from_str(&text)
            .with_context(|| format!("解析 manifest 失败: {}", path.display()))?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn msys2(&self) -> &Msys2Source {
        &self.source
    }

    fn validate(&self) -> Result<()> {
        if self.source.kind != "msys2" {
            bail!(
                "不支持的 source.kind: {}（目前只有 msys2）",
                self.source.kind
            );
        }
        if self.source.root_packages.is_empty() {
            bail!("rootPackages 不能为空");
        }
        if self.source.mirrors.is_empty() {
            bail!("mirrors 不能为空");
        }
        for mirror in &self.source.mirrors {
            if !mirror.ends_with('/') {
                bail!("镜像地址必须以 '/' 结尾: {mirror}");
            }
        }
        if !self.strip_prefix.ends_with('/') {
            bail!("stripPrefix 必须以 '/' 结尾: {}", self.strip_prefix);
        }
        if self.prune.is_empty() {
            bail!("prune 不能为空");
        }
        Ok(())
    }
}
