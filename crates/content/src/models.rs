//! 内容包里的 JSON 文件形状（架构 §13.1）。磁盘上全部 `camelCase`，与前端 DTO 一致。
//!
//! 所有结构体 `deny_unknown_fields`：多写一个字段就是拼写错误或 Schema 漂移，加载期直接判损坏，
//! 不让错误悄悄通过。`schemas/*.json` 是同一形状的 JSON Schema 表达，只给 content-lint 用。

use serde::{Deserialize, Serialize};

use crate::markdown::Heading;

/// `content/manifest.json`：内容版本与大单元顺序（顺序即学习路径顺序，LRN-006）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub content_version: String,
    pub units: Vec<String>,
}

/// `units/<unitId>/unit.json`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnitMeta {
    pub unit_id: String,
    pub title: String,
    /// 学习路径页上的一句话简介。
    pub summary: String,
    pub lessons: Vec<String>,
    pub comprehensive_problems: Vec<String>,
    pub quiz_id: String,
}

/// `lessons/<lessonId>/lesson.json`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LessonMeta {
    pub lesson_id: String,
    pub unit_id: String,
    pub title: String,
    pub tutorial_id: String,
    pub problems: Vec<String>,
}

/// `tutorials/<tutorialId>/meta.json`；正文在同目录 `index.md`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TutorialMeta {
    pub tutorial_id: String,
    pub lesson_id: String,
    pub title: String,
    pub reading_minutes: u32,
}

/// 练习类型（SRS 8.5）：`LESSON` 关联小单元；`UNIT_COMPREHENSIVE` 只关联大单元。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProblemType {
    Lesson,
    UnitComprehensive,
}

/// 难度（SRS 8.1：入门或基础），与练习类型分开管理。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Difficulty {
    Intro,
    Basic,
}

/// `problems/<problemId>/problem.json`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProblemMeta {
    pub problem_id: String,
    pub title: String,
    pub unit_id: String,
    /// `LESSON` 练习所属小单元；`UNIT_COMPREHENSIVE` 必须为 `null`。
    pub lesson_id: Option<String>,
    pub problem_type: ProblemType,
    pub difficulty: Difficulty,
}

/// `tests/public.json` / `tests/hidden.json` 的元素：用例编号从 1 连续。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaseSpec {
    pub number: u32,
    pub input: String,
    pub expected_stdout: String,
}

/// 加载期就驻留内存的一道练习：元数据、模板、提示与全部用例（判题用例由 application 注入
/// `JudgeRequest`，`judge-core` 不读内容包）。题面、参考解答与解析按需读盘。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProblemRecord {
    pub meta: ProblemMeta,
    pub template: String,
    pub hints: Vec<String>,
    pub public_cases: Vec<CaseSpec>,
    pub hidden_cases: Vec<CaseSpec>,
}

/// 加载期驻留内存的教程：元数据 + 解析好的标题（锚点、目录）；正文按需读盘。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TutorialRecord {
    pub meta: TutorialMeta,
    pub headings: Vec<Heading>,
    /// 按出现顺序的锚点 ID（阅读位置与目录用）。
    pub anchors: Vec<String>,
}

/// 题型（SRS 8.6）：单选 / 多选 / 判断。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum QuestionKind {
    SingleChoice,
    MultipleChoice,
    TrueFalse,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QuizOption {
    /// 选项 ID，如 `A`、`B`；判断题固定 `T` / `F`。
    pub id: String,
    pub text: String,
}

/// `quizzes/<quizId>/quiz.json` 里的一道题。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Question {
    pub question_id: String,
    pub kind: QuestionKind,
    pub text: String,
    pub options: Vec<QuizOption>,
    pub points: u32,
    /// 正确选项 ID 列表；单选 / 判断恰好一个，多选至少两个（不分部分分）。
    pub correct: Vec<String>,
    pub explanation: String,
}

/// `quizzes/<quizId>/quiz.json`。`get_quiz` 返回前会去掉 `correct` 与 `explanation`（QUIZ-003）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QuizMeta {
    pub quiz_id: String,
    pub unit_id: String,
    pub title: String,
    pub instructions: String,
    pub total_score: u32,
    pub passing_score: u32,
    pub questions: Vec<Question>,
}
