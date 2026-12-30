//! 工具链定位、安装自检（INS-003 三段；架构 §11.4）与 `JudgeService` 构造（从 `judge-cli` 移植；ADR-017：只认绝对路径，不读 `PATH`）。
//!
//! 定位顺序：显式目录 → `CLEARNER_TOOLCHAIN_DIR` → 从可执行文件所在目录向上找 `.toolchain/ucrt64`
//! （开发态 `target/debug` 会一路找到仓库根）→ 从当前工作目录向上。
//!
//! 自检三段：(a) 启动期 [`read_manifest`] + [`check_key_files`]（关键文件存在与大小，毫秒级）；
//! (b) [`verify_full`] 全量 SHA-256（`spawn_blocking`，字节进度回调，关闸可中止）；(c) 每次 `start_judge` 前
//! [`precheck`] 重算清单指纹与缓存比对。清单 `.toolchain/files.json` 由 `tools/fetch-toolchain` 写出，
//! 结构与指纹算法与 `tools/fetch-toolchain/src/files.rs` 同形（共用夹具 `tests/fixtures/toolchain-files/minimal/`）。

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use judge_core::service::JudgeService;
#[cfg(windows)]
use judge_core::service::ToolchainConfig;
use judge_core::{OperationError, OperationErrorCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const TOOLCHAIN_ENV: &str = "CLEARNER_TOOLCHAIN_DIR";

/// 学生程序 / 编译器共用的最小环境（编译期 `PATH` 由 `ToolchainConfig::compile_env` 加上）。
pub fn base_env() -> Vec<(String, String)> {
    let systemroot = std::env::var("SYSTEMROOT").unwrap_or_else(|_| r"C:\Windows".to_string());
    vec![
        ("SYSTEMROOT".to_string(), systemroot.clone()),
        ("WINDIR".to_string(), systemroot),
    ]
}

/// 去掉 `canonicalize` 带来的 `\\?\` 前缀（`CreateProcessW` 与 gcc 参数都用普通路径）。
pub fn plain_path(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    text.strip_prefix(r"\\?\")
        .map_or_else(|| path.to_path_buf(), PathBuf::from)
}

/// 候选根目录（含 `bin/gcc.exe`）是否是一套可用的工具链。
pub fn looks_like_toolchain(dir: &Path) -> bool {
    dir.join("bin").join("gcc.exe").is_file()
}

/// 按默认顺序定位工具链；桌面端没有命令行参数，所以没有「显式目录」来源。
pub fn locate() -> Result<PathBuf, OperationError> {
    let exe_start = exe_start();
    let cwd_start = cwd_start();
    locate_with(
        std::env::var_os(TOOLCHAIN_ENV),
        exe_start.as_deref(),
        cwd_start.as_deref(),
    )
}

/// 各来源由调用方注入，便于不改进程全局环境就能测试。
pub(crate) fn locate_with(
    env_dir: Option<OsString>,
    exe_start: Option<&Path>,
    cwd_start: Option<&Path>,
) -> Result<PathBuf, OperationError> {
    if let Some(dir) = env_dir {
        let dir = absolute(&PathBuf::from(dir))?;
        if !looks_like_toolchain(&dir) {
            return Err(unavailable(
                "CLEARNER_TOOLCHAIN_DIR 指向的目录不是 ucrt64 工具链（缺 bin/gcc.exe）",
                serde_json::json!({ "dir": dir.to_string_lossy(), "source": "env" }),
            ));
        }
        return Ok(dir);
    }
    if let Some(found) = exe_start.and_then(walk_up) {
        return Ok(found);
    }
    if let Some(found) = cwd_start.and_then(walk_up) {
        return Ok(found);
    }
    Err(unavailable(
        "未找到 GCC 工具链：请先运行 fetch-toolchain，或用 CLEARNER_TOOLCHAIN_DIR 指定 ucrt64 目录",
        serde_json::json!({ "source": "none", "env": TOOLCHAIN_ENV }),
    ))
}

fn exe_start() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(plain_path))
}

fn cwd_start() -> Option<PathBuf> {
    std::env::current_dir().ok().map(|dir| plain_path(&dir))
}

fn absolute(dir: &Path) -> Result<PathBuf, OperationError> {
    std::path::absolute(dir)
        .map(|path| plain_path(&path))
        .map_err(|e| {
            unavailable(
                "无法解析工具链目录",
                serde_json::json!({ "dir": dir.to_string_lossy(), "ioError": e.to_string() }),
            )
        })
}

/// 从 `start` 逐级向上找 `.toolchain/ucrt64`。
fn walk_up(start: &Path) -> Option<PathBuf> {
    let mut dir = Some(start);
    while let Some(current) = dir {
        let candidate = current.join(".toolchain").join("ucrt64");
        if looks_like_toolchain(&candidate) {
            return Some(plain_path(&candidate));
        }
        dir = current.parent();
    }
    None
}

pub(crate) fn unavailable(message: impl Into<String>, detail: serde_json::Value) -> OperationError {
    OperationError::new(OperationErrorCode::ToolchainUnavailable, message).with_detail(detail)
}

/// 用工具链目录建判题服务；内存上限映射到 Job Object（TBD-03 默认开启）。
#[cfg(windows)]
pub fn build_service(toolchain_dir: &Path, temp_root: &Path) -> Arc<JudgeService> {
    let gcc = toolchain_dir.join("bin").join("gcc.exe");
    Arc::new(JudgeService::new(
        Arc::new(judge_windows::WindowsExecutor::new().with_memory_limit(true)),
        ToolchainConfig::with_default_flags(gcc, base_env()),
        temp_root.to_path_buf(),
    ))
}

/// 非 Windows 平台没有判题执行器（架构 §18.2）。
#[cfg(not(windows))]
pub fn build_service(_toolchain_dir: &Path, _temp_root: &Path) -> Arc<JudgeService> {
    unreachable!("非 Windows 平台不构造判题服务")
}

// ---------------------------------------------------------------- 安装自检（INS-003；架构 §11.4）

/// 清单文件名，位于工具链目录的父目录（`.toolchain/files.json`）。
pub const FILES_FILE: &str = "files.json";
/// 支持的清单结构版本。
const FILES_SCHEMA: u32 = 1;
/// 失败明细每个列表最多保留的条数（前端只展示前 20 条）。
pub const INTEGRITY_DETAIL_LIMIT: usize = 50;
/// 全量校验每处理这么多文件查一次中止标志。
const ABORT_CHECK_EVERY: usize = 256;

/// 与 `tools/fetch-toolchain::files::FileManifest` 同形（`deny_unknown_fields`：两侧必须一起改）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolchainFiles {
    pub schema: u32,
    pub profile: String,
    pub generated_at: String,
    /// 生成这份工具链所依据的 `toolchain.lock.json` 的 SHA-256（缓存键三元组之一）。
    pub lock_sha256: String,
    /// 工具链目录名（`ucrt64`），必须与定位到的目录同名。
    pub root: String,
    pub file_count: u64,
    pub total_bytes: u64,
    /// 相对工具链根的路径（`/` 分隔）→ 大小与哈希。
    pub files: BTreeMap<String, ToolchainFileEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolchainFileEntry {
    pub bytes: u64,
    pub sha256: String,
}

/// 一次通过 (b) 级校验的记录：写进 `app_settings` 当缓存，键是「应用版本 + lock 哈希 + 清单指纹」三元组
/// （架构 §11.4：结果按工具链版本缓存；应用升级后重算）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityRecord {
    pub fingerprint: String,
    pub lock_sha256: String,
    pub app_version: String,
    pub verified_at: String,
    pub file_count: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSizeMismatch {
    pub path: String,
    pub expected_bytes: u64,
    pub actual_bytes: u64,
}

/// 自检失败的明细（架构 §11.4「记录版本和故障摘要」）：`stage` 说明在哪一段发现，
/// 列表只保留前 [`INTEGRITY_DETAIL_LIMIT`] 条，`truncated` 表示还有更多。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolchainIntegrityDetail {
    /// `manifest`（清单缺失 / 损坏 / 根目录不符）、`manifest-changed`（判题前置检查发现清单变了）、
    /// `key-files`（(a) 级关键文件）、`full`（(b) 级全量哈希）、`internal`（校验任务异常）。
    pub stage: String,
    /// `manifest` 段的细分：`missing` / `invalid` / `root-mismatch`。
    pub reason: Option<String>,
    pub missing: Vec<String>,
    pub unreadable: Vec<String>,
    pub size_mismatch: Vec<FileSizeMismatch>,
    pub hash_mismatch: Vec<String>,
    pub truncated: bool,
}

impl ToolchainIntegrityDetail {
    pub fn stage(stage: &str) -> Self {
        Self {
            stage: stage.to_string(),
            ..Self::default()
        }
    }

    pub fn manifest(reason: &str) -> Self {
        Self {
            reason: Some(reason.to_string()),
            ..Self::stage("manifest")
        }
    }

    pub fn problem_count(&self) -> usize {
        self.missing.len()
            + self.unreadable.len()
            + self.size_mismatch.len()
            + self.hash_mismatch.len()
    }

    pub fn is_clean(&self) -> bool {
        self.problem_count() == 0
    }

    /// 每个列表截到 [`INTEGRITY_DETAIL_LIMIT`]；任一被截则 `truncated = true`。
    fn truncate_lists(&mut self) {
        fn cut<T>(items: &mut Vec<T>) -> bool {
            if items.len() > INTEGRITY_DETAIL_LIMIT {
                items.truncate(INTEGRITY_DETAIL_LIMIT);
                return true;
            }
            false
        }
        self.truncated = cut(&mut self.missing)
            | cut(&mut self.unreadable)
            | cut(&mut self.size_mismatch)
            | cut(&mut self.hash_mismatch);
    }
}

/// (b) 级全量校验的结论。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FullVerify {
    Intact,
    Damaged(ToolchainIntegrityDetail),
    /// 关闸中止：没有结论，不写缓存、不改状态。
    Aborted,
}

/// `.toolchain/files.json` 的路径：工具链目录的父目录。
pub fn files_path(toolchain_dir: &Path) -> PathBuf {
    toolchain_dir.parent().map_or_else(
        || toolchain_dir.join(FILES_FILE),
        |parent| parent.join(FILES_FILE),
    )
}

impl ToolchainFiles {
    /// 读 `toolchain_dir` 父目录的 `files.json` 并核对内部一致性；任何问题都是 `stage: manifest`。
    #[allow(clippy::result_large_err)] // 明细要原样进 DTO 与事件；装箱只多一层解引用
    pub fn read(toolchain_dir: &Path) -> Result<Self, ToolchainIntegrityDetail> {
        let text = match fs::read_to_string(files_path(toolchain_dir)) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(ToolchainIntegrityDetail::manifest("missing"));
            }
            Err(_) => return Err(ToolchainIntegrityDetail::manifest("invalid")),
        };
        let files: Self = serde_json::from_str(&text)
            .map_err(|_| ToolchainIntegrityDetail::manifest("invalid"))?;
        files
            .validate()
            .map_err(|_| ToolchainIntegrityDetail::manifest("invalid"))?;
        let root = toolchain_dir
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().to_string());
        if files.root != root {
            return Err(ToolchainIntegrityDetail::manifest("root-mismatch"));
        }
        Ok(files)
    }

    /// 内部一致性：schema、计数与总量相符；路径是安全的相对路径且只用 `/`；`root` 是单层目录名。
    fn validate(&self) -> Result<(), String> {
        if self.schema != FILES_SCHEMA {
            return Err(format!("schema {} 不是支持的 {FILES_SCHEMA}", self.schema));
        }
        if self.file_count != u64::try_from(self.files.len()).unwrap_or(u64::MAX) {
            return Err("fileCount 与 files 条数不符".to_string());
        }
        if self.total_bytes != self.files.values().map(|e| e.bytes).sum::<u64>() {
            return Err("totalBytes 与 files 之和不符".to_string());
        }
        if self.root.is_empty() || self.root.contains(['/', '\\', ':']) {
            return Err("root 必须是单层目录名".to_string());
        }
        for (path, entry) in &self.files {
            let unsafe_path = path.contains('\\')
                || path.contains(':')
                || path.starts_with('/')
                || path.split('/').any(|seg| seg.is_empty() || seg == "..");
            if unsafe_path {
                return Err(format!("不安全的清单路径: {path}"));
            }
            if entry.sha256.len() != 64 || !entry.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("哈希不是 64 位十六进制: {path}"));
            }
        }
        Ok(())
    }

    /// 与 fetch-toolchain 同一算法：对 `files` 按 key 字节序拼接 `"{path}\0{sha256}\n"` 做 SHA-256。
    pub fn fingerprint(&self) -> String {
        let mut hasher = Sha256::new();
        for (path, entry) in &self.files {
            hasher.update(path.as_bytes());
            hasher.update(b"\0");
            hasher.update(entry.sha256.to_ascii_lowercase().as_bytes());
            hasher.update(b"\n");
        }
        hex::encode(hasher.finalize())
    }

    /// 关键文件：`bin/` 下的全部条目 + 文件名以 `cc1` 开头的条目（编译器驱动 / 汇编器 / 链接器 / C 前端）。
    /// 只看清单，不枚举磁盘。
    pub fn key_files(&self) -> impl Iterator<Item = (&String, &ToolchainFileEntry)> {
        self.files.iter().filter(|(path, _)| {
            path.starts_with("bin/")
                || Path::new(path.as_str())
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("cc1"))
        })
    }
}

impl IntegrityRecord {
    pub fn from_files(app_version: &str, files: &ToolchainFiles, verified_at: String) -> Self {
        Self {
            fingerprint: files.fingerprint(),
            lock_sha256: files.lock_sha256.clone(),
            app_version: app_version.to_string(),
            verified_at,
            file_count: files.file_count,
            total_bytes: files.total_bytes,
        }
    }

    /// 缓存命中：应用版本、lock 哈希、清单指纹三者都相同。
    pub fn matches(&self, app_version: &str, files: &ToolchainFiles) -> bool {
        self.app_version == app_version
            && self.lock_sha256 == files.lock_sha256
            && self.fingerprint == files.fingerprint()
    }
}

/// (a) 级：关键文件存在且大小与清单一致（不读内容，毫秒级）。
#[allow(clippy::result_large_err)] // 明细要原样进 DTO 与事件；装箱只多一层解引用
pub fn check_key_files(dir: &Path, files: &ToolchainFiles) -> Result<(), ToolchainIntegrityDetail> {
    let mut detail = ToolchainIntegrityDetail::stage("key-files");
    for (path, entry) in files.key_files() {
        check_file(dir, path, entry, &mut detail, false);
    }
    if detail.is_clean() {
        Ok(())
    } else {
        detail.truncate_lists();
        Err(detail)
    }
}

/// (c) 级判题前置检查：重读清单，指纹与 lock 哈希必须与缓存的校验记录一致（架构 §11.4 < 50 ms）。
#[allow(clippy::result_large_err)] // 明细要原样进 DTO 与事件；装箱只多一层解引用
pub fn precheck(
    dir: &Path,
    record: &IntegrityRecord,
) -> Result<ToolchainFiles, ToolchainIntegrityDetail> {
    let files = ToolchainFiles::read(dir)?;
    if files.fingerprint() != record.fingerprint || files.lock_sha256 != record.lock_sha256 {
        return Err(ToolchainIntegrityDetail::stage("manifest-changed"));
    }
    Ok(files)
}

/// (b) 级：逐文件大小 + SHA-256。每 [`ABORT_CHECK_EVERY`] 个文件查一次 `aborted`（关闸即中止），
/// 每处理完一个文件按字节回调 `(done, total)`。
pub fn verify_full(
    dir: &Path,
    files: &ToolchainFiles,
    aborted: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(u64, u64),
) -> FullVerify {
    if aborted() {
        return FullVerify::Aborted;
    }
    let mut detail = ToolchainIntegrityDetail::stage("full");
    let mut done = 0u64;
    for (index, (path, entry)) in files.files.iter().enumerate() {
        if index % ABORT_CHECK_EVERY == 0 && index > 0 && aborted() {
            return FullVerify::Aborted;
        }
        check_file(dir, path, entry, &mut detail, true);
        done += entry.bytes;
        progress(done, files.total_bytes);
    }
    if detail.is_clean() {
        FullVerify::Intact
    } else {
        detail.truncate_lists();
        FullVerify::Damaged(detail)
    }
}

/// 单文件核对：`hash = false` 只查存在与大小（(a) 级）；`hash = true` 再比 SHA-256。
fn check_file(
    dir: &Path,
    path: &str,
    entry: &ToolchainFileEntry,
    detail: &mut ToolchainIntegrityDetail,
    hash: bool,
) {
    let full = dir.join(path);
    let meta = match fs::metadata(&full) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            detail.missing.push(path.to_string());
            return;
        }
        Err(_) => {
            detail.unreadable.push(path.to_string());
            return;
        }
    };
    // 路径上有东西但不是普通文件（目录、断链）：算「无法读取」而不是「缺失」。
    if !meta.is_file() {
        detail.unreadable.push(path.to_string());
        return;
    }
    if meta.len() != entry.bytes {
        detail.size_mismatch.push(FileSizeMismatch {
            path: path.to_string(),
            expected_bytes: entry.bytes,
            actual_bytes: meta.len(),
        });
        return;
    }
    if !hash {
        return;
    }
    match hash_file(&full) {
        Ok(actual) if actual.eq_ignore_ascii_case(&entry.sha256) => {}
        Ok(_) => detail.hash_mismatch.push(path.to_string()),
        Err(_) => detail.unreadable.push(path.to_string()),
    }
}

fn hash_file(path: &Path) -> std::io::Result<String> {
    let mut reader = BufReader::with_capacity(1 << 20, fs::File::open(path)?);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_toolchain(root: &Path) -> PathBuf {
        let toolchain = root.join("tc");
        let bin = toolchain.join("bin");
        std::fs::create_dir_all(&bin).expect("创建工具链 bin 目录");
        std::fs::write(bin.join("gcc.exe"), b"").expect("创建模拟 gcc");
        toolchain
    }

    #[test]
    fn env_relative_path_resolves_to_absolute() {
        let temp = tempfile::tempdir().expect("临时目录");
        let toolchain = fake_toolchain(temp.path());
        let found = locate_with(Some(OsString::from(toolchain.clone())), None, None)
            .expect("环境变量路径应被解析");
        assert!(found.is_absolute());
        assert_eq!(found, toolchain);
    }

    #[test]
    fn walks_up_from_exe_then_cwd() {
        let temp = tempfile::tempdir().expect("临时目录");
        let work = temp.path().join("a").join("b");
        std::fs::create_dir_all(&work).expect("创建工作目录");
        let nested = work.join(".toolchain").join("ucrt64");
        std::fs::create_dir_all(nested.join("bin")).expect("创建嵌套工具链");
        std::fs::write(nested.join("bin").join("gcc.exe"), b"").expect("创建模拟 gcc");

        let exe_dir = work.join("target").join("debug");
        let found =
            locate_with(None, Some(&exe_dir), Some(temp.path())).expect("应从 exe 目录向上找到");
        assert_eq!(found, nested);
    }

    #[test]
    fn missing_toolchain_is_toolchain_unavailable() {
        let temp = tempfile::tempdir().expect("临时目录");
        let err = locate_with(None, Some(temp.path()), None).expect_err("应失败");
        assert_eq!(err.code, OperationErrorCode::ToolchainUnavailable);
        assert!(!err.retryable);
    }

    // ------------------------------------------------ 安装自检

    fn fixture_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("fixtures")
            .join("toolchain-files")
            .join("minimal")
            .join("ucrt64")
    }

    /// 把夹具（`files.json` + `ucrt64/`）复制到临时目录，返回可变形的工具链目录。
    fn fixture_copy() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().expect("临时目录");
        let src = fixture_dir();
        std::fs::copy(
            src.parent().unwrap().join("files.json"),
            temp.path().join("files.json"),
        )
        .expect("复制清单");
        let dir = temp.path().join("ucrt64");
        copy_tree(&src, &dir);
        (temp, dir)
    }

    fn copy_tree(src: &Path, dest: &Path) {
        std::fs::create_dir_all(dest).expect("创建目录");
        for entry in std::fs::read_dir(src).expect("读目录") {
            let entry = entry.expect("目录项");
            let target = dest.join(entry.file_name());
            if entry.file_type().expect("类型").is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), target).expect("复制文件");
            }
        }
    }

    #[test]
    fn fixture_manifest_parses_with_pinned_fingerprint_and_key_files() {
        let files = ToolchainFiles::read(&fixture_dir()).expect("夹具清单应可读");
        assert_eq!(files.file_count, 4);
        assert_eq!(files.total_bytes, 62);
        // 与 fetch-toolchain 的固定向量相同：两侧指纹算法必须一致。
        assert_eq!(
            files.fingerprint(),
            "bb30c934aee66599163cf57834809728d79afb8d806855422712838e2cf7c87d"
        );
        let keys: Vec<&str> = files.key_files().map(|(p, _)| p.as_str()).collect();
        assert_eq!(
            keys,
            [
                "bin/cc1.exe",
                "bin/gcc.exe",
                "lib/gcc/x86_64-w64-mingw32/15.2.0/cc1.exe"
            ]
        );
    }

    #[test]
    fn read_manifest_reports_missing_invalid_and_root_mismatch() {
        let temp = tempfile::tempdir().expect("临时目录");
        let dir = temp.path().join("ucrt64");
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            ToolchainFiles::read(&dir),
            Err(ToolchainIntegrityDetail::manifest("missing"))
        );

        std::fs::write(temp.path().join("files.json"), b"{ not json").unwrap();
        assert_eq!(
            ToolchainFiles::read(&dir),
            Err(ToolchainIntegrityDetail::manifest("invalid"))
        );

        // 清单合法但 root 与目录名不符（清单描述的是别的目录）。
        std::fs::copy(
            fixture_dir().parent().unwrap().join("files.json"),
            temp.path().join("files.json"),
        )
        .unwrap();
        let other = temp.path().join("mingw64");
        std::fs::create_dir_all(&other).unwrap();
        assert_eq!(
            ToolchainFiles::read(&other),
            Err(ToolchainIntegrityDetail::manifest("root-mismatch"))
        );

        // 计数不符也是 invalid。
        let mut files = ToolchainFiles::read(&fixture_dir()).unwrap();
        files.file_count += 1;
        assert!(files.validate().is_err());
    }

    #[test]
    fn key_files_check_passes_then_catches_missing_and_size() {
        let (_temp, dir) = fixture_copy();
        let files = ToolchainFiles::read(&dir).unwrap();
        assert!(check_key_files(&dir, &files).is_ok());

        // lib/libc.a 不是关键文件：动了它 (a) 级发现不了，留给 (b) 级。
        std::fs::write(dir.join("lib/libc.a"), b"x").unwrap();
        assert!(check_key_files(&dir, &files).is_ok());

        std::fs::write(dir.join("bin/gcc.exe"), b"ab").unwrap();
        std::fs::remove_file(dir.join("bin/cc1.exe")).unwrap();
        let detail = check_key_files(&dir, &files).expect_err("关键文件损坏应报错");
        assert_eq!(detail.stage, "key-files");
        assert_eq!(detail.missing, vec!["bin/cc1.exe".to_string()]);
        assert_eq!(detail.size_mismatch.len(), 1);
        assert_eq!(detail.size_mismatch[0].path, "bin/gcc.exe");
        assert_eq!(detail.size_mismatch[0].expected_bytes, 3);
        assert_eq!(detail.size_mismatch[0].actual_bytes, 2);
        assert!(!detail.truncated);
    }

    #[test]
    fn full_verify_catches_same_size_tamper_and_reports_progress() {
        let (_temp, dir) = fixture_copy();
        let files = ToolchainFiles::read(&dir).unwrap();
        let mut progress = Vec::new();
        let intact = verify_full(&dir, &files, &|| false, &mut |d, t| progress.push((d, t)));
        assert_eq!(intact, FullVerify::Intact);
        assert_eq!(progress.last().copied(), Some((62, 62)));

        // 同大小篡改：(a) 级看不出，(b) 级必须抓到；缺一个文件同样进明细。
        std::fs::write(dir.join("bin/cc1.exe"), "0".repeat(56)).unwrap();
        std::fs::remove_file(dir.join("lib/libc.a")).unwrap();
        assert!(check_key_files(&dir, &files).is_ok());
        let outcome = verify_full(&dir, &files, &|| false, &mut |_, _| {});
        let FullVerify::Damaged(detail) = outcome else {
            panic!("应报告损坏: {outcome:?}");
        };
        assert_eq!(detail.stage, "full");
        assert_eq!(detail.hash_mismatch, vec!["bin/cc1.exe".to_string()]);
        assert_eq!(detail.missing, vec!["lib/libc.a".to_string()]);
        assert_eq!(detail.problem_count(), 2);
        assert!(!detail.truncated);

        // 关闸中止：没有结论。
        assert_eq!(
            verify_full(&dir, &files, &|| true, &mut |_, _| {}),
            FullVerify::Aborted
        );
    }

    #[test]
    fn detail_lists_are_truncated() {
        let mut detail = ToolchainIntegrityDetail::stage("full");
        for i in 0..(INTEGRITY_DETAIL_LIMIT + 3) {
            detail.missing.push(format!("m{i}"));
            detail.hash_mismatch.push(format!("h{i}"));
        }
        detail.truncate_lists();
        assert_eq!(detail.missing.len(), INTEGRITY_DETAIL_LIMIT);
        assert_eq!(detail.hash_mismatch.len(), INTEGRITY_DETAIL_LIMIT);
        assert!(detail.truncated);
        let mut small = ToolchainIntegrityDetail::stage("full");
        small.missing.push("a".to_string());
        small.truncate_lists();
        assert!(!small.truncated);
    }

    #[test]
    fn precheck_matches_record_then_detects_manifest_change() {
        let (temp, dir) = fixture_copy();
        let files = ToolchainFiles::read(&dir).unwrap();
        let record =
            IntegrityRecord::from_files("0.1.0", &files, "2026-12-30T00:00:00Z".to_string());
        assert!(record.matches("0.1.0", &files));
        assert!(!record.matches("0.2.0", &files), "应用版本变更应让缓存失效");
        assert!(precheck(&dir, &record).is_ok());

        // 清单里换一个哈希（模拟重新 fetch 了不同内容）：指纹变 → manifest-changed。
        let path = temp.path().join("files.json");
        let text = std::fs::read_to_string(&path).unwrap().replace(
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            &"0".repeat(64),
        );
        std::fs::write(&path, text).unwrap();
        assert_eq!(
            precheck(&dir, &record),
            Err(ToolchainIntegrityDetail::stage("manifest-changed"))
        );
    }
}
