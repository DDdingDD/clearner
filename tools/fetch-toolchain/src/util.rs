//! 通用小工具：哈希、目录体积、时间戳、原子写文件。

use std::fs;
use std::io::{BufReader, Read};
use std::path::Path;

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

/// 计算文件的 SHA-256，返回小写十六进制。
pub fn sha256_file(path: &Path) -> Result<String> {
    let file = fs::File::open(path).with_context(|| format!("打开文件失败: {}", path.display()))?;
    let mut reader = BufReader::with_capacity(1 << 20, file);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = reader
            .read(&mut buf)
            .with_context(|| format!("读取文件失败: {}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// 递归统计目录内普通文件的总字节数与文件数（不跟随符号链接）。
pub fn dir_stats(root: &Path) -> Result<(u64, u64)> {
    let mut bytes = 0u64;
    let mut files = 0u64;
    if !root.exists() {
        return Ok((0, 0));
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries =
            fs::read_dir(&dir).with_context(|| format!("读取目录失败: {}", dir.display()))?;
        for entry in entries {
            let entry = entry?;
            let ty = entry.file_type()?;
            let path = entry.path();
            if ty.is_dir() {
                stack.push(path);
            } else if ty.is_file() {
                files += 1;
                bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    Ok((bytes, files))
}

/// 当前 UTC 时间的 RFC 3339 字符串（lock 文件用）。
pub fn now_rfc3339() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

/// 先写同目录临时文件再原子重命名，避免留下半截 lock/report。
pub fn write_atomic(path: &Path, content: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("创建目录失败: {}", parent.display()))?;
    }
    let tmp = path.with_extension("tmp-write");
    fs::write(&tmp, content).with_context(|| format!("写入临时文件失败: {}", tmp.display()))?;
    fs::rename(&tmp, path).with_context(|| format!("替换文件失败: {}", path.display()))?;
    Ok(())
}

/// 把字节数格式化成人类可读的 MiB。
#[allow(clippy::cast_precision_loss)] // 只用于展示，保留一位小数
pub fn mib(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / 1024.0 / 1024.0)
}

/// 规范化相对路径：拒绝 `..`、绝对路径与 Windows 盘符，防止包内路径穿越。
pub fn safe_relative_path(raw: &str) -> Result<&str> {
    if raw.starts_with('/') || raw.starts_with('\\') || raw.contains(':') {
        bail!("包内路径不安全（绝对路径或含盘符）: {raw}");
    }
    for seg in raw.split(['/', '\\']) {
        if seg == ".." {
            bail!("包内路径不安全（包含 ..）: {raw}");
        }
    }
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal() {
        assert!(safe_relative_path("ucrt64/bin/gcc.exe").is_ok());
        assert!(safe_relative_path("ucrt64/../../evil.exe").is_err());
        assert!(safe_relative_path("C:/Windows/system32/x.exe").is_err());
        assert!(safe_relative_path("/etc/passwd").is_err());
    }

    #[test]
    fn sha256_known_vector() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.txt");
        fs::write(&f, b"abc").unwrap();
        assert_eq!(
            sha256_file(&f).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
