//! ⑩ `release` profile 的绝对数量（ADR-018：只在发布前执行，阶段 1 的缩小内容包必然不够）。

use content::{ContentPack, Issue, IssueKind};
use serde::Serialize;

/// 首版发布要求的资源数量：12 个大单元、24 个小单元、24 道小单元练习、12 道综合练习、12 份测验。
pub const EXPECTED: Counts = Counts {
    units: 12,
    lessons: 24,
    lesson_problems: 24,
    comprehensive_problems: 12,
    quizzes: 12,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub units: usize,
    pub lessons: usize,
    pub lesson_problems: usize,
    pub comprehensive_problems: usize,
    pub quizzes: usize,
}

/// 从已加载的索引统计（与学习路径同一口径：按类型分别计数）。
pub fn counts(pack: &ContentPack) -> Counts {
    let lesson_problems = pack
        .problems()
        .filter(|problem| problem.meta.lesson_id.is_some())
        .count();
    Counts {
        units: pack.unit_ids().len(),
        lessons: pack.lessons().count(),
        lesson_problems,
        comprehensive_problems: pack.problems().count() - lesson_problems,
        quizzes: pack.quizzes().count(),
    }
}

/// 逐项比较；每项不足各报一条，路径都指向清单。
pub fn check(pack: &ContentPack) -> Vec<Issue> {
    let actual = counts(pack);
    let path = pack.root().join(content::MANIFEST_FILE);
    let mut issues = Vec::new();
    for (label, expected, actual) in [
        ("个大单元", EXPECTED.units, actual.units),
        ("个小单元", EXPECTED.lessons, actual.lessons),
        (
            "道小单元练习",
            EXPECTED.lesson_problems,
            actual.lesson_problems,
        ),
        (
            "道综合练习",
            EXPECTED.comprehensive_problems,
            actual.comprehensive_problems,
        ),
        ("份测验", EXPECTED.quizzes, actual.quizzes),
    ] {
        if actual < expected {
            issues.push(Issue::new(
                IssueKind::Release,
                &path,
                format!("release 要求至少 {expected} {label}，实际为 {actual}（ADR-018）"),
            ));
        }
    }
    issues
}
