//! 文本报告（`--json` 时直接序列化 [`Report`]，不走这里）。

use std::fmt::Write as _;

use crate::{Check, Profile, Report, Status, display_path};

/// 控制台 GBK 环境也能读的纯文本报告：每项一行，问题缩进列出，路径尽量相对仓库根。
pub fn text(report: &Report) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "content-lint {}  {}（版本 {}）",
        report.profile.name(),
        display_path(&report.content_dir),
        report.content_version.as_deref().unwrap_or("?")
    );
    if report.profile == Profile::Release {
        out.push_str("release profile = coverage 全部检查 + 绝对数量（ADR-018）\n");
    }
    for check in &report.checks {
        let mark = match check.status {
            Status::Passed => "PASS",
            Status::Failed => "FAIL",
            Status::Skipped => "SKIP",
        };
        let _ = writeln!(out, "{mark}  {} {}", number(check.id), check.title);
        for issue in &check.issues {
            let _ = writeln!(
                out,
                "      - {}：{}",
                display_path(&issue.path),
                issue.message
            );
        }
    }
    let regression = &report.regression;
    let _ = writeln!(
        out,
        "回归段：模板 {} / 参考解答 {} / 教程示例 {}",
        regression.templates, regression.solutions, regression.examples
    );
    if report.passed() {
        out.push_str("结果：通过");
        if report.skipped_count() > 0 {
            let _ = write!(
                out,
                "（{} 项已跳过，跳过不等于验证通过）",
                report.skipped_count()
            );
        }
        out.push('\n');
    } else {
        let _ = writeln!(out, "结果：失败（{} 处问题）", report.issue_count());
    }
    out
}

/// ①–⑩ 的带圈数字；超过 10 的退回普通数字。
fn number(id: u8) -> String {
    const CIRCLED: [&str; 10] = ["①", "②", "③", "④", "⑤", "⑥", "⑦", "⑧", "⑨", "⑩"];
    CIRCLED
        .get(usize::from(id) - 1)
        .map_or_else(|| format!("#{id}"), std::string::ToString::to_string)
}

/// 测试与 CLI 共用：找出某编号的检查项。
pub fn find(report: &Report, id: u8) -> Option<&Check> {
    report.checks.iter().find(|check| check.id == id)
}
