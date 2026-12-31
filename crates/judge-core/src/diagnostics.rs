//! GCC 诊断解析（SRS 7.8：CE 需给出原始诊断、可识别的文件及行列）。
//!
//! 只做**结构化提取**，不改写原文：每条诊断保留 `raw` 行与其后的代码摘录（`context`），
//! 中文解释由前端/反馈层附加，绝不替换原始诊断。
//!
//! 同时提供两个判题分类依据（SRS 7.6 判定要求 1、2）：
//! - `has_error_for_main`：是否存在指向 `main.c` 的 error / fatal error —— 这是判定 **CE** 的必要条件；
//! - `has_internal_compiler_error` / `looks_like_toolchain_failure`：编译器自身故障，归 `SYSTEM_ERROR`。

use crate::protocol::{CompileDiagnostic, DiagnosticSeverity};

/// 解析结果。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedDiagnostics {
    pub diagnostics: Vec<CompileDiagnostic>,
    /// 第一条诊断之前的行（如 `main.c: In function 'main':`）。
    pub leading_lines: Vec<String>,
    /// 指向 `main_file` 的 error / fatal error 数量。
    pub main_error_count: usize,
    /// `internal compiler error` —— 编译器 bug，归 `SYSTEM_ERROR`。
    pub has_internal_compiler_error: bool,
    /// 链接期未定义引用 —— 单编译单元下只可能由学生代码造成（声明了函数却没有定义），归 CE。
    pub has_undefined_reference: bool,
    /// 链接期重复符号定义 —— 单编译单元下由学生源码中的定义冲突造成，归 CE。
    pub has_multiple_definition: bool,
    pub warning_count: usize,
}

impl ParsedDiagnostics {
    /// 学生源码导致的编译失败（CE）= 有指向 `main.c` 的错误，或已识别的学生链接错误；且没有 ICE。
    pub fn is_student_compile_error(&self) -> bool {
        !self.has_internal_compiler_error
            && (self.main_error_count > 0
                || self.has_undefined_reference
                || self.has_multiple_definition)
    }
}

/// 解析 gcc 的 stderr（已按 64 KiB 截断的文本）。
pub fn parse(stderr_text: &str, main_file: &str) -> ParsedDiagnostics {
    let mut result = ParsedDiagnostics::default();
    for raw_line in stderr_text.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.contains("internal compiler error") {
            result.has_internal_compiler_error = true;
        }
        if line.contains("undefined reference to") {
            result.has_undefined_reference = true;
        }
        if line.contains("multiple definition of") {
            result.has_multiple_definition = true;
        }
        if let Some((file, line_no, column, severity, message)) = parse_header(line) {
            let basename = basename(file);
            if basename == main_file
                && matches!(
                    severity,
                    DiagnosticSeverity::Error | DiagnosticSeverity::FatalError
                )
            {
                result.main_error_count += 1;
            }
            if severity == DiagnosticSeverity::Warning {
                result.warning_count += 1;
            }
            result.diagnostics.push(CompileDiagnostic {
                file: basename.to_string(),
                line: line_no,
                column,
                severity,
                message: message.to_string(),
                raw: line.to_string(),
                context: Vec::new(),
                explanation: None,
            });
        } else {
            // 已识别的学生链接错误没有 `line:col: severity:` 头；单独成条以保留原文，
            // 后续 collect2 等行仍归入它的 context。其它 ld 故障不归为学生 CE。
            if let Some(at) = line.find("undefined reference to") {
                result
                    .diagnostics
                    .push(link_diagnostic(main_file, line, at));
                continue;
            }
            if let Some(at) = line.find("multiple definition of") {
                result
                    .diagnostics
                    .push(link_diagnostic(main_file, line, at));
                continue;
            }
            match result.diagnostics.last_mut() {
                Some(last) => last.context.push(line.to_string()),
                None => result.leading_lines.push(line.to_string()),
            }
        }
    }
    result
}

fn link_diagnostic(main_file: &str, line: &str, message_at: usize) -> CompileDiagnostic {
    CompileDiagnostic {
        file: main_file.to_string(),
        line: 0,
        column: 0,
        severity: DiagnosticSeverity::Error,
        message: line[message_at..].trim().to_string(),
        raw: line.to_string(),
        context: Vec::new(),
        explanation: None,
    }
}

/// `file:line:col: severity: message`；文件部分允许含 `:`（Windows 盘符 `C:/...`）。
fn parse_header(line: &str) -> Option<(&str, u32, u32, DiagnosticSeverity, &str)> {
    for (idx, ch) in line.char_indices() {
        if ch != ':' {
            continue;
        }
        let after = &line[idx + 1..];
        let Some((line_no, after)) = take_number(after) else {
            continue;
        };
        let after = after.strip_prefix(':')?;
        let Some((column, after)) = take_number(after) else {
            continue;
        };
        let after = after.strip_prefix(':')?.trim_start();
        let (severity, message) = take_severity(after)?;
        let file = &line[..idx];
        // 文件名至少要有扩展名或路径分隔符，避免把伪前缀当作定位。
        if file.is_empty() || (!file.contains('.') && !file.contains('/') && !file.contains('\\')) {
            continue;
        }
        return Some((file, line_no, column, severity, message));
    }
    None
}

fn take_number(s: &str) -> Option<(u32, &str)> {
    let digits = s.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let (num, rest) = s.split_at(digits);
    let value = num.parse().ok()?;
    Some((value, rest))
}

/// 严重级别前缀：`error:` / `warning:` / `note:` / `fatal error:`（GCC 也可能输出 `fatal error` 带冒号后无消息）。
fn take_severity(s: &str) -> Option<(DiagnosticSeverity, &str)> {
    for (prefix, severity) in [
        ("fatal error:", DiagnosticSeverity::FatalError),
        ("error:", DiagnosticSeverity::Error),
        ("warning:", DiagnosticSeverity::Warning),
        ("note:", DiagnosticSeverity::Note),
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            return Some((severity, rest.trim_start()));
        }
    }
    None
}

fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// 编译器/链接器无法启动或工具链残缺的特征（此时 gcc 可能**静默**以退出码 1 结束）。
pub fn looks_like_toolchain_failure(stderr_text: &str, stdout_text: &str) -> bool {
    const MARKERS: [&str; 10] = [
        "cannot exec",
        "installation problem",
        "cannot be found",
        "The system cannot find the file specified",
        "error spawning",
        "CreateProcess failed",
        "liblto_plugin",
        "cc1.exe",
        "not recognized as an internal or external command",
        "Program too big to be fit in the memory",
    ];
    let haystack = [stderr_text, stdout_text].concat();
    MARKERS.iter().any(|m| haystack.contains(m))
}

/// TBD-12 的实测失败特征：MSYS2 的 `as` / `ld` 用 ANSI API 处理路径，
/// 路径含系统 ANSI 代码页无法表示的字符时以 `Invalid argument` 失败（SRS 7.6 判定要求 2）。
///
/// 只用于把 `TOOLCHAIN_UNAVAILABLE` 的诊断写具体，不参与学生 CE / 系统错误的分类：
/// `Permission denied` 等其它 I/O 故障不匹配；`cannot find 'ld'` 也可能是工具链残缺，
/// 所以 message 必须把路径限制写成条件说明，不能断言它就是根因。
pub fn looks_like_ansi_path_failure(stderr_text: &str, stdout_text: &str) -> bool {
    let haystack = [stderr_text, stdout_text].concat();
    (haystack.contains("Invalid argument")
        && (haystack.contains("can't create") || haystack.contains("cannot open output file")))
        || haystack.contains("cannot find 'ld'")
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = "main.c";

    /// 实测 GCC 16（MSYS2 ucrt64）对「缺少分号」的输出形状（`-fmessage-length=0`）。
    const MISSING_SEMI: &str = "\
main.c: In function 'main':
main.c:6:23: error: expected ';' before 'return'
    6 |     printf(\"%d\\n\", a)
      |                       ^
      |                       ;
      |                     return 0;
main.c:4:9: warning: unused variable 'b' [-Wunused-variable]
    4 |     int b;
      |         ^
";

    #[test]
    fn parses_headers_context_and_counts() {
        let parsed = parse(MISSING_SEMI, MAIN);
        assert_eq!(parsed.leading_lines, vec!["main.c: In function 'main':"]);
        assert_eq!(parsed.diagnostics.len(), 2);
        let err = &parsed.diagnostics[0];
        assert_eq!((err.file.as_str(), err.line, err.column), (MAIN, 6, 23));
        assert_eq!(err.severity, DiagnosticSeverity::Error);
        assert_eq!(err.message, "expected ';' before 'return'");
        assert_eq!(err.raw, "main.c:6:23: error: expected ';' before 'return'");
        assert_eq!(err.context.len(), 4);
        let warn = &parsed.diagnostics[1];
        assert_eq!(warn.severity, DiagnosticSeverity::Warning);
        assert_eq!(warn.message, "unused variable 'b' [-Wunused-variable]");
        assert_eq!(parsed.main_error_count, 1);
        assert_eq!(parsed.warning_count, 1);
        assert!(parsed.is_student_compile_error());
    }

    #[test]
    fn windows_drive_letter_paths_are_locations() {
        let text = "C:/toolchain/include/stdio.h:27:3: error: #error bogus\nmain.c:2:1: fatal error: foo.h: No such file or directory\ncollect2.exe: error: ld returned 1 exit status\n";
        let parsed = parse(text, MAIN);
        // `collect2.exe: error: ...` 没有行列，不构成诊断头行，作为上一条的上下文保留。
        assert_eq!(parsed.diagnostics.len(), 2);
        assert_eq!(parsed.diagnostics[0].file, "stdio.h");
        assert_eq!(parsed.diagnostics[1].file, MAIN);
        assert_eq!(
            parsed.diagnostics[1].severity,
            DiagnosticSeverity::FatalError
        );
        assert_eq!(
            parsed.diagnostics[1].context,
            vec!["collect2.exe: error: ld returned 1 exit status"]
        );
        assert_eq!(parsed.main_error_count, 1, "只有指向 main.c 的错误才计入");
        assert!(
            parsed.is_student_compile_error(),
            "缺头文件的 fatal error 指向 main.c，是学生错误"
        );
    }

    #[test]
    fn in_function_lines_are_not_locations() {
        let parsed = parse("main.c: In function 'main':\n", MAIN);
        assert_eq!(parsed.diagnostics, [] as [_; 0]);
        assert_eq!(parsed.leading_lines.len(), 1);
    }

    #[test]
    fn ice_and_undefined_reference_flags() {
        let parsed = parse(
            "main.c:3:1: internal compiler error: Segmentation fault\nplease submit a full bug report\n",
            MAIN,
        );
        assert!(parsed.has_internal_compiler_error);
        assert!(!parsed.is_student_compile_error(), "ICE 不得归为学生 CE");

        let parsed = parse(
            "C:/tc/bin/../lib/gcc/x86_64-w64-mingw32/16/../../../../x86_64-w64-mingw32/bin/ld.exe: C:\\Users\\a\\AppData\\Local\\Temp\\t\\main.o:main.c:(.text+0x1c): undefined reference to `foo'\ncollect2.exe: error: ld returned 1 exit status\n",
            MAIN,
        );
        assert!(parsed.has_undefined_reference);
        assert!(
            parsed.is_student_compile_error(),
            "单编译单元下未定义引用由学生代码造成"
        );
        // 链接器行没有行列，也要成为一条可见的诊断，后面的 collect2 行成为它的上下文
        assert_eq!(parsed.diagnostics.len(), 1);
        let link = &parsed.diagnostics[0];
        assert_eq!(link.file, MAIN);
        assert_eq!(link.severity, DiagnosticSeverity::Error);
        assert_eq!(link.message, "undefined reference to `foo'");
        assert_eq!(
            link.context,
            vec!["collect2.exe: error: ld returned 1 exit status"]
        );
    }

    #[test]
    fn multiple_definition_is_student_error_but_other_ld_failures_are_not() {
        let parsed = parse(
            "C:/tc/bin/ld.exe: C:/tmp/main.o:main.c:(.bss+0x0): multiple definition of `timezone'\nC:/tc/lib/libmsvcrt.a(tz.o): first defined here\ncollect2.exe: error: ld returned 1 exit status\n",
            MAIN,
        );
        assert!(parsed.has_multiple_definition);
        assert!(parsed.is_student_compile_error());
        assert_eq!(parsed.diagnostics.len(), 1);
        let link = &parsed.diagnostics[0];
        assert_eq!(link.file, MAIN);
        assert_eq!((link.line, link.column), (0, 0));
        assert_eq!(link.message, "multiple definition of `timezone'");
        assert_eq!(link.context.len(), 2);
        assert!(link.context[0].contains("first defined here"));

        let ice = parse(
            "main.c:3:1: internal compiler error: Segmentation fault\nC:/tc/bin/ld.exe: main.o: multiple definition of `foo'\n",
            MAIN,
        );
        assert!(ice.has_multiple_definition);
        assert!(!ice.is_student_compile_error(), "ICE 优先于链接错误");

        let output_locked = parse(
            "C:/tc/bin/ld.exe: cannot open output file main.exe: Permission denied\ncollect2.exe: error: ld returned 1 exit status\n",
            MAIN,
        );
        assert!(!output_locked.has_multiple_definition);
        assert!(!output_locked.is_student_compile_error());
        assert_eq!(output_locked.diagnostics, [] as [_; 0]);
    }

    #[test]
    fn crlf_and_truncated_tail_do_not_panic() {
        let parsed = parse(
            "main.c:1:1: error: expected declaration\r\n    1 | foo\r\nmain.c:2:2: war",
            MAIN,
        );
        assert_eq!(parsed.diagnostics.len(), 1);
        assert_eq!(
            parsed.diagnostics[0].context,
            vec!["    1 | foo", "main.c:2:2: war"]
        );
    }

    #[test]
    fn toolchain_failure_markers() {
        assert!(looks_like_toolchain_failure(
            "gcc.exe: fatal error: cannot exec 'cc1.exe': CreateProcess failed\r\n",
            ""
        ));
        assert!(looks_like_toolchain_failure(
            "",
            "gcc.exe: error: 'cc1.exe': The system cannot find the file specified"
        ));
        assert!(!looks_like_toolchain_failure(MISSING_SEMI, ""));
    }

    #[test]
    fn ansi_path_failure_markers_match_tbd12_experiments() {
        // E2/E5：仅 TEMP/TMP 不可表示，as 建不了临时 .o。
        assert!(looks_like_ansi_path_failure(
            "C:\\Clearner\\.toolchain\\ucrt64\\bin\\as.exe: Fatal error: can't create C:\\Users\\?\\ccXXXX.o: Invalid argument\n",
            ""
        ));
        // E6：-o 输出目录不可表示，ld 开不了 main.exe。
        assert!(looks_like_ansi_path_failure(
            "C:/Clearner/.toolchain/ucrt64/bin/ld.exe: cannot open output file C:\\Users\\?\\main.exe: Invalid argument\n",
            ""
        ));
        // E4：工具链自身位于不可表示目录，collect2 找不到 ld。
        assert!(looks_like_ansi_path_failure(
            "collect2.exe: fatal error: cannot find 'ld'\ncompilation terminated.\n",
            ""
        ));
        assert!(!looks_like_ansi_path_failure(MISSING_SEMI, ""));
        assert!(!looks_like_ansi_path_failure(
            "ld.exe: cannot open output file main.exe: Permission denied\n",
            ""
        ));
    }
}
