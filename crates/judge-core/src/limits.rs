//! 资源上限（SRS 7.7）。所有时长以毫秒序列化（`compileTimeoutMs` 等），便于 JSON/TS 侧统一处理。

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// SRS 7.7 表中的默认值；桌面端可在请求里覆盖（协议 8.2 `limits`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ResourceLimits {
    /// 源码判题上限 64 KiB（按 UTF-8 字节计，SRS 7.9 `SOURCE_JUDGE_LIMIT`）。
    pub source_judge_limit_bytes: u64,
    /// 源码保存上限 2 MiB（仅 Application Service 使用；这里只为协议完整）。
    pub source_save_limit_bytes: u64,
    #[serde(rename = "compileTimeoutMs", with = "duration_ms")]
    pub compile_timeout: Duration,
    #[serde(rename = "caseTimeoutMs", with = "duration_ms")]
    pub case_timeout: Duration,
    /// 单用例 stdout + stderr **合计**上限 1 MiB，超出即 OLE 并终止进程树（SRS 7.6）。
    pub output_limit_bytes: u64,
    /// 编译诊断保留上限 64 KiB，超出截断并置 `compileDiagnosticsTruncated`。
    pub diagnostics_limit_bytes: u64,
    /// 结果面板每路（stdout / stderr）展示上限 32 KiB。
    pub display_limit_bytes: u64,
    /// 任务总墙钟 60 s：超时 → `SYSTEM_ERROR`（`TASK_DEADLINE_EXCEEDED`），取消并清理进程树。
    #[serde(rename = "taskTimeoutMs", with = "duration_ms")]
    pub task_timeout: Duration,
    /// 内存上限（TBD-03）：`None` = 不限制；Windows 执行器为 `Some` 时映射到 Job Object
    /// `JOB_OBJECT_LIMIT_PROCESS_MEMORY`。
    pub memory_limit_bytes: Option<u64>,
}

impl Default for ResourceLimits {
    fn default() -> Self {
        Self {
            source_judge_limit_bytes: 64 << 10,
            source_save_limit_bytes: 2 << 20,
            compile_timeout: Duration::from_secs(10),
            case_timeout: Duration::from_secs(2),
            output_limit_bytes: 1 << 20,
            diagnostics_limit_bytes: 64 << 10,
            display_limit_bytes: 32 << 10,
            task_timeout: Duration::from_secs(60),
            memory_limit_bytes: None,
        }
    }
}

impl ResourceLimits {
    /// 协议默认值 + 可选字段覆盖：JSON 里没写的字段取 SRS 7.7 默认值。
    pub fn from_value(value: serde_json::Value) -> serde_json::Result<Self> {
        serde_json::from_value(value)
    }
}

/// `Duration` ↔ 毫秒整数（`u64`）。
pub mod duration_ms {
    use std::time::Duration;

    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(u64::try_from(value.as_millis()).unwrap_or(u64::MAX))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
        let ms = u64::deserialize(deserializer)?;
        Ok(Duration::from_millis(ms))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SRS 7.7：默认值逐项对照。
    #[test]
    fn defaults_match_srs_table() {
        let l = ResourceLimits::default();
        assert_eq!(l.source_judge_limit_bytes, 65_536);
        assert_eq!(l.source_save_limit_bytes, 2 * 1024 * 1024);
        assert_eq!(l.compile_timeout, Duration::from_secs(10));
        assert_eq!(l.case_timeout, Duration::from_secs(2));
        assert_eq!(l.output_limit_bytes, 1024 * 1024);
        assert_eq!(l.diagnostics_limit_bytes, 65_536);
        assert_eq!(l.display_limit_bytes, 32 * 1024);
        assert_eq!(l.task_timeout, Duration::from_secs(60));
        assert_eq!(l.memory_limit_bytes, None);
    }

    /// 协议：时长以毫秒整数出现；缺省字段回落到默认值；`memoryLimitBytes: null` 合法。
    #[test]
    fn durations_round_trip_as_milliseconds_and_partial_json_fills_defaults() {
        let l: ResourceLimits =
            serde_json::from_str(r#"{"caseTimeoutMs": 1500, "memoryLimitBytes": 268435456}"#)
                .unwrap();
        assert_eq!(l.case_timeout, Duration::from_millis(1500));
        assert_eq!(l.compile_timeout, Duration::from_secs(10));
        assert_eq!(l.memory_limit_bytes, Some(256 << 20));

        let json = serde_json::to_value(&l).unwrap();
        assert_eq!(json["caseTimeoutMs"], 1500);
        assert_eq!(json["compileTimeoutMs"], 10_000);
        assert_eq!(json["taskTimeoutMs"], 60_000);
        assert_eq!(json["memoryLimitBytes"], 268_435_456);

        let none = serde_json::to_value(ResourceLimits::default()).unwrap();
        assert!(none["memoryLimitBytes"].is_null());

        let empty: ResourceLimits = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, ResourceLimits::default());
    }
}
