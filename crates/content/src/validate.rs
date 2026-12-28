//! 内容包语义校验（架构 §13.2 `coverage` 的运行期子集）：关联完整性、用例编号、锚点与测验分值自洽。
//!
//! 这些是运行期依赖的硬约束，`ContentPack::load` 对第一条问题就报 `CONTENT_CORRUPT`；
//! content-lint 在此之上追加编码（UTF-8 无 BOM + LF）、Schema 与数量策略。
//! 校验是纯函数，不读盘：文件级问题（缺文件、JSON 解析失败）由加载器在读取时记录。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::models::{ProblemType, QuizMeta, UnitMeta};
use crate::pack::{ContentKind, ContentPack};

/// 问题类别：content-lint 据此把问题归到架构 §13.2 的检查项下；运行期不区分。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum IssueKind {
    /// JSON 结构：serde 解析失败、字段类型错。
    Schema,
    /// ID 语法、唯一性、与目录名一致、内容版本字符串。
    Id,
    /// 关联 ID 存在、类型正确，以及每类资源的最少数量。
    Link,
    /// 教程只能归属一个小单元。
    Ownership,
    /// 标题锚点显式且教程内唯一。
    Anchor,
    /// 用例与公开样例。
    Case,
    /// 测验分值与答案。
    Quiz,
    /// 编码：UTF-8 无 BOM + LF。
    Encoding,
    /// 编译运行回归（参考解答、模板、教程示例）。
    Regression,
    /// `release` profile 的绝对数量。
    Release,
}

/// 一处内容问题；`path` 指向最能定位问题的文件。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Issue {
    pub kind: IssueKind,
    pub path: PathBuf,
    pub message: String,
}

impl Issue {
    pub fn new(kind: IssueKind, path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self {
            kind,
            path: path.into(),
            message: message.into(),
        }
    }
}

/// 对已加载的索引做语义校验，返回全部问题（可能为空）。
pub fn validate(pack: &ContentPack) -> Vec<Issue> {
    let mut issues = Vec::new();
    check_manifest(pack, &mut issues);
    check_links(pack, &mut issues);
    for problem in pack.problems() {
        check_problem(pack, problem, &mut issues);
    }
    for quiz in pack.quizzes() {
        check_quiz(pack, quiz, &mut issues);
    }
    issues
}

fn check_manifest(pack: &ContentPack, issues: &mut Vec<Issue>) {
    let path = pack.root().join(crate::pack::MANIFEST_FILE);
    let version = &pack.manifest().content_version;
    if version.trim().is_empty() || version.chars().count() > 64 {
        issues.push(Issue::new(
            IssueKind::Id,
            path,
            "contentVersion 必须是 1–64 个字符",
        ));
    } else if !version.bytes().all(|b| b.is_ascii_graphic()) {
        issues.push(Issue::new(
            IssueKind::Id,
            path,
            "contentVersion 只能含可见 ASCII 字符",
        ));
    }
}

/// 清单里已引用过的 ID：既用来判重，也用来反向找孤儿资源。
#[derive(Default)]
struct Seen {
    lessons: BTreeSet<String>,
    tutorials: BTreeSet<String>,
    problems: BTreeSet<String>,
    quizzes: BTreeSet<String>,
}

/// 双向关联：清单里引用的必须存在且反向指向自己；索引里的每项必须恰好被引用一次。
fn check_links(pack: &ContentPack, issues: &mut Vec<Issue>) {
    let mut seen = Seen::default();
    for unit in pack.units() {
        check_unit(pack, unit, &mut seen, issues);
    }
    check_orphans(pack, &seen, issues);
}

fn unit_path(pack: &ContentPack, unit_id: &str) -> PathBuf {
    pack.dir_of(ContentKind::Unit, unit_id).join("unit.json")
}

fn check_unit(pack: &ContentPack, unit: &UnitMeta, seen: &mut Seen, issues: &mut Vec<Issue>) {
    let path = unit_path(pack, &unit.unit_id);
    if unit.lessons.is_empty() {
        issues.push(Issue::new(
            IssueKind::Link,
            &path,
            "大单元没有关联任何小单元",
        ));
    }
    for lesson_id in &unit.lessons {
        if !seen.lessons.insert(lesson_id.clone()) {
            issues.push(Issue::new(
                IssueKind::Id,
                &path,
                format!("小单元 {lesson_id} 被多个大单元引用"),
            ));
        }
        check_lesson(pack, unit, lesson_id, seen, issues);
    }
    if unit.comprehensive_problems.is_empty() {
        issues.push(Issue::new(
            IssueKind::Link,
            &path,
            "大单元没有关联任何综合练习",
        ));
    }
    for problem_id in &unit.comprehensive_problems {
        check_problem_ref(
            pack,
            problem_id,
            &path,
            None,
            ProblemType::UnitComprehensive,
            &unit.unit_id,
            &mut seen.problems,
            issues,
        );
    }
    if !seen.quizzes.insert(unit.quiz_id.clone()) {
        issues.push(Issue::new(
            IssueKind::Id,
            &path,
            format!("测验 {} 被多个大单元引用", unit.quiz_id),
        ));
    }
    match pack.quiz(&unit.quiz_id) {
        None => issues.push(Issue::new(
            IssueKind::Link,
            &path,
            format!("关联的测验 {} 不存在", unit.quiz_id),
        )),
        Some(quiz) if quiz.unit_id != unit.unit_id => issues.push(Issue::new(
            IssueKind::Link,
            pack.dir_of(ContentKind::Quiz, &unit.quiz_id)
                .join("quiz.json"),
            format!("unitId 应为 {}，实际为 {}", unit.unit_id, quiz.unit_id),
        )),
        Some(_) => {}
    }
}

fn check_lesson(
    pack: &ContentPack,
    unit: &UnitMeta,
    lesson_id: &str,
    seen: &mut Seen,
    issues: &mut Vec<Issue>,
) {
    let unit_path = unit_path(pack, &unit.unit_id);
    let Some(lesson) = pack.lesson(lesson_id) else {
        issues.push(Issue::new(
            IssueKind::Link,
            unit_path,
            format!("关联的小单元 {lesson_id} 不存在"),
        ));
        return;
    };
    let lesson_path = pack
        .dir_of(ContentKind::Lesson, lesson_id)
        .join("lesson.json");
    if lesson.unit_id != unit.unit_id {
        issues.push(Issue::new(
            IssueKind::Link,
            &lesson_path,
            format!("unitId 应为 {}，实际为 {}", unit.unit_id, lesson.unit_id),
        ));
    }
    if !seen.tutorials.insert(lesson.tutorial_id.clone()) {
        issues.push(Issue::new(
            IssueKind::Ownership,
            &lesson_path,
            format!("教程 {} 被多个小单元引用", lesson.tutorial_id),
        ));
    }
    match pack.tutorial(&lesson.tutorial_id) {
        None => issues.push(Issue::new(
            IssueKind::Link,
            &lesson_path,
            format!("关联的教程 {} 不存在", lesson.tutorial_id),
        )),
        Some(tutorial) if tutorial.meta.lesson_id != lesson_id => issues.push(Issue::new(
            IssueKind::Link,
            pack.dir_of(ContentKind::Tutorial, &lesson.tutorial_id)
                .join("meta.json"),
            format!(
                "lessonId 应为 {lesson_id}，实际为 {}",
                tutorial.meta.lesson_id
            ),
        )),
        Some(_) => {}
    }
    if lesson.problems.is_empty() {
        issues.push(Issue::new(
            IssueKind::Link,
            &lesson_path,
            "小单元没有关联任何练习",
        ));
    }
    for problem_id in &lesson.problems {
        check_problem_ref(
            pack,
            problem_id,
            &lesson_path,
            Some(lesson_id),
            ProblemType::Lesson,
            &unit.unit_id,
            &mut seen.problems,
            issues,
        );
    }
}

/// 反向：未被引用的孤儿资源不得存在（内容清单必须显式声明关联，架构 §13.1）。
fn check_orphans(pack: &ContentPack, seen: &Seen, issues: &mut Vec<Issue>) {
    for id in pack.lessons().map(|lesson| &lesson.lesson_id) {
        if !seen.lessons.contains(id) {
            issues.push(Issue::new(
                IssueKind::Link,
                pack.dir_of(ContentKind::Lesson, id),
                "小单元未被任何大单元引用",
            ));
        }
    }
    for id in pack.tutorials().map(|tutorial| &tutorial.meta.tutorial_id) {
        if !seen.tutorials.contains(id) {
            issues.push(Issue::new(
                IssueKind::Link,
                pack.dir_of(ContentKind::Tutorial, id),
                "教程未被任何小单元引用",
            ));
        }
    }
    for id in pack.problems().map(|problem| &problem.meta.problem_id) {
        if !seen.problems.contains(id) {
            issues.push(Issue::new(
                IssueKind::Link,
                pack.dir_of(ContentKind::Problem, id),
                "练习未被任何清单引用",
            ));
        }
    }
    for id in pack.quizzes().map(|quiz| &quiz.quiz_id) {
        if !seen.quizzes.contains(id) {
            issues.push(Issue::new(
                IssueKind::Link,
                pack.dir_of(ContentKind::Quiz, id),
                "测验未被任何大单元引用",
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn check_problem_ref(
    pack: &ContentPack,
    problem_id: &str,
    referer: &PathBuf,
    expected_lesson: Option<&str>,
    expected_type: ProblemType,
    unit_id: &str,
    problems_seen: &mut BTreeSet<String>,
    issues: &mut Vec<Issue>,
) {
    if !problems_seen.insert(problem_id.to_string()) {
        issues.push(Issue::new(
            IssueKind::Id,
            referer,
            format!("练习 {problem_id} 被引用多次"),
        ));
    }
    let Some(problem) = pack.problem(problem_id) else {
        issues.push(Issue::new(
            IssueKind::Link,
            referer,
            format!("关联的练习 {problem_id} 不存在"),
        ));
        return;
    };
    let meta = &problem.meta;
    let path = pack
        .dir_of(ContentKind::Problem, problem_id)
        .join("problem.json");
    if meta.problem_type != expected_type {
        issues.push(Issue::new(
            IssueKind::Link,
            &path,
            format!(
                "problemType 应为 {expected_type:?}，实际为 {:?}",
                meta.problem_type
            ),
        ));
    }
    if meta.lesson_id.as_deref() != expected_lesson {
        issues.push(Issue::new(
            IssueKind::Link,
            &path,
            format!(
                "lessonId 应为 {}，实际为 {:?}",
                expected_lesson.unwrap_or("null"),
                meta.lesson_id
            ),
        ));
    }
    if meta.unit_id != unit_id {
        issues.push(Issue::new(
            IssueKind::Link,
            &path,
            format!("unitId 应为 {unit_id}，实际为 {}", meta.unit_id),
        ));
    }
}

fn check_problem(
    pack: &ContentPack,
    problem: &crate::models::ProblemRecord,
    issues: &mut Vec<Issue>,
) {
    let dir = pack.dir_of(ContentKind::Problem, &problem.meta.problem_id);
    if problem.meta.title.trim().is_empty() {
        issues.push(Issue::new(
            IssueKind::Case,
            dir.join("problem.json"),
            "title 不能为空",
        ));
    }
    if problem.template.trim().is_empty() {
        issues.push(Issue::new(
            IssueKind::Case,
            dir.join("template.c"),
            "模板为空",
        ));
    }
    if problem.hints.is_empty() || problem.hints.iter().any(|hint| hint.trim().is_empty()) {
        issues.push(Issue::new(
            IssueKind::Case,
            dir.join("hints.json"),
            "至少需要一条非空提示",
        ));
    }
    if problem.public_cases.is_empty() {
        issues.push(Issue::new(
            IssueKind::Case,
            dir.join("tests/public.json"),
            "至少需要一个公开用例",
        ));
    }
    check_cases(
        &problem.public_cases,
        &dir.join("tests/public.json"),
        issues,
    );
    check_cases(
        &problem.hidden_cases,
        &dir.join("tests/hidden.json"),
        issues,
    );
}

/// 编号从 1 连续、不重号（`judge-core::validate` 也会拒绝违规用例，这里提前到加载期）。
fn check_cases(cases: &[crate::models::CaseSpec], path: &PathBuf, issues: &mut Vec<Issue>) {
    for (index, case) in cases.iter().enumerate() {
        if case.number as usize != index + 1 {
            issues.push(Issue::new(
                IssueKind::Case,
                path,
                format!("用例编号应为 {}，实际为 {}", index + 1, case.number),
            ));
        }
    }
}

/// 测验分值自洽（SRS 8.6、架构 §9.3）：阶段 1c 起 `quiz-core::validate` 成为评分侧权威，这里保留形状约束。
fn check_quiz(pack: &ContentPack, quiz: &QuizMeta, issues: &mut Vec<Issue>) {
    let path = pack
        .dir_of(ContentKind::Quiz, &quiz.quiz_id)
        .join("quiz.json");
    if quiz.title.trim().is_empty() {
        issues.push(Issue::new(IssueKind::Quiz, &path, "title 不能为空"));
    }
    if quiz.questions.is_empty() {
        issues.push(Issue::new(IssueKind::Quiz, &path, "测验没有题目"));
    }
    let mut question_ids = BTreeSet::new();
    let mut total = 0u32;
    for question in &quiz.questions {
        if !question_ids.insert(&question.question_id) {
            issues.push(Issue::new(
                IssueKind::Quiz,
                &path,
                format!("题目 {}：questionId 重复", question.question_id),
            ));
        }
        check_question(&path, question, issues);
        total = total.saturating_add(question.points);
    }
    if quiz.total_score != total {
        issues.push(Issue::new(
            IssueKind::Quiz,
            &path,
            format!(
                "totalScore 应为各题分值之和 {total}，实际为 {}",
                quiz.total_score
            ),
        ));
    }
    if quiz.passing_score == 0 || quiz.passing_score > quiz.total_score {
        issues.push(Issue::new(
            IssueKind::Quiz,
            &path,
            format!(
                "passingScore 必须满足 0 < passingScore ≤ totalScore（{}）",
                quiz.total_score
            ),
        ));
    }
}

fn check_question(path: &Path, question: &crate::models::Question, issues: &mut Vec<Issue>) {
    use crate::models::QuestionKind;
    let at = format!("题目 {}", question.question_id);
    if question.text.trim().is_empty() {
        issues.push(Issue::new(IssueKind::Quiz, path, format!("{at}：题干为空")));
    }
    if question.explanation.trim().is_empty() {
        issues.push(Issue::new(IssueKind::Quiz, path, format!("{at}：解析为空")));
    }
    if question.points == 0 {
        issues.push(Issue::new(
            IssueKind::Quiz,
            path,
            format!("{at}：分值必须大于 0"),
        ));
    }

    let mut option_ids = BTreeSet::new();
    for option in &question.options {
        if !option_ids.insert(option.id.as_str()) {
            issues.push(Issue::new(
                IssueKind::Quiz,
                path,
                format!("{at}：选项 {} 重复", option.id),
            ));
        }
        if option.text.trim().is_empty() {
            issues.push(Issue::new(
                IssueKind::Quiz,
                path,
                format!("{at}：选项 {} 文本为空", option.id),
            ));
        }
    }
    if question.options.len() < 2 {
        issues.push(Issue::new(
            IssueKind::Quiz,
            path,
            format!("{at}：至少两个选项"),
        ));
    }
    let correct: BTreeSet<&str> = question.correct.iter().map(String::as_str).collect();
    if correct.len() != question.correct.len() {
        issues.push(Issue::new(
            IssueKind::Quiz,
            path,
            format!("{at}：correct 含重复选项"),
        ));
    }
    for id in &correct {
        if !option_ids.contains(id) {
            issues.push(Issue::new(
                IssueKind::Quiz,
                path,
                format!("{at}：correct 引用了不存在的选项 {id}"),
            ));
        }
    }
    match question.kind {
        QuestionKind::SingleChoice | QuestionKind::TrueFalse if question.correct.len() != 1 => {
            issues.push(Issue::new(
                IssueKind::Quiz,
                path,
                format!("{at}：单选 / 判断题必须恰好一个正确选项"),
            ));
        }
        QuestionKind::MultipleChoice if question.correct.len() < 2 => {
            issues.push(Issue::new(
                IssueKind::Quiz,
                path,
                format!("{at}：多选题至少两个正确选项"),
            ));
        }
        QuestionKind::TrueFalse if question.options.len() != 2 => {
            issues.push(Issue::new(
                IssueKind::Quiz,
                path,
                format!("{at}：判断题必须恰好两个选项"),
            ));
        }
        _ => {}
    }
}
