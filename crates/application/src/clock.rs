//! 时间戳工具：全部时间列统一用 UTC RFC 3339 文本。

/// 当前 UTC 时间的 RFC 3339 文本；格式化失败时给出纪元值而不是 panic。
pub(crate) fn now_rfc3339() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}
