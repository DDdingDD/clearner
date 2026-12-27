//! HTTP 下载：多镜像顺序回退、流式写盘、SHA-256 校验、已存在且哈希一致则复用。
//!
//! 镜像顺序来自 manifest；任一镜像失败（超时、TLS、404、哈希不符）就换下一个，
//! 全部失败才报错，并把每个镜像的原因一起列出。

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

fn part_path(dest: &Path) -> PathBuf {
    dest.with_extension("part")
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .build()
        .new_agent()
}

/// 从单个镜像流式下载到 `dest.part`，校验哈希后原子重命名为 `dest`。
fn stream_to_file(
    url: &str,
    dest: &Path,
    expected_sha256: &str,
    max_bytes: u64,
    timeout: Duration,
) -> Result<u64> {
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
            if total > max_bytes {
                bail!("响应超过大小上限 {max_bytes} 字节: {url}");
            }
            hasher.update(&buf[..n]);
            writer
                .write_all(&buf[..n])
                .with_context(|| format!("写入临时文件失败: {}", part.display()))?;
        }
    }
    writer.flush().context("刷新临时文件失败")?;
    drop(writer);

    let actual = hex::encode(hasher.finalize());
    if !actual.eq_ignore_ascii_case(expected_sha256) {
        let _ = fs::remove_file(&part);
        bail!(
            "SHA-256 不符: {}（期望 {expected_sha256}，实际 {actual}）",
            dest.display()
        );
    }
    fs::rename(&part, dest).with_context(|| format!("重命名失败: {}", dest.display()))?;
    Ok(total)
}

/// 下载单个文件到 `dest`。`relative` 是相对镜像根的路径（如 `mingw/ucrt64/xxx.pkg.tar.zst`）。
pub fn download_file(
    mirrors: &[String],
    relative: &str,
    dest: &Path,
    expected_sha256: &str,
    max_bytes: u64,
    timeout: Duration,
) -> Result<FetchSource> {
    if dest.exists() {
        let actual = crate::util::sha256_file(dest).unwrap_or_default();
        if actual.eq_ignore_ascii_case(expected_sha256) {
            return Ok(FetchSource::Cache);
        }
        eprintln!("  缓存哈希不符，重新下载: {}", dest.display());
        let _ = fs::remove_file(dest);
    }

    let mut errors: Vec<String> = Vec::new();
    for mirror in mirrors {
        let url = format!("{mirror}{relative}");
        match stream_to_file(&url, dest, expected_sha256, max_bytes, timeout) {
            Ok(bytes) => {
                eprintln!("  已下载 {} <- {url}", crate::util::mib(bytes));
                return Ok(FetchSource::Network);
            }
            Err(err) => {
                let _ = fs::remove_file(part_path(dest));
                errors.push(format!("{url}: {err:#}"));
            }
        }
    }
    bail!("所有镜像均失败:\n{}", errors.join("\n"))
}

/// 下载到内存（包数据库用，体积小）。镜像失败时同样回退。
pub fn download_bytes(
    mirrors: &[String],
    relative: &str,
    max_bytes: u64,
    timeout: Duration,
) -> Result<Vec<u8>> {
    let agent = agent(timeout);
    let mut errors: Vec<String> = Vec::new();
    for mirror in mirrors {
        let url = format!("{mirror}{relative}");
        let mut resp = match agent.get(&url).call() {
            Ok(resp) => resp,
            Err(err) => {
                errors.push(format!("{url}: {err}"));
                continue;
            }
        };
        let mut bytes = Vec::new();
        let read = resp
            .body_mut()
            .with_config()
            .limit(max_bytes)
            .reader()
            .read_to_end(&mut bytes);
        match read {
            Ok(_) if !bytes.is_empty() => return Ok(bytes),
            Ok(_) => errors.push(format!("{url}: 响应为空")),
            Err(err) => errors.push(format!("{url}: {err}")),
        }
    }
    bail!("所有镜像均失败:\n{}", errors.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_path_replaces_last_extension() {
        assert_eq!(
            part_path(Path::new("/tmp/a.pkg.tar.zst")),
            PathBuf::from("/tmp/a.pkg.tar.part")
        );
    }
}
