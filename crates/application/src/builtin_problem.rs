//! 内置占位题（阶段 0(b)）。阶段 1 由 `crates/content` 内容包替换，接口保持 [`ProblemTemplates`]。
//!
//! `judge-core` 不读取内容仓库，用例由这里注入 `JudgeRequest.test_cases`（架构 §8.2）。
//! 用例编号从 1 连续、不重号，`judge-core::validate` 会拒绝违规内容。

use judge_core::ResourceLimits;
use judge_core::protocol::TestCase;
use serde::Serialize;
use storage::ProblemTemplates;

pub const BUILTIN_PROBLEM_ID: &str = "hello-sum";
pub const CONTENT_VERSION: &str = "2026.12";

/// 桌面端注入的内存上限（SRS 7.7：256 MiB）。
pub const MEMORY_LIMIT_BYTES: u64 = 256 << 20;

/// 面向前端的公开用例（隐藏用例永不出现在任何 DTO 里，架构 §8.3）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicCase {
    pub number: u32,
    pub input: String,
    pub expected_stdout: String,
}

/// 工作区需要的题面信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemSummary {
    pub problem_id: String,
    pub title: String,
    pub statement: String,
    pub content_version: String,
    pub template: String,
    pub case_timeout_ms: u64,
    pub memory_limit_mib: u64,
    pub public_cases: Vec<PublicCase>,
}

#[derive(Debug, Clone)]
pub struct BuiltinProblem {
    pub id: String,
    pub title: String,
    pub statement: String,
    pub template: String,
    pub cases: Vec<TestCase>,
}

impl BuiltinProblem {
    pub fn hello_sum() -> Self {
        Self {
            id: BUILTIN_PROBLEM_ID.to_string(),
            title: "A + B 问题".to_string(),
            statement: "\
输入
    两个整数 a、b（-1000000 ≤ a, b ≤ 1000000），用空格分隔。
输出
    一行，a + b 的值。
样例
    输入 1 2，输出 3
提示
    用 scanf 读入两个 int，用 printf 输出结果并换行。"
                .to_string(),
            template: "#include <stdio.h>\n\nint main(void) {\n    int a, b;\n    // TODO: 读入 a、b 并输出 a + b\n    return 0;\n}\n"
                .to_string(),
            cases: vec![
                TestCase { number: 1, is_public: true, input: "1 2\n".to_string(), expected_stdout: "3\n".to_string() },
                TestCase { number: 2, is_public: true, input: "10 20\n".to_string(), expected_stdout: "30\n".to_string() },
                TestCase { number: 3, is_public: false, input: "-5 5\n".to_string(), expected_stdout: "0\n".to_string() },
                TestCase { number: 4, is_public: false, input: "1000000 1000000\n".to_string(), expected_stdout: "2000000\n".to_string() },
            ],
        }
    }

    /// 面向前端的摘要：只含公开用例。
    pub fn summary(&self) -> ProblemSummary {
        let limits = ResourceLimits::default();
        ProblemSummary {
            problem_id: self.id.clone(),
            title: self.title.clone(),
            statement: self.statement.clone(),
            content_version: CONTENT_VERSION.to_string(),
            template: self.template.clone(),
            case_timeout_ms: u64::try_from(limits.case_timeout.as_millis()).unwrap_or(u64::MAX),
            memory_limit_mib: MEMORY_LIMIT_BYTES >> 20,
            public_cases: self
                .cases
                .iter()
                .filter(|case| case.is_public)
                .map(|case| PublicCase {
                    number: case.number,
                    input: case.input.clone(),
                    expected_stdout: case.expected_stdout.clone(),
                })
                .collect(),
        }
    }
}

/// 阶段 0(b) 的全部题目；目前只有一道。
#[derive(Debug, Clone)]
pub struct BuiltinProblems {
    problems: Vec<BuiltinProblem>,
}

impl BuiltinProblems {
    pub fn new() -> Self {
        Self {
            problems: vec![BuiltinProblem::hello_sum()],
        }
    }

    pub fn get(&self, problem_id: &str) -> Option<&BuiltinProblem> {
        self.problems.iter().find(|p| p.id == problem_id)
    }

    /// 题目 ID 列表（`BootContext` 用）。
    pub fn ids(&self) -> Vec<String> {
        self.problems.iter().map(|p| p.id.clone()).collect()
    }
}

impl Default for BuiltinProblems {
    fn default() -> Self {
        Self::new()
    }
}

impl ProblemTemplates for BuiltinProblems {
    fn template(&self, problem_id: &str) -> Option<String> {
        self.get(problem_id).map(|p| p.template.clone())
    }

    fn content_version(&self, problem_id: &str) -> Option<String> {
        self.get(problem_id).map(|_| CONTENT_VERSION.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cases_are_numbered_from_one_without_gaps_and_have_public_cases() {
        let problem = BuiltinProblem::hello_sum();
        for (index, case) in problem.cases.iter().enumerate() {
            assert_eq!(case.number as usize, index + 1);
        }
        assert!(problem.cases.iter().any(|c| c.is_public));
        assert!(problem.cases.iter().any(|c| !c.is_public));
    }

    #[test]
    fn summary_never_leaks_hidden_cases() {
        let summary = BuiltinProblem::hello_sum().summary();
        assert_eq!(summary.public_cases.len(), 2);
        let json = serde_json::to_string(&summary).expect("序列化");
        // 题面里的数值范围本身含 1000000，所以用隐藏用例的完整输入输出文本判断。
        assert!(!json.contains("1000000 1000000"));
        assert!(!json.contains("-5 5"));
        assert!(!json.contains("2000000"));
    }
}
