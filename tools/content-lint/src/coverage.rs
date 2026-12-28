//! ②⑥⑦⑧ 中超出 `content::validate` 的策略检查：磁盘目录、数量策略、样例围栏一致性与编码。
//!
//! 这些规则只在构建期执行（运行期不做全量哈希与编码扫描，架构 §13.2 第 10 条）。

use std::path::Path;

use content::{CaseSpec, ContentKind, ContentPack, Issue, IssueKind, is_valid_id, scan_fences};

/// 公开 / 隐藏用例的数量策略（SRS 8.4；架构 §13.2 第 6 条）。
pub const PUBLIC_CASE_RANGE: (usize, usize) = (1, 2);
pub const HIDDEN_CASE_RANGE: (usize, usize) = (5, 8);
/// 首版测验规范（QUIZ-005）。
pub const QUIZ_QUESTIONS: usize = 10;
pub const QUIZ_QUESTION_POINTS: u32 = 10;
pub const QUIZ_TOTAL_SCORE: u32 = 100;
pub const QUIZ_PASSING_SCORE: u32 = 60;

/// ② 磁盘上的资源目录：目录名必须是合法 ID，且都被清单引用（孤儿目录在加载器里不可见）。
pub fn check_directories(root: &Path, pack: &ContentPack) -> Vec<Issue> {
    let mut issues = Vec::new();
    for kind in [
        ContentKind::Unit,
        ContentKind::Lesson,
        ContentKind::Tutorial,
        ContentKind::Problem,
        ContentKind::Quiz,
    ] {
        let dir = root.join(kind.dir_name());
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let valid = is_valid_id(&name);
            if !valid {
                issues.push(Issue::new(
                    IssueKind::Id,
                    entry.path(),
                    format!(
                        "{}目录名「{name}」不是合法 ID（小写字母、数字、连字符，且不是 Windows 保留名）",
                        kind.label()
                    ),
                ));
            }
            let known = match kind {
                ContentKind::Unit => pack.unit(&name).is_some(),
                ContentKind::Lesson => pack.lesson(&name).is_some(),
                ContentKind::Tutorial => pack.tutorial(&name).is_some(),
                ContentKind::Problem => pack.problem(&name).is_some(),
                ContentKind::Quiz => pack.quiz(&name).is_some(),
            };
            if valid && !known {
                issues.push(Issue::new(
                    IssueKind::Link,
                    entry.path(),
                    format!(
                        "{}目录存在但未被清单引用，或其文件无法加载（架构 §13.1：关联必须显式声明）",
                        kind.label()
                    ),
                ));
            }
        }
    }
    issues
}

/// ⑥ 公开 1–2、隐藏 5–8；`statement.md` 的 `sample-input` / `sample-expected` 围栏与 `public.json` 逐条一致（SRS 8.4）。
pub fn check_cases(pack: &ContentPack) -> Vec<Issue> {
    let mut issues = Vec::new();
    for problem in pack.problems() {
        let id = &problem.meta.problem_id;
        let dir = pack.dir_of(ContentKind::Problem, id);
        let public = &problem.public_cases;
        if !(PUBLIC_CASE_RANGE.0..=PUBLIC_CASE_RANGE.1).contains(&public.len()) {
            issues.push(Issue::new(
                IssueKind::Case,
                dir.join("tests").join("public.json"),
                format!(
                    "公开用例应为 {}–{} 个，实际为 {} 个",
                    PUBLIC_CASE_RANGE.0,
                    PUBLIC_CASE_RANGE.1,
                    public.len()
                ),
            ));
        }
        if !(HIDDEN_CASE_RANGE.0..=HIDDEN_CASE_RANGE.1).contains(&problem.hidden_cases.len()) {
            issues.push(Issue::new(
                IssueKind::Case,
                dir.join("tests").join("hidden.json"),
                format!(
                    "隐藏用例应为 {}–{} 个，实际为 {} 个",
                    HIDDEN_CASE_RANGE.0,
                    HIDDEN_CASE_RANGE.1,
                    problem.hidden_cases.len()
                ),
            ));
        }
        let Ok(statement) = pack.problem_statement(id) else {
            // 读不出来已由加载器报告。
            continue;
        };
        issues.extend(check_samples(&dir.join("statement.md"), &statement, public));
    }
    issues
}

fn check_samples(path: &Path, statement: &str, public: &[CaseSpec]) -> Vec<Issue> {
    let fences = scan_fences(statement);
    let mut samples: Vec<(Option<&str>, Option<&str>, usize)> = Vec::new();
    let mut index = 0;
    while index < fences.len() {
        let fence = &fences[index];
        match fence.lang.as_str() {
            "sample-input" => {
                let expected = fences
                    .get(index + 1)
                    .filter(|f| f.lang == "sample-expected");
                if expected.is_none() {
                    return vec![Issue::new(
                        IssueKind::Case,
                        path,
                        format!(
                            "第 {} 行的 sample-input 后应紧跟 sample-expected 围栏",
                            fence.line
                        ),
                    )];
                }
                samples.push((
                    Some(fence.body.as_str()),
                    expected.map(|f| f.body.as_str()),
                    fence.line,
                ));
                index += 2;
            }
            "sample-expected" => {
                return vec![Issue::new(
                    IssueKind::Case,
                    path,
                    format!(
                        "第 {} 行的 sample-expected 前缺少 sample-input 围栏",
                        fence.line
                    ),
                )];
            }
            _ => index += 1,
        }
    }
    let mut issues = Vec::new();
    if samples.len() != public.len() {
        issues.push(Issue::new(
            IssueKind::Case,
            path,
            format!(
                "题面列出 {} 组样例，public.json 有 {} 个公开用例；题面必须展示全部公开用例（SRS 8.4）",
                samples.len(),
                public.len()
            ),
        ));
    }
    for (position, ((input, expected, line), case)) in samples.iter().zip(public).enumerate() {
        if normalize(input.unwrap_or_default()) != normalize(&case.input) {
            issues.push(Issue::new(
                IssueKind::Case,
                path,
                format!(
                    "第 {} 行样例 {} 的输入与 public.json 第 {} 条不一致",
                    line,
                    position + 1,
                    case.number
                ),
            ));
        }
        if normalize(expected.unwrap_or_default()) != normalize(&case.expected_stdout) {
            issues.push(Issue::new(
                IssueKind::Case,
                path,
                format!(
                    "第 {} 行样例 {} 的输出与 public.json 第 {} 条不一致",
                    line,
                    position + 1,
                    case.number
                ),
            ));
        }
    }
    issues
}

/// 比较前去掉行尾空白与末尾空行（与判题规范化同向，但只用于「题面与用例一致」的判断）。
fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n")
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim_end()
        .to_string()
}

/// ⑦ QUIZ-005：每份测验 10 题、每题 10 分、总分 100、通过分 60。
pub fn check_quiz_policy(pack: &ContentPack) -> Vec<Issue> {
    let mut issues = Vec::new();
    for quiz in pack.quizzes() {
        let path = pack
            .dir_of(ContentKind::Quiz, &quiz.quiz_id)
            .join("quiz.json");
        if quiz.questions.len() != QUIZ_QUESTIONS {
            issues.push(Issue::new(
                IssueKind::Quiz,
                &path,
                format!(
                    "首版规范固定每份测验 {QUIZ_QUESTIONS} 题（QUIZ-005），实际为 {} 题",
                    quiz.questions.len()
                ),
            ));
        }
        for question in &quiz.questions {
            if question.points != QUIZ_QUESTION_POINTS {
                issues.push(Issue::new(
                    IssueKind::Quiz,
                    &path,
                    format!(
                        "题目 {} 分值应为 {QUIZ_QUESTION_POINTS} 分，实际为 {} 分",
                        question.question_id, question.points
                    ),
                ));
            }
        }
        if quiz.total_score != QUIZ_TOTAL_SCORE {
            issues.push(Issue::new(
                IssueKind::Quiz,
                &path,
                format!(
                    "totalScore 应为 {QUIZ_TOTAL_SCORE}，实际为 {}",
                    quiz.total_score
                ),
            ));
        }
        if quiz.passing_score != QUIZ_PASSING_SCORE {
            issues.push(Issue::new(
                IssueKind::Quiz,
                &path,
                format!(
                    "passingScore 应为 {QUIZ_PASSING_SCORE}，实际为 {}",
                    quiz.passing_score
                ),
            ));
        }
    }
    issues
}

/// ⑧ 所有内容文件：UTF-8 无 BOM、只用 LF、非空文本（SRS 8.4：BOM 会让该题所有提交判 WA）。
pub fn check_encoding(root: &Path) -> Vec<Issue> {
    let mut issues = Vec::new();
    walk(root, &mut |path| {
        let Ok(bytes) = std::fs::read(path) else {
            return;
        };
        let has_bom = bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
        let body = if has_bom { &bytes[3..] } else { &bytes[..] };
        match std::str::from_utf8(body) {
            Err(err) => issues.push(Issue::new(
                IssueKind::Encoding,
                path,
                format!("不是合法的 UTF-8 文本（{err}）"),
            )),
            Ok(text) => {
                if has_bom {
                    issues.push(Issue::new(
                        IssueKind::Encoding,
                        path,
                        "含 UTF-8 BOM（SRS 8.4：BOM 会让该题所有提交判 WA）",
                    ));
                }
                if text.contains('\r') {
                    issues.push(Issue::new(
                        IssueKind::Encoding,
                        path,
                        "含回车符（CR）；内容文件必须只用 LF 换行",
                    ));
                }
                if text.trim().is_empty()
                    && path
                        .extension()
                        .is_some_and(|ext| ext == "md" || ext == "c")
                {
                    issues.push(Issue::new(
                        IssueKind::Encoding,
                        path,
                        "空文件：题面 / 解析 / 源码不能为空",
                    ));
                }
            }
        }
    });
    issues
}

fn walk(dir: &Path, visit: &mut dyn FnMut(&Path)) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            walk(&entry.path(), visit);
        } else {
            visit(&entry.path());
        }
    }
}
