//! 命令行拼装：按 MS CRT `parse_cmdline` 的规则反向转义（架构 §11.2）。
//!
//! `CreateProcessW` 只接收一整条字符串，参数边界由子进程的 CRT 自己解析。GCC（MinGW）与学生
//! 程序都按 MSVCRT 规则解析，因此这里必须用同一套规则转义：参数含空白或引号时整体加引号；
//! 引号前的反斜杠加倍后转义引号；结尾的反斜杠加倍。

use std::path::Path;

/// 转义单个参数。不含空格、Tab、引号的非空参数原样返回。
///
/// 规则（MSDN “Parsing C Command-Line Arguments”）：
/// 1. 空参数 → `""`；
/// 2. 不含空白与 `"` → 原样；
/// 3. 否则用 `"` 包起来，其中每段连续的 `\\`：
///    - 后面紧跟 `"` → 个数翻倍，再输出 `\"`；
///    - 位于末尾 → 个数翻倍；
///    - 其它 → 原样。
pub fn quote_argument(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".to_string();
    }
    let needs_quotes = arg.bytes().any(|b| matches!(b, b' ' | b'\t' | b'"'));
    if !needs_quotes {
        return arg.to_string();
    }

    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                backslashes = 0;
                out.push('"');
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

/// 拼出完整命令行：`<program> <args...>`，程序路径也按同一规则转义（工具链目录可能含空格）。
pub fn command_line(program: &Path, args: &[String]) -> String {
    let mut parts = Vec::with_capacity(args.len() + 1);
    parts.push(quote_argument(&program.to_string_lossy()));
    parts.extend(args.iter().map(|a| quote_argument(a)));
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn plain_arguments_stay_bare() {
        assert_eq!(quote_argument("main.c"), "main.c");
        assert_eq!(quote_argument("-std=c17"), "-std=c17");
        assert_eq!(quote_argument("a\\b"), "a\\b");
        assert_eq!(quote_argument("中文"), "中文");
    }

    /// MSDN 示例表逐行对照。
    #[test]
    fn msdn_examples() {
        assert_eq!(quote_argument("a b c"), "\"a b c\"");
        assert_eq!(quote_argument("a\"b"), "\"a\\\"b\"");
        assert_eq!(quote_argument("a\\b"), "a\\b");
        assert_eq!(quote_argument("a\\\"b"), "\"a\\\\\\\"b\"");
        assert_eq!(quote_argument("a\\\\b"), "a\\\\b");
        assert_eq!(quote_argument("a b c\""), "\"a b c\\\"\"");
        // 结尾反斜杠：不加引号时原样；加引号时翻倍
        assert_eq!(quote_argument("a\\b\\"), "a\\b\\");
        assert_eq!(quote_argument("a\\b c\\"), "\"a\\b c\\\\\"");
        assert_eq!(quote_argument("a\\b c\""), "\"a\\b c\\\"\"");
        assert_eq!(quote_argument(""), "\"\"");
        assert_eq!(quote_argument("a\tb"), "\"a\tb\"");
    }

    /// 用 Windows 自己的解析器反向验证：`CommandLineToArgvW` 的结果应等于原参数。
    #[test]
    fn round_trips_through_command_line_to_argv() {
        use windows::Win32::UI::Shell::CommandLineToArgvW;
        use windows::core::PCWSTR;

        let samples: Vec<&str> = vec![
            "main.c",
            "-o",
            "C:\\含 空格\\out.exe",
            "a\"b",
            "trailing\\",
            "",
            "C:\\dir\\\\",
            "\"quoted\"",
            "a b\tc",
        ];
        let args: Vec<String> = samples.iter().map(ToString::to_string).collect();
        let line = command_line(Path::new("C:\\gcc\\gcc.exe"), &args);
        let wide = crate::env::wide_null(&line);
        let mut count = 0i32;
        let raw_argv = unsafe { CommandLineToArgvW(PCWSTR(wide.as_ptr()), &mut count) };
        assert!(!raw_argv.is_null(), "CommandLineToArgvW 失败");
        let parsed: Vec<String> = (0..usize::try_from(count).unwrap_or(0))
            .map(|i| unsafe { (*raw_argv.add(i)).to_string().unwrap_or_default() })
            .collect();
        unsafe {
            windows::Win32::System::Com::CoTaskMemFree(Some(raw_argv.cast()));
        }
        let mut expected = vec!["C:\\gcc\\gcc.exe".to_string()];
        expected.extend(args.iter().cloned());
        assert_eq!(parsed, expected);
    }

    #[test]
    fn command_line_quotes_program_path() {
        let line = command_line(
            &PathBuf::from("D:\\tool chain\\gcc.exe"),
            &["-c".to_string(), "main c.c".to_string()],
        );
        assert_eq!(line, "\"D:\\tool chain\\gcc.exe\" -c \"main c.c\"");
    }
}
