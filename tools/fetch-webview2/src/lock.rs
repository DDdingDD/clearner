//! `packaging/webview2.lock.json` 的数据模型：固定版运行时的精确版本、直链、SHA-256 与字节数。
//!
//! lock 提交进仓库，开发机与 CI 据此拿到位置元一致的运行时。直链来自官方下载页自己调用的
//! 版本列表接口（`versionsApi`），不是文档化承诺的 API，所以 `urls` 允许多条按序回退，
//! 本地也可以用 `fetch --cab` 直接喂已下载的 `.cab`。SHA-256 与字节数只填 `hash --cab` 的实测输出。

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// `targetDir` 必须是纯相对名（如 `.webview2/EBWebView`）：tauri-build 把 `fixedRuntime.path`
/// 原样塞进资源列表（相对 `apps/desktop/src-tauri`），运行期再 `exe_dir.join(path)` 设
/// `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER`。带 `..` 会被资源复制改名成 `_up_`，带绝对路径直接失效。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Webview2Lock {
    pub schema: u32,
    pub product: String,
    pub arch: String,
    pub version: String,
    pub file_name: String,
    pub sha256: String,
    pub bytes: u64,
    /// 按序回退的直链；全部失败才报错。
    pub urls: Vec<String>,
    pub download_page: String,
    /// 官方下载页读取版本列表用的接口（直链的出处，便于复核与更新 lock）。
    pub versions_api: String,
    /// 许可名称（gen-notices 的 `license` 字段；非空）。
    pub license: String,
    /// 许可全文（相对仓库根；gen-notices 据此内嵌）。
    pub license_file: String,
    /// 许可全文的来源地址（英文在前、中文在后）。
    pub license_source: Vec<String>,
    /// 解压后定位运行时目录用的标记文件（cab 内目录层级不保证，按标记找）。
    pub marker_exe: String,
    /// 运行时目录，相对 `apps/desktop/src-tauri`；最后一层就是 `--dest` 下的目录名。
    pub target_dir: String,
    /// 解压后的文件数与总字节数（`fetch` 实测写入；`verify` 据此发现少文件 / 多文件）。
    pub installed: InstalledStats,
}

/// 解压结果统计；没有逐文件清单（WebView2 不像编译工具链那样参与 INS-003 完整性校验）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstalledStats {
    pub file_count: u64,
    pub total_bytes: u64,
}

impl Webview2Lock {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("读取 lock 失败: {}", path.display()))?;
        let lock: Self = serde_json::from_str(&text)
            .with_context(|| format!("解析 lock 失败: {}", path.display()))?;
        lock.validate()?;
        Ok(lock)
    }

    /// 结构不变量：schema、哈希形态、字节数、链接、许可、目录名、解压统计。
    /// lock 由人按 `hash --cab` 与 `fetch` 的输出手工维护，不提供 `write`。
    pub fn validate(&self) -> Result<()> {
        if self.schema != 1 {
            bail!("不支持的 schema: {}（只认 1）", self.schema);
        }
        if self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            bail!("sha256 必须是 64 位小写十六进制: {}", self.sha256);
        }
        if self.bytes == 0 {
            bail!("bytes 必须大于 0");
        }
        if self.urls.is_empty() {
            bail!("urls 不能为空");
        }
        for url in &self.urls {
            if !url.starts_with("https://") {
                bail!("urls 只允许 https: {url}");
            }
        }
        if self.license.trim().is_empty() || self.license_file.trim().is_empty() {
            bail!("license 与 licenseFile 不能为空");
        }
        if self.marker_exe.is_empty() {
            bail!("markerExe 不能为空");
        }
        let target = Path::new(&self.target_dir);
        if target.is_absolute()
            || !target.is_relative()
            || target
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            bail!(
                "targetDir 必须是纯相对路径（不含 `..`、`.`、盘符）: {}",
                self.target_dir
            );
        }
        if self.runtime_dir_name().is_none() {
            bail!("targetDir 缺少目录名: {}", self.target_dir);
        }
        if self.license_source.is_empty() {
            bail!("licenseSource 不能为空");
        }
        if self.installed.file_count == 0 || self.installed.total_bytes == 0 {
            bail!("installed.fileCount / installed.totalBytes 必须大于 0（fetch 实测后填入）");
        }
        Ok(())
    }

    /// `targetDir` 的最后一层：`fetch` 把运行时装到 `<dest>/<这一层>`，与 Tauri 约定的
    /// `.webview2/EBWebView` 里的 `EBWebView` 同名。
    pub fn runtime_dir_name(&self) -> Option<&str> {
        Path::new(&self.target_dir)
            .file_name()
            .and_then(|n| n.to_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Webview2Lock {
        Webview2Lock {
            schema: 1,
            product: "Microsoft Edge WebView2 Fixed Version Runtime".to_string(),
            arch: "x64".to_string(),
            version: "159.0.4402.78".to_string(),
            file_name: "Microsoft.WebView2.FixedVersionRuntime.159.0.4402.78.x64.cab".to_string(),
            sha256: "d54077f554cd2c9091184320396a4264dc21507c21c5985b487287ab9840682a".to_string(),
            bytes: 437_108_272,
            urls: vec!["https://example.invalid/a.cab".to_string()],
            download_page: "https://developer.microsoft.com/en-us/microsoft-edge/webview2"
                .to_string(),
            versions_api: "https://developer.microsoft.com/microsoft-edge/api/webview2".to_string(),
            license: "Microsoft Edge WebView2 Runtime (Fixed Version) license terms".to_string(),
            license_file: "packaging/webview2-license.txt".to_string(),
            license_source: vec!["https://example.invalid/eula?locale=en-us".to_string()],
            marker_exe: "msedgewebview2.exe".to_string(),
            target_dir: ".webview2/EBWebView".to_string(),
            installed: InstalledStats {
                file_count: 258,
                total_bytes: 984_237_682,
            },
        }
    }

    #[test]
    fn round_trip_keeps_camel_case_fields() {
        let lock = sample();
        let json = serde_json::to_string_pretty(&lock).unwrap();
        for key in [
            "\"schema\": 1",
            "\"fileName\"",
            "\"sha256\"",
            "\"targetDir\"",
            "\"markerExe\"",
            "\"licenseFile\"",
            "\"installed\": {",
            "\"fileCount\": 258",
        ] {
            assert!(json.contains(key), "缺 {key}:\n{json}");
        }
        let back: Webview2Lock = serde_json::from_str(&json).unwrap();
        assert_eq!(back.target_dir, lock.target_dir);
        assert_eq!(back.runtime_dir_name(), Some("EBWebView"));
    }

    #[test]
    fn repo_lock_parses_and_validates() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packaging/webview2.lock.json");
        let lock = Webview2Lock::load(&path).expect("仓库里的 webview2.lock.json 应合法");
        assert_eq!(lock.arch, "x64");
        assert_eq!(lock.target_dir, ".webview2/EBWebView");
        assert!(
            lock.file_name.contains(&lock.version),
            "fileName 应含版本号"
        );
        assert!(lock.urls[0].ends_with(&lock.file_name));
    }

    #[test]
    fn unknown_field_is_rejected() {
        let json = serde_json::to_string_pretty(&sample()).unwrap();
        let text = json.replacen("{\n", "{\n  \"extra\": true,\n", 1);
        assert_ne!(text, json);
        assert!(serde_json::from_str::<Webview2Lock>(&text).is_err());
    }

    #[test]
    fn validate_rejects_bad_hash_bytes_urls_and_target() {
        let mut lock = sample();
        lock.sha256 = "ABC".to_string();
        assert!(lock.validate().is_err());

        let mut lock = sample();
        lock.bytes = 0;
        assert!(lock.validate().is_err());

        let mut lock = sample();
        lock.urls.clear();
        assert!(lock.validate().is_err());

        let mut lock = sample();
        lock.urls = vec!["http://example.invalid/a.cab".to_string()];
        assert!(lock.validate().is_err());

        let mut lock = sample();
        lock.target_dir = ".webview2/../EBWebView".to_string();
        assert!(lock.validate().is_err());

        let mut lock = sample();
        lock.target_dir = "C:/webview2/EBWebView".to_string();
        assert!(lock.validate().is_err());

        let mut lock = sample();
        lock.license = "  ".to_string();
        assert!(lock.validate().is_err());

        let mut lock = sample();
        lock.schema = 2;
        assert!(lock.validate().is_err());

        let mut lock = sample();
        lock.installed.file_count = 0;
        assert!(lock.validate().is_err());
    }
}
