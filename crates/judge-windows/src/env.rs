//! `CreateProcessW` 环境块构造（架构 §11.2；ADR-017「不读 PATH」）。
//!
//! 环境块**从零构造**：`judge-core` 给出 `(KEY, VALUE)` 列表，这里只负责排序与 UTF-16 编码，
//! 绝不调用 `GetEnvironmentStringsW` 去继承父进程变量 —— 学生进程因此拿不到工具链的 `PATH`。

/// 把键值对列表编码为 `CreateProcessW` 要求的环境块：`KEY=VALUE\0...`，按 KEY 不区分大小写排序，
/// 末尾额外一个 `\0`。空列表得到仅含 `\0` 的块（即空环境）。
///
/// 键里不得含 `=`（否则子进程无法解析），值里不得含 `\0`；遇到这种情况直接剔除该条并记录警告，
/// 而不是让 `CreateProcessW` 收到一个畸形的块。
pub fn environment_block(env: &[(String, String)]) -> Vec<u16> {
    let mut entries: Vec<(String, String)> = Vec::with_capacity(env.len());
    for (key, value) in env {
        if key.is_empty() || key.contains('=') {
            tracing::warn!(key, "环境变量名非法，已剔除");
            continue;
        }
        if key.contains('\0') || value.contains('\0') {
            tracing::warn!(key, "环境变量含 NUL，已剔除");
            continue;
        }
        entries.push((key.clone(), value.clone()));
    }
    entries.sort_by(|a, b| a.0.to_uppercase().cmp(&b.0.to_uppercase()));

    let mut block = Vec::new();
    for (key, value) in &entries {
        push_wide(&mut block, key);
        block.push(u16::from(b'='));
        push_wide(&mut block, value);
        block.push(0);
    }
    block.push(0);
    block
}

/// 以 `\0` 结尾的 UTF-16 编码（无法编码的孤立代理项替换为 U+FFFD）。
pub fn wide_null(text: &str) -> Vec<u16> {
    let mut out: Vec<u16> = text.encode_utf16().collect();
    out.push(0);
    out
}

fn push_wide(out: &mut Vec<u16>, text: &str) {
    out.extend(text.encode_utf16());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block_string(block: &[u16]) -> String {
        block
            .iter()
            .map(|&u| {
                if u == 0 {
                    '|'
                } else {
                    char::from_u32(u32::from(u)).unwrap_or('?')
                }
            })
            .collect()
    }

    /// 排序不区分大小写；末尾双 `\0`；空列表为单个 `\0`。
    #[test]
    fn sorts_case_insensitively_and_terminates() {
        let env = vec![
            ("Path".to_string(), "x".to_string()),
            ("SYSTEMROOT".to_string(), "C:\\Windows".to_string()),
            ("TEMP".to_string(), "C:\\t".to_string()),
        ];
        let block = environment_block(&env);
        assert_eq!(
            block_string(&block),
            "Path=x|SYSTEMROOT=C:\\Windows|TEMP=C:\\t||"
        );
        assert_eq!(environment_block(&[]), vec![0]);
    }

    /// 非法条目被剔除；中文与空值正常编码。
    #[test]
    fn drops_invalid_entries_and_keeps_unicode() {
        let env = vec![
            ("A=B".to_string(), "x".to_string()),
            (String::new(), "y".to_string()),
            ("BAD\0".to_string(), "z".to_string()),
            ("LANG".to_string(), "zh_CN.UTF-8".to_string()),
            ("EMPTY".to_string(), String::new()),
            ("中文".to_string(), "值".to_string()),
        ];
        let block = environment_block(&env);
        assert_eq!(block_string(&block), "EMPTY=|LANG=zh_CN.UTF-8|中文=值||");
    }

    #[test]
    fn wide_null_appends_terminator() {
        assert_eq!(wide_null("a\u{4e2d}"), vec![u16::from(b'a'), 0x4e2d, 0]);
    }
}
