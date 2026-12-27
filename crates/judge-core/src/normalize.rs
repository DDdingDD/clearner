//! stdout 规范化与比较（SRS 7.5）。全部在**字节**上进行，无效 UTF-8 不会导致崩溃。
//!
//! 规则（期望输出与实际输出走同一函数）：
//! 0. 剥离开头的 UTF-8 BOM；1. `CRLF` → `LF`；2. 去掉每行末尾的空格与 Tab；3. 去掉末尾空行；
//! 4. 比较规范化后的完整字节序列。
//!
//! 明确**不做**的事（SRS 7.5）：不忽略行首空格、不合并行内空白、不忽略大小写、
//! 不忽略多余 token/行、不做浮点近似、不交换行列。

use serde::{Deserialize, Serialize};

/// 剥离内容开头的 UTF-8 BOM（`EF BB BF`），防止期望输出文件被编辑器存成带 BOM 后误判 WA。
pub fn strip_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)
}

/// 规范化主入口：返回不含末尾换行的字节序列。
pub fn normalize(bytes: &[u8]) -> Vec<u8> {
    let without_bom = strip_bom(bytes);
    let mut out = Vec::with_capacity(without_bom.len());
    let mut i = 0;
    while i < without_bom.len() {
        if without_bom[i] == b'\r' && i + 1 < without_bom.len() && without_bom[i + 1] == b'\n' {
            i += 1;
            continue;
        }
        out.push(without_bom[i]);
        i += 1;
    }
    let mut lines: Vec<&[u8]> = out.split(|&b| b == b'\n').collect();
    // 末尾的 `"\n"` 分裂出一个空元素，它只是「最后一个换行」，不算一行。
    if out.last() == Some(&b'\n') {
        lines.pop();
    }
    while lines
        .last()
        .is_some_and(|l| l.iter().all(|&b| b == b' ' || b == b'\t'))
    {
        lines.pop();
    }
    let mut result = Vec::with_capacity(out.len());
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            result.push(b'\n');
        }
        result.extend_from_slice(trim_end_spaces_tabs(line));
    }
    result
}

fn trim_end_spaces_tabs(line: &[u8]) -> &[u8] {
    let mut end = line.len();
    while end > 0 && (line[end - 1] == b' ' || line[end - 1] == b'\t') {
        end -= 1;
    }
    &line[..end]
}

/// 规范化后逐字节比较。
pub fn outputs_match(expected: &[u8], actual: &[u8]) -> bool {
    normalize(expected) == normalize(actual)
}

/// 规范化后的首个差异（SRS 7.8：WA 需给出首个差异）。行列从 1 开始；
/// 某一方行数更少时对应行为 `None`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputDiff {
    pub line: u32,
    pub column: u32,
    pub expected_line: Option<String>,
    pub actual_line: Option<String>,
}

pub fn first_difference(expected: &[u8], actual: &[u8]) -> Option<OutputDiff> {
    let expected = normalize(expected);
    let actual = normalize(actual);
    if expected == actual {
        return None;
    }
    let expected_lines: Vec<&[u8]> = split_lines(&expected);
    let actual_lines: Vec<&[u8]> = split_lines(&actual);
    let common = expected_lines.len().min(actual_lines.len());
    for idx in 0..common {
        let (e, a) = (expected_lines[idx], actual_lines[idx]);
        if e == a {
            continue;
        }
        let mut col = 0usize;
        while col < e.len() && col < a.len() && e[col] == a[col] {
            col += 1;
        }
        return Some(OutputDiff {
            line: u32::try_from(idx + 1).unwrap_or(u32::MAX),
            column: u32::try_from(col + 1).unwrap_or(u32::MAX),
            expected_line: Some(decode_for_display(e)),
            actual_line: Some(decode_for_display(a)),
        });
    }
    // 一方是另一方的前缀：差异在多出来的第一行，第 1 列。
    let (line, expected_line, actual_line) = if expected_lines.len() > common {
        (
            common,
            Some(decode_for_display(expected_lines[common])),
            None,
        )
    } else {
        (common, None, Some(decode_for_display(actual_lines[common])))
    };
    Some(OutputDiff {
        line: u32::try_from(line + 1).unwrap_or(u32::MAX),
        column: 1,
        expected_line,
        actual_line,
    })
}

fn split_lines(bytes: &[u8]) -> Vec<&[u8]> {
    if bytes.is_empty() {
        return Vec::new();
    }
    bytes.split(|&b| b == b'\n').collect()
}

/// 供界面展示的 UTF-8 解码：无效字节用 U+FFFD 替代，不崩溃（SRS 7.5）。
pub fn decode_for_display(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// 原始输出是否含有无效 UTF-8 序列（用于提示「实际输出包含不可直接显示的字节」）。
pub fn has_invalid_utf8(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_err()
}

/// 按字节上限截断展示片段（SRS 7.7 展示上限 32 KiB），并在 UTF-8 字符边界处收口；
/// 返回 `(片段, 是否被截断)`。
pub fn truncate_for_display(bytes: &[u8], limit: u64) -> (&[u8], bool) {
    let Ok(limit) = usize::try_from(limit) else {
        return (bytes, false);
    };
    if bytes.len() <= limit {
        return (bytes, false);
    }
    let mut end = limit;
    // 若切在多字节序列中间，向前退到字符边界（最多 3 字节）。
    while end > 0 && end < bytes.len() && (bytes[end] & 0xC0) == 0x80 {
        end -= 1;
    }
    (&bytes[..end], true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> String {
        String::from_utf8(normalize(s.as_bytes())).unwrap()
    }

    /// SRS 7.5「比较示例」表逐行对照。
    #[test]
    fn srs_comparison_table() {
        // 第 1 行：统一换行并去除行尾空白、末尾空行 → 匹配
        assert!(outputs_match(b"1\n2\n", b"1 \r\n2\r\n\r\n"));
        // 第 2 行：不合并行内空白 → WA
        assert!(!outputs_match(b"1 2\n", b"1  2\n"));
        // 第 3 行：不忽略行首空格 → WA
        assert!(!outputs_match(b"2\n", b" 2\n"));
        // 第 4 行：多余提示语属于实际输出 → WA
        assert!(!outputs_match(b"2\n", "请输入结果：\n2\n".as_bytes()));
    }

    #[test]
    fn normalization_steps() {
        assert_eq!(n("\u{FEFF}1\r\n"), "1", "剥离 BOM、CRLF→LF、去末尾换行");
        assert_eq!(n("a\t \nb \t\r\n\n\n"), "a\nb", "去行尾空格/Tab 与末尾空行");
        assert_eq!(n("  a  \n"), "  a", "保留行首空格");
        assert_eq!(n("a\r\n\r\nb\r\n\r\n"), "a\n\nb", "中间空行保留");
        assert_eq!(n(""), "");
        assert_eq!(n("\n"), "");
        assert_eq!(n("   \t\n"), "");
        assert_eq!(n("a\rb"), "a\rb", "孤立 CR 不转换");
        assert_eq!(n("中文\r\n"), "中文");
        // 第 0 步只剥离**开头**的 BOM
        assert_eq!(n("x\u{FEFF}"), "x\u{FEFF}");
    }

    #[test]
    fn first_difference_locates_line_and_column() {
        let d = first_difference(b"1\n2\n3\n", b"1\n9\n3\n").unwrap();
        assert_eq!((d.line, d.column), (2, 1));
        assert_eq!(d.expected_line.as_deref(), Some("2"));
        assert_eq!(d.actual_line.as_deref(), Some("9"));

        let d = first_difference(b"ab\n", b"abc\n").unwrap();
        assert_eq!((d.line, d.column), (1, 3));
        assert_eq!(d.expected_line.as_deref(), Some("ab"));

        // 实际多出一行
        let d = first_difference(b"2\n", "2\nextra\n".as_bytes()).unwrap();
        assert_eq!((d.line, d.column), (2, 1));
        assert_eq!(d.expected_line, None);
        assert_eq!(d.actual_line.as_deref(), Some("extra"));

        // 期望多出一行（学生少输出）
        let d = first_difference(b"1\n2\n", b"1\n").unwrap();
        assert_eq!(d.line, 2);
        assert_eq!(d.expected_line.as_deref(), Some("2"));
        assert_eq!(d.actual_line, None);

        assert!(first_difference(b"1 \r\n", b"1\n").is_none());
        assert!(first_difference(b"", b"\n").is_none());
    }

    /// SRS 7.5：无效 UTF-8 不崩溃，字节比较，展示用替代符。
    #[test]
    fn invalid_utf8_is_compared_by_bytes_and_displayed_lossily() {
        let expected = b"\xff\xfe a\n";
        let actual = b"\xff\xfe a\r\n";
        assert!(outputs_match(expected, actual));
        assert!(has_invalid_utf8(expected));
        assert_eq!(decode_for_display(expected), "\u{FFFD}\u{FFFD} a\n");
        assert!(!has_invalid_utf8(b"ok"));
    }

    /// SRS 7.7：展示上限按字节计，且不切断 UTF-8 多字节序列。
    #[test]
    fn display_truncation_respects_char_boundary() {
        let text = "中文中文"; // 12 字节，每字 3 字节
        // 切在第 5 字节会拆开第二个字，回退到第 3 字节（完整保留一个字）
        let (chunk, truncated) = truncate_for_display(text.as_bytes(), 5);
        assert!(truncated);
        assert_eq!(chunk, "中".as_bytes());
        let (chunk, truncated) = truncate_for_display(text.as_bytes(), 6);
        assert!(truncated);
        assert_eq!(chunk, "中文".as_bytes());
        let (chunk, truncated) = truncate_for_display(text.as_bytes(), 12);
        assert!(!truncated);
        assert_eq!(chunk, text.as_bytes());
        let (chunk, truncated) = truncate_for_display(text.as_bytes(), u64::MAX);
        assert!(!truncated);
        assert_eq!(chunk, text.as_bytes());
    }
}
