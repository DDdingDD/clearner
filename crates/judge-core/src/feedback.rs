//! 面向初学者的中文反馈（SRS 7.8）。原则：**中文解释不得替换原始编译诊断**，只做附加；
//! 隐藏用例只给通用建议，不泄露输入/期望输出。

use std::fmt::Write as _;

use crate::protocol::{CaseStatus, OutputChannel};

/// 生成提示所需的上下文（不含隐藏用例的输入/输出）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HintContext {
    pub exit_code: Option<i32>,
    pub limit_channel: Option<OutputChannel>,
    pub is_public: bool,
    /// 实际输出含无效 UTF-8 字节（SRS 7.5：需明确提示）。
    pub has_invalid_utf8: bool,
    pub first_diff_line: Option<u32>,
}

/// 常见 Windows 异常退出码（NTSTATUS，按 `i32` 形式书写；提示文案里以 `{:#010X}` 显示）。
pub const STATUS_ACCESS_VIOLATION: i32 = -1_073_741_819; // 0xC0000005
pub const STATUS_STACK_OVERFLOW: i32 = -1_073_741_571; // 0xC00000FD
pub const STATUS_INTEGER_DIVIDE_BY_ZERO: i32 = -1_073_741_676; // 0xC0000094
pub const STATUS_HEAP_CORRUPTION: i32 = -1_073_740_940; // 0xC0000374
pub const STATUS_ILLEGAL_INSTRUCTION: i32 = -1_073_741_795; // 0xC000001D
/// `abort()` 在 msvcrt 运行时下的退出码。
pub const EXIT_ABORT: i32 = 3;
/// `abort()` 在 UCRT（MinGW-w64 ucrt64）下的退出码：`__fastfail(FAST_FAIL_FATAL_APP_EXIT)` →
/// `STATUS_STACK_BUFFER_OVERRUN`；且不会刷新 stdio 缓冲区（阶段 0 夹具 `re_abort` 实测）。
pub const STATUS_FAST_FAIL: i32 = -1_073_740_791; // 0xC0000409

/// 用例级提示；`PASSED`/`SKIPPED` 没有提示。
pub fn hint_for(status: CaseStatus, ctx: &HintContext) -> Option<String> {
    match status {
        CaseStatus::Passed | CaseStatus::Skipped => None,
        CaseStatus::Wa => Some(wa_hint(ctx)),
        CaseStatus::Tle => Some("程序运行超过时间限制。请检查：循环是否一定能结束、循环变量是否在更新、是否在等待永远不会到来的输入。".to_string()),
        CaseStatus::Re => Some(re_hint(ctx.exit_code)),
        CaseStatus::Ole => Some(ole_hint(ctx.limit_channel)),
        CaseStatus::Mle => Some("程序使用的内存超过上限。请检查数组大小是否过大、递归是否过深、动态内存是否越界使用。".to_string()),
    }
}

fn wa_hint(ctx: &HintContext) -> String {
    if !ctx.is_public {
        return "隐藏用例未通过。请自行检查边界情况（0、负数、极大值）、输出格式，以及是否输出了多余的提示文字。".to_string();
    }
    let mut s = String::from("程序已正常结束，但输出与期望不一致。");
    if let Some(line) = ctx.first_diff_line {
        // 写入 String 不会失败。
        let _ = write!(s, "首个差异在第 {line} 行。");
    }
    s.push_str(
        "请对照「期望」与「实际」检查计算逻辑与输出格式；多余的提示语、空格或换行也算作输出。",
    );
    if ctx.has_invalid_utf8 {
        s.push_str("注意：实际输出包含不可直接显示的字节（已用替代符展示）。");
    }
    s
}

fn re_hint(exit_code: Option<i32>) -> String {
    let generic =
        "程序以异常方式结束。请检查数组下标是否越界、指针是否为空或未初始化、是否发生除零。";
    match exit_code {
        Some(c) if c == STATUS_ACCESS_VIOLATION => format!(
            "程序发生访问冲突（退出码 {c:#010X}），通常是数组越界或使用了空指针/野指针。请重点检查下标计算与指针。"
        ),
        Some(c) if c == STATUS_STACK_OVERFLOW => {
            format!("程序发生栈溢出（退出码 {c:#010X}），通常是递归没有终止条件，或局部数组过大。")
        }
        Some(c) if c == STATUS_INTEGER_DIVIDE_BY_ZERO => {
            format!("程序发生除零错误（退出码 {c:#010X}）。请检查除数是否可能为 0。")
        }
        Some(c) if c == STATUS_HEAP_CORRUPTION => format!(
            "程序破坏了堆内存（退出码 {c:#010X}），通常是向动态分配的缓冲区写入了超过其大小的数据。"
        ),
        Some(c) if c == STATUS_ILLEGAL_INSTRUCTION => {
            format!("程序执行了非法指令（退出码 {c:#010X}），可能是未定义行为导致程序状态损坏。")
        }
        Some(EXIT_ABORT | STATUS_FAST_FAIL) => {
            "程序调用了 abort()（或 assert 失败后终止）。注意：abort() 不会刷新输出缓冲区，之前 printf 但没有换行刷新的内容会丢失。"
                .to_string()
        }
        Some(c) => format!(
            "程序以非零退出码 {c} 结束（main 返回了非 0 值，或运行库报告了错误）。{generic}"
        ),
        None => generic.to_string(),
    }
}

fn ole_hint(channel: Option<OutputChannel>) -> String {
    match channel {
        Some(OutputChannel::Stderr) => "stderr 的输出超过了上限——这是调试/诊断信息过多，而不是答案输出过多；该用例不会按普通答案错误处理。请删除或限制调试输出。".to_string(),
        _ => "标准输出超过了 1 MiB 上限，这不属于普通答案错误。请检查循环内是否有不断执行的 printf，或输出语句放错了位置。".to_string(),
    }
}

/// 常见 GCC 诊断的简短中文解释表（SRS 7.8 CE：常见错误可附简短中文解释）；按顺序做子串匹配。
const EXPLANATIONS: &[(&str, &str)] = &[
    (
        "expected ';' before",
        "少了一个分号。C 语句必须以分号结束。",
    ),
    (
        "expected declaration or statement",
        "多半是上面的语句少了分号，或括号没有配对。",
    ),
    (
        "undeclared",
        "使用了没有声明的名字：检查拼写、是否包含对应头文件、是否在使用之前声明。",
    ),
    (
        "implicit declaration",
        "调用了没有原型声明的函数：可能拼错函数名，或没有 #include 对应头文件。",
    ),
    (
        "has no member named",
        "访问了结构体中不存在的成员：检查成员名拼写和结构体定义。",
    ),
    (
        "incompatible implicit declaration",
        "调用了库函数但参数/返回类型与头文件不一致，通常是缺少 #include。",
    ),
    (
        "redefinition",
        "重复定义了同一个名字：同名变量或函数只能定义一次。",
    ),
    (
        "conflicting types",
        "同一个名字被声明成了不同类型：检查声明与定义是否一致，是否缺少头文件。",
    ),
    (
        "expected expression",
        "表达式不完整：常见于 if/while 的括号里为空，或运算符缺少操作数。",
    ),
    (
        "expected identifier or '(' before",
        "语法错误：检查是否多了右花括号、少了类型名，或使用了中文标点。",
    ),
    (
        "stray '\\'",
        "出现了不该出现的字符：常见于把中文标点（如全角分号、逗号）写进了代码。",
    ),
    (
        "unknown type name",
        "使用了未知的类型名：检查拼写（例如把 int 写成了 Int），或缺少头文件。",
    ),
    ("too few arguments", "调用函数时给出的实参少于形参个数。"),
    ("too many arguments", "调用函数时给出的实参多于形参个数。"),
    (
        "invalid operands",
        "运算符两侧的操作数类型不匹配，例如对指针做了不合法的运算。",
    ),
    (
        "subscripted value is neither array nor pointer",
        "只有数组或指针才能用 [] 下标访问：检查变量类型与声明。",
    ),
    (
        "dereferencing pointer to incomplete type",
        "解引用了指向不完整类型的指针：可能缺少结构体定义或对应头文件。",
    ),
    (
        "assignment to expression with array type",
        "数组名不能整体赋值，请逐个元素赋值或使用 memcpy。",
    ),
    ("assignment of member", "给 const 成员或只读对象赋值。"),
    (
        "discards 'const' qualifier",
        "把 const 指针赋给了普通指针，会丢失只读限定。",
    ),
    ("passing argument", "传递的实参类型与函数原型不匹配。"),
    (
        "format '%",
        "printf/scanf 的格式符与实参类型不匹配：例如用 %d 输出 double、用 %f 输出 int。",
    ),
    ("unused variable", "变量声明了但没有使用（警告）。"),
    (
        "unused-but-set variable",
        "变量只被赋值却没有被使用（警告）。",
    ),
    (
        "suggest parentheses around arithmetic in operand of '||'",
        "|| 或 && 两侧的比较表达式建议加上括号，避免优先级误解。",
    ),
    (
        "comparison of integer expressions of different signedness",
        "比较有符号数与无符号数（例如 int 与 size_t）可能得到非预期结果（警告）。",
    ),
    (
        "control reaches end of non-void function",
        "函数声明返回非 void 类型，但某些执行路径没有 return。",
    ),
    (
        "No such file or directory",
        "找不到被包含的文件：检查 #include 的文件名；自定义头文件不会随提交一起编译。",
    ),
    (
        "undefined reference",
        "链接失败：使用了声明过但没有定义的函数（可能只写了声明忘了写实现）。",
    ),
    (
        "is initialized like a variable declaration",
        "语法混淆：声明与语句写法不匹配。",
    ),
];

/// 返回第一条匹配的中文解释；原文保留，解释只是附加。
pub fn explain_diagnostic(message: &str) -> Option<&'static str> {
    EXPLANATIONS
        .iter()
        .find(|(key, _)| message.contains(key))
        .map(|(_, text)| *text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_follow_srs_78_minimums() {
        assert!(hint_for(CaseStatus::Passed, &HintContext::default()).is_none());
        let tle = hint_for(CaseStatus::Tle, &HintContext::default()).unwrap();
        assert!(tle.contains("循环") && tle.contains("输入"));
        let mle = hint_for(CaseStatus::Mle, &HintContext::default()).unwrap();
        assert!(mle.contains("数组") && mle.contains("递归"));
        // OLE：stdout 与 stderr 的说明不同
        let ole_out = hint_for(
            CaseStatus::Ole,
            &HintContext {
                limit_channel: Some(OutputChannel::Stdout),
                ..Default::default()
            },
        )
        .unwrap();
        let ole_err = hint_for(
            CaseStatus::Ole,
            &HintContext {
                limit_channel: Some(OutputChannel::Stderr),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(ole_out.contains("不是普通答案错误") || ole_out.contains("不属于普通答案错误"));
        assert!(ole_err.contains("stderr") && ole_err.contains("调试"));
        // RE 常见退出码
        let re = hint_for(
            CaseStatus::Re,
            &HintContext {
                exit_code: Some(STATUS_ACCESS_VIOLATION),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(re.contains("数组越界"));
        let re = hint_for(
            CaseStatus::Re,
            &HintContext {
                exit_code: Some(STATUS_STACK_OVERFLOW),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(re.contains("递归"));
        let re = hint_for(
            CaseStatus::Re,
            &HintContext {
                exit_code: Some(7),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(re.contains("除零"));
    }

    /// 阶段 0 实测：ucrt64 的 `abort()` 以 0xC0000409 退出且不刷新缓冲区，两种退出码都要有提示。
    #[test]
    fn abort_exit_codes_mention_lost_buffered_output() {
        for code in [EXIT_ABORT, STATUS_FAST_FAIL] {
            let hint = hint_for(
                CaseStatus::Re,
                &HintContext {
                    exit_code: Some(code),
                    ..Default::default()
                },
            )
            .unwrap();
            assert!(
                hint.contains("abort()") && hint.contains("缓冲区"),
                "{hint}"
            );
        }
    }

    #[test]
    fn wa_hint_differs_for_hidden_cases_and_does_not_leak() {
        let public = hint_for(
            CaseStatus::Wa,
            &HintContext {
                is_public: true,
                first_diff_line: Some(3),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(public.contains("第 3 行"));
        let hidden = hint_for(
            CaseStatus::Wa,
            &HintContext {
                is_public: false,
                first_diff_line: Some(3),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!hidden.contains("第 3 行"), "隐藏用例不泄露差异位置");
        assert!(hidden.contains("隐藏用例"));
    }

    /// 常量与 NTSTATUS 位模式一致，且提示里按 32 位十六进制显示。
    #[test]
    #[allow(clippy::cast_sign_loss)] // 比较的就是 32 位位模式
    fn ntstatus_constants_match_bit_patterns() {
        assert_eq!(STATUS_ACCESS_VIOLATION as u32, 0xC000_0005);
        assert_eq!(STATUS_STACK_OVERFLOW as u32, 0xC000_00FD);
        assert_eq!(STATUS_INTEGER_DIVIDE_BY_ZERO as u32, 0xC000_0094);
        assert_eq!(STATUS_HEAP_CORRUPTION as u32, 0xC000_0374);
        assert_eq!(STATUS_ILLEGAL_INSTRUCTION as u32, 0xC000_001D);
        let re = hint_for(
            CaseStatus::Re,
            &HintContext {
                exit_code: Some(STATUS_ACCESS_VIOLATION),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(re.contains("0xC0000005"), "{re}");
    }

    #[test]
    fn diagnostic_explanations_match_common_errors() {
        assert!(
            explain_diagnostic("expected ';' before 'return'")
                .unwrap()
                .contains("分号")
        );
        assert!(explain_diagnostic("implicit declaration of function 'print'").is_some());
        assert!(
            explain_diagnostic(
                "format '%d' expects argument of type 'int', but argument 2 has type 'double'"
            )
            .is_some()
        );
        assert!(explain_diagnostic("some totally unknown message").is_none());
    }
}
