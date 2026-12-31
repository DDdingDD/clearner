//! HTTP 下载：直链按序回退、流式写盘、SHA-256 校验、已存在且哈希一致则复用。
//!
//! 直链来自官方页面调用的版本列表接口，不是文档化承诺的 API（无 SLA）：任一直链失败
//! （超时、TLS、404、哈希不符、字节数不符）就换下一个，全部失败才报错并逐条列出原因。

use std::fs;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

/// 下载结果来源：网络新下载，或本地缓存复用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchSource {
    Network,
    Cache,
}

/// 校验已有文件的 SHA-256 与字节数；不符返回 `Err(原因)`。
pub fn check_file(path: &Path, expected_sha256: &str, expected_bytes: u64) -> Result<()> {
    let actual_bytes = fs::metadata(path)
        .with_context(|| format!("读取文件属性失败: {}", path.display()))?
        .len();
    if actual_bytes != expected_bytes {
        bail!(
            "字节数不符: {}（期望 {expected_bytes}，实际 {actual_bytes}）",
            path.display()
        );
    }
    let actual = crate::util::sha256_file(path)?;
    if !actual.eq_ignore_ascii_case(expected_sha256) {
        bail!(
            "SHA-256 不符: {}（期望 {expected_sha256}，实际 {actual}）",
            path.display()
        );
    }
    Ok(())
}

fn part_path(dest: &Path) -> PathBuf {
    dest.with_extension("part")
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .build()
        .new_agent()
}

/// 从单条直链流式下载到 `dest.part`，校验哈希与字节数后原子重命名为 `dest`。
fn stream_to_file(
    url: &str,
    dest: &Path,
    expected_sha256: &str,
    expected_bytes: u64,
    timeout: Duration,
) -> Result<()> {
    let agent = agent(timeout);
    let mut resp = agent
        .get(url)
        .call()
        .with_context(|| format!("请求失败: {url}"))?;
    let part = part_path(dest);
    let file =
        fs::File::create(&part).with_context(|| format!("创建临时文件失败: {}", part.display()))?;
    let mut writer = BufWriter::with_capacity(1 << 20, file);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut total = 0u64;
    {
        let mut reader = resp.body_mut().as_reader();
        loop {
            let n = reader
                .read(&mut buf)
                .with_context(|| format!("读取响应失败: {url}"))?;
            if n == 0 {
                break;
            }
            total += n as u64;
            // 比 lock 记录的字节数多一个字节就中止：不信任直链返回的内容长度。
            if total > expected_bytes {
                let _ = fs::remove_file(&part);
                bail!("响应超过 lock 记录的字节数 {expected_bytes}: {url}");
            }
            hasher.update(&buf[..n]);
            writer
                .write_all(&buf[..n])
                .with_context(|| format!("写入临时文件失败: {}", part.display()))?;
        }
    }
    writer.flush().context("刷新临时文件失败")?;
    drop(writer);

    if total != expected_bytes {
        let _ = fs::remove_file(&part);
        bail!("响应不完整: {url}（期望 {expected_bytes} 字节，实际 {total}）");
    }
    let actual = hex::encode(hasher.finalize());
    if !actual.eq_ignore_ascii_case(expected_sha256) {
        let _ = fs::remove_file(&part);
        bail!("SHA-256 不符: {url}（期望 {expected_sha256}，实际 {actual}）");
    }
    fs::rename(&part, dest).with_context(|| format!("重命名失败: {}", dest.display()))?;
    Ok(())
}

/// 把 `dest` 准备成与 lock 一致的 `.cab`：已存在且校验通过 → `Cache`；否则按 `urls` 顺序下载。
pub fn fetch_cab(
    urls: &[String],
    dest: &Path,
    expected_sha256: &str,
    expected_bytes: u64,
    timeout: Duration,
) -> Result<FetchSource> {
    if dest.exists() {
        if check_file(dest, expected_sha256, expected_bytes).is_ok() {
            return Ok(FetchSource::Cache);
        }
        eprintln!("  缓存与 lock 不符，重新下载: {}", dest.display());
        let _ = fs::remove_file(dest);
    }

    let mut errors: Vec<String> = Vec::new();
    for url in urls {
        match stream_to_file(url, dest, expected_sha256, expected_bytes, timeout) {
            Ok(()) => {
                eprintln!("  已下载 {} <- {url}", crate::util::mib(expected_bytes));
                return Ok(FetchSource::Network);
            }
            Err(err) => {
                let _ = fs::remove_file(part_path(dest));
                errors.push(format!("{url}: {err:#}"));
            }
        }
    }
    bail!("所有直链均失败:\n{}", errors.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_file_reports_size_and_hash_mismatch() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.cab");
        fs::write(&f, b"abc").unwrap();
        check_file(
            &f,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            3,
        )
        .unwrap();
        let size_err = check_file(
            &f,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            4,
        )
        .unwrap_err()
        .to_string();
        assert!(size_err.contains("字节数不符"), "{size_err}");
        let hash_err = check_file(&f, &"0".repeat(64), 3).unwrap_err().to_string();
        assert!(hash_err.contains("SHA-256 不符"), "{hash_err}");
    }

    #[test]
    fn part_path_replaces_last_extension() {
        assert_eq!(
            part_path(Path::new("/tmp/a.x64.cab")),
            PathBuf::from("/tmp/a.x64.part")
        );
    }
}
