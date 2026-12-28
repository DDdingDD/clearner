//! 内容 ID 语法（架构 §13.2）：`^[a-z0-9][a-z0-9-]{0,63}$`，且不得为 Windows 保留名。
//!
//! ID 会直接成为安装目录下的目录名，大写、下划线、中文或 `aux` 都会在某台机器上出问题，
//! 所以加载期与 content-lint 都用同一套判定。

/// ID 的正则形态，供 JSON Schema 与文档引用。
pub const ID_PATTERN: &str = "^[a-z0-9][a-z0-9-]{0,63}$";

/// ID 最长 64 个 ASCII 字符。
pub const ID_MAX_CHARS: usize = 64;

/// 是否符合 ID 语法（含保留名检查）。
pub fn is_valid_id(id: &str) -> bool {
    if id.is_empty() || id.len() > ID_MAX_CHARS || is_windows_reserved(id) {
        return false;
    }
    let bytes = id.as_bytes();
    if !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit() {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

/// Windows 保留设备名：`con` `prn` `aux` `nul` `com1`–`com9` `lpt1`–`lpt9`（架构 §13.2）。
pub fn is_windows_reserved(id: &str) -> bool {
    if matches!(id, "con" | "prn" | "aux" | "nul") {
        return true;
    }
    let bytes = id.as_bytes();
    bytes.len() == 4
        && (id.starts_with("com") || id.starts_with("lpt"))
        && matches!(bytes[3], b'1'..=b'9')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_lowercase_digits_and_dashes() {
        for id in ["a", "intro-c", "l1", "0", "a".repeat(64).as_str()] {
            assert!(is_valid_id(id), "{id} 应合法");
        }
    }

    #[test]
    fn rejects_uppercase_underscore_cjk_reserved_and_long() {
        for id in [
            "",
            "Intro",
            "intro_c",
            "入门",
            "-intro",
            "aux",
            "con",
            "com1",
            "lpt9",
            "a".repeat(65).as_str(),
        ] {
            assert!(!is_valid_id(id), "{id} 应非法");
        }
    }

    #[test]
    fn reserved_names_only_match_exact_or_device_prefix() {
        assert!(!is_windows_reserved("com0"));
        assert!(!is_windows_reserved("com10"));
        assert!(!is_windows_reserved("console"));
        assert!(is_windows_reserved("com9"));
    }
}
