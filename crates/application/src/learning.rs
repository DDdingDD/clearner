//! 学习路径派生（SRS LRN-001～015；架构 §9.1 派生表、§8.1 `get_learning_path`）。
//!
//! [`derive_learning_path`] 是纯函数：内容包 + 当前用户的全部进度行 → 整棵路径树与推荐项，
//! 派生值不落库（LRN-012）。查询次数固定（`problem_progress` + `tutorial_progress` + `quiz_attempts` 各一次），
//! 不随内容条目数增长（NFR-PERF-004）。
//!
//! 测验成绩来自 `quiz_attempts`，由 [`quiz_outcome_map`] 一次取回后折叠成 [`QuizOutcome`]（D11）：
//! 通过看任一版本，最近成绩看最新一条，最佳成绩只在当前内容版本内比较。

use std::collections::HashMap;
use std::sync::Arc;

use content::{ContentPack, UnitMeta};
use judge_core::OperationError;
use serde::Serialize;
use storage::{ProgressRow, Storage, TutorialProgressRow};

use crate::code::UserContext;
use crate::problems::{ProblemListItem, lesson_problems, list_item, progress_map};
use crate::quiz::quiz_storage;
use crate::tutorials::tutorial_map;
use crate::user::UserService;

/// 小单元状态（LRN-012）：`COMPLETED` = 教程已读 ∧ 该小单元全部 LESSON 练习完成。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LessonStatus {
    NotStarted,
    InProgress,
    Completed,
}

/// 大单元状态（LRN-013）：`COMPLETED` = 全部小单元完成 ∧ 至少一道综合练习完成 ∧ 测验通过。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UnitStatus {
    NotStarted,
    InProgress,
    Completed,
}

/// 测验状态（LRN-013）：`PASSED` = 任一内容版本有过通过记录。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum QuizStatus {
    NotPassed,
    Passed,
}

/// 路径上的测验节点（LRN-003）：只有标题与成绩摘要，不含题目；`lastScore` 跨版本取最新一条，
/// `bestScore` 只在当前内容版本内取最高（无则 `None`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuizNode {
    pub quiz_id: String,
    pub title: String,
    pub status: QuizStatus,
    pub last_score: Option<u32>,
    pub best_score: Option<u32>,
    pub total_score: u32,
    pub passing_score: u32,
}

/// 小单元里的教程（LRN-002）：已读与最近阅读锚点来自 `tutorial_progress`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TutorialRef {
    pub tutorial_id: String,
    pub title: String,
    pub reading_minutes: u32,
    pub read: bool,
    pub last_anchor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LessonNode {
    pub lesson_id: String,
    pub title: String,
    pub status: LessonStatus,
    pub tutorial: TutorialRef,
    /// 该小单元的 LESSON 练习，按内容包顺序（LRN-006）。
    pub problems: Vec<ProblemListItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitNode {
    pub unit_id: String,
    pub title: String,
    pub summary: String,
    pub status: UnitStatus,
    pub lessons: Vec<LessonNode>,
    /// 综合练习不属于任何小单元（PRB-001），挂在大单元下。
    pub comprehensive_problems: Vec<ProblemListItem>,
    pub quiz: QuizNode,
}

/// 推荐项（LRN-014，按单元推进）：第一个未全部完成的大单元内，依次推荐
/// 未完成小单元 → 未完成综合练习 → 测验；该单元完成才看下一单元。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "SCREAMING_SNAKE_CASE",
    rename_all_fields = "camelCase"
)]
pub enum RecommendedItem {
    Lesson { lesson_id: String },
    ComprehensiveProblem { problem_id: String },
    Quiz { quiz_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LearningPath {
    /// manifest 顺序（LRN-001）。
    pub units: Vec<UnitNode>,
    pub recommended_item: Option<RecommendedItem>,
    /// 全部大单元完成；此时 `recommended_item` 为 `None`。
    pub all_completed: bool,
}

/// 某测验的通过状态与成绩摘要（LRN-013、D11），由 [`quiz_outcome_map`] 从 `quiz_attempts` 折叠。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QuizOutcome {
    pub passed: bool,
    pub last_score: Option<u32>,
    pub best_score: Option<u32>,
}

/// 当前用户全部测验的成绩事实，按 `quiz_id` 索引；学习路径派生恒定一次查询。
pub(crate) async fn quiz_outcome_map(
    storage: &Storage,
    user_id: &str,
    content_version: &str,
) -> Result<HashMap<String, QuizOutcome>, OperationError> {
    Ok(storage
        .quiz_outcome_rows(user_id, content_version)
        .await
        .map_err(quiz_storage)?
        .into_iter()
        .map(|row| {
            (
                row.quiz_id.clone(),
                QuizOutcome {
                    passed: row.ever_passed,
                    last_score: Some(row.last_score),
                    best_score: row.best_score_current,
                },
            )
        })
        .collect())
}

/// 派生输入：内容包 + 当前用户的全部进度；全部只读。
#[derive(Debug, Clone, Copy)]
pub struct LearningFacts<'a> {
    pub content: &'a ContentPack,
    pub problems: &'a HashMap<String, ProgressRow>,
    pub tutorials: &'a HashMap<String, TutorialProgressRow>,
    pub quiz_outcomes: &'a HashMap<String, QuizOutcome>,
}

/// 由事实派生整棵路径树（架构 §9.1）。大单元按 manifest 顺序，小单元与练习按各自清单顺序。
pub fn derive_learning_path(facts: &LearningFacts<'_>) -> LearningPath {
    let content = facts.content;
    let version = content.content_version();
    let mut recommended_item = None;
    let units: Vec<UnitNode> = content
        .units()
        .map(|unit| derive_unit(facts, unit, version, &mut recommended_item))
        .collect();
    let all_completed = recommended_item.is_none();
    LearningPath {
        units,
        recommended_item,
        all_completed,
    }
}

/// 一个大单元节点；`recommended_item` 尚为空且本单元未完成时，在本单元内产生推荐（LRN-014）。
fn derive_unit(
    facts: &LearningFacts<'_>,
    unit: &UnitMeta,
    version: &str,
    recommended_item: &mut Option<RecommendedItem>,
) -> UnitNode {
    let content = facts.content;
    let lessons: Vec<LessonNode> = unit
        .lessons
        .iter()
        .filter_map(|lesson_id| lesson_node(facts, lesson_id, version))
        .collect();
    let comprehensive_problems: Vec<ProblemListItem> = unit
        .comprehensive_problems
        .iter()
        .filter_map(|problem_id| {
            content.problem(problem_id).map(|record| {
                list_item(problem_id, record, version, facts.problems.get(problem_id))
            })
        })
        .collect();
    let outcome = facts
        .quiz_outcomes
        .get(&unit.quiz_id)
        .copied()
        .unwrap_or_default();
    let quiz = quiz_node(content, &unit.quiz_id, outcome);
    // LRN-013：全部小单元完成 ∧ 至少一道综合练习完成 ∧ 测验通过。
    let completed = lessons.iter().all(|l| l.status == LessonStatus::Completed)
        && comprehensive_problems.iter().any(|p| p.completed)
        && outcome.passed;
    let started = lessons.iter().any(|l| l.status != LessonStatus::NotStarted)
        || comprehensive_problems.iter().any(|p| p.completed);
    let status = if completed {
        UnitStatus::Completed
    } else if started {
        UnitStatus::InProgress
    } else {
        UnitStatus::NotStarted
    };
    if recommended_item.is_none() && !completed {
        *recommended_item = Some(recommend_in_unit(
            &lessons,
            &comprehensive_problems,
            &unit.quiz_id,
        ));
    }
    UnitNode {
        unit_id: unit.unit_id.clone(),
        title: unit.title.clone(),
        summary: unit.summary.clone(),
        status,
        lessons,
        comprehensive_problems,
        quiz,
    }
}

/// 小单元节点；`lesson_id` 不在内容包里时跳过（严格加载下不会发生）。
fn lesson_node(facts: &LearningFacts<'_>, lesson_id: &str, version: &str) -> Option<LessonNode> {
    let content = facts.content;
    let lesson = content.lesson(lesson_id)?;
    let tutorial = content.tutorial(&lesson.tutorial_id);
    let progress = facts.tutorials.get(&lesson.tutorial_id);
    let read = progress.is_some_and(|row| row.read_state);
    let problems = lesson_problems(content, lesson_id, version, facts.problems);
    Some(LessonNode {
        lesson_id: lesson_id.to_string(),
        title: lesson.title.clone(),
        status: lesson_status(read, &problems),
        tutorial: TutorialRef {
            tutorial_id: lesson.tutorial_id.clone(),
            title: tutorial.map(|t| t.meta.title.clone()).unwrap_or_default(),
            reading_minutes: tutorial.map_or(0, |t| t.meta.reading_minutes),
            read,
            last_anchor: progress.and_then(|row| row.last_anchor.clone()),
        },
        problems,
    })
}

fn quiz_node(content: &ContentPack, quiz_id: &str, outcome: QuizOutcome) -> QuizNode {
    let meta = content.quiz(quiz_id);
    QuizNode {
        quiz_id: quiz_id.to_string(),
        title: meta.map_or_else(String::new, |q| q.title.clone()),
        status: if outcome.passed {
            QuizStatus::Passed
        } else {
            QuizStatus::NotPassed
        },
        last_score: outcome.last_score,
        best_score: outcome.best_score,
        total_score: meta.map_or(0, |q| q.total_score),
        passing_score: meta.map_or(0, |q| q.passing_score),
    }
}

/// LRN-014（按单元推进）：本单元第一个未完成小单元 → 第一道未完成综合练习 → 测验。
fn recommend_in_unit(
    lessons: &[LessonNode],
    comprehensive_problems: &[ProblemListItem],
    quiz_id: &str,
) -> RecommendedItem {
    lessons
        .iter()
        .find(|l| l.status != LessonStatus::Completed)
        .map(|l| RecommendedItem::Lesson {
            lesson_id: l.lesson_id.clone(),
        })
        .or_else(|| {
            comprehensive_problems
                .iter()
                .find(|p| !p.completed)
                .map(|p| RecommendedItem::ComprehensiveProblem {
                    problem_id: p.problem_id.clone(),
                })
        })
        .unwrap_or(RecommendedItem::Quiz {
            quiz_id: quiz_id.to_string(),
        })
}

/// LRN-012：教程已读 ∧ 全部 LESSON 练习完成 → `COMPLETED`；任一侧有进展 → `IN_PROGRESS`。
fn lesson_status(read: bool, problems: &[ProblemListItem]) -> LessonStatus {
    if read && problems.iter().all(|p| p.completed) {
        LessonStatus::Completed
    } else if read || problems.iter().any(|p| p.completed) {
        LessonStatus::InProgress
    } else {
        LessonStatus::NotStarted
    }
}

#[derive(Debug, Clone)]
pub struct LearningService {
    storage: Arc<Storage>,
    users: Arc<UserService>,
    content: Arc<ContentPack>,
}

impl LearningService {
    pub fn new(storage: Arc<Storage>, users: Arc<UserService>, content: Arc<ContentPack>) -> Self {
        Self {
            storage,
            users,
            content,
        }
    }

    /// 当前用户的路径树；固定三条进度查询（练习、教程、测验成绩）。
    pub async fn path(&self, ctx: &UserContext) -> Result<LearningPath, OperationError> {
        self.users.check_session(ctx).await?;
        let problems = progress_map(&self.storage, &ctx.user_id).await?;
        let tutorials = tutorial_map(&self.storage, &ctx.user_id).await?;
        let quiz_outcomes =
            quiz_outcome_map(&self.storage, &ctx.user_id, self.content.content_version()).await?;
        Ok(derive_learning_path(&LearningFacts {
            content: &self.content,
            problems: &problems,
            tutorials: &tutorials,
            quiz_outcomes: &quiz_outcomes,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTRO: &str = "intro-c";
    const FIRST: &str = "first-program";
    const SECOND: &str = "compile-and-run";
    const TUT_FIRST: &str = "first-c-program";
    const TUT_SECOND: &str = "compile-run-and-errors";
    const P_FIRST: &str = "hello-clearner";
    const P_SECOND: &str = "two-line-message";
    const COMP: &str = "first-program-summary";
    const QUIZ: &str = "intro-c-quiz";
    const VERSION: &str = "test-version";

    fn content() -> ContentPack {
        crate::content_source::load_content(&crate::content_source::repo_content_dir())
            .expect("仓库内容包应能加载")
    }

    fn done(problem_id: &str, version: &str) -> (String, ProgressRow) {
        (
            problem_id.to_string(),
            ProgressRow {
                user_id: "u1".into(),
                problem_id: problem_id.into(),
                generation: 1,
                revision: 1,
                code_path: String::new(),
                content_version: version.into(),
                updated_at: String::new(),
                completed_at: Some("2026-01-01T00:00:00Z".into()),
                completed_content_version: Some(version.into()),
                last_task_id: None,
            },
        )
    }

    fn read(tutorial_id: &str, lesson_id: &str) -> (String, TutorialProgressRow) {
        (
            tutorial_id.to_string(),
            TutorialProgressRow {
                user_id: "u1".into(),
                tutorial_id: tutorial_id.into(),
                lesson_id: lesson_id.into(),
                read_state: true,
                last_anchor: None,
                last_read_at: String::new(),
            },
        )
    }

    fn derive(
        content: &ContentPack,
        problems: &HashMap<String, ProgressRow>,
        tutorials: &HashMap<String, TutorialProgressRow>,
        quiz_outcomes: &HashMap<String, QuizOutcome>,
    ) -> LearningPath {
        derive_learning_path(&LearningFacts {
            content,
            problems,
            tutorials,
            quiz_outcomes,
        })
    }

    fn unit<'a>(path: &'a LearningPath, unit_id: &str) -> &'a UnitNode {
        path.units
            .iter()
            .find(|u| u.unit_id == unit_id)
            .unwrap_or_else(|| panic!("路径里没有大单元 {unit_id}"))
    }

    fn lesson<'a>(path: &'a LearningPath, lesson_id: &str) -> &'a LessonNode {
        path.units
            .iter()
            .flat_map(|u| u.lessons.iter())
            .find(|l| l.lesson_id == lesson_id)
            .unwrap_or_else(|| panic!("路径里没有小单元 {lesson_id}"))
    }

    /// 除 `intro-c` 外全部完成且测验通过；`intro-c` 由各测试自行布置。
    fn others_done(
        content: &ContentPack,
    ) -> (
        HashMap<String, ProgressRow>,
        HashMap<String, TutorialProgressRow>,
        HashMap<String, QuizOutcome>,
    ) {
        let mut problems = HashMap::new();
        let mut tutorials = HashMap::new();
        let mut quizzes = HashMap::new();
        for u in content.units().filter(|u| u.unit_id != INTRO) {
            for lesson_id in &u.lessons {
                let l = content.lesson(lesson_id).expect("小单元应在内容包里");
                tutorials.extend([read(&l.tutorial_id, lesson_id)]);
                for p in &l.problems {
                    problems.extend([done(p, VERSION)]);
                }
            }
            for p in &u.comprehensive_problems {
                problems.extend([done(p, VERSION)]);
            }
            quizzes.insert(
                u.quiz_id.clone(),
                QuizOutcome {
                    passed: true,
                    last_score: Some(10),
                    best_score: Some(10),
                },
            );
        }
        (problems, tutorials, quizzes)
    }

    #[test]
    fn empty_progress_recommends_first_lesson_and_nothing_started() {
        let content = content();
        let (no_problems, no_tutorials, no_quizzes) =
            (HashMap::new(), HashMap::new(), HashMap::new());
        let path = derive(&content, &no_problems, &no_tutorials, &no_quizzes);
        assert_eq!(path.units.len(), content.unit_ids().len());
        assert_eq!(path.units[0].unit_id, INTRO);
        assert!(!path.all_completed);
        assert_eq!(
            path.recommended_item,
            Some(RecommendedItem::Lesson {
                lesson_id: FIRST.into()
            })
        );
        for u in &path.units {
            assert_eq!(u.status, UnitStatus::NotStarted, "{}", u.unit_id);
            assert_eq!(u.quiz.status, QuizStatus::NotPassed);
            assert_eq!(u.quiz.last_score, None);
            assert_eq!(u.quiz.best_score, None);
            for l in &u.lessons {
                assert_eq!(l.status, LessonStatus::NotStarted, "{}", l.lesson_id);
                assert!(!l.tutorial.read);
                assert_eq!(l.tutorial.last_anchor, None);
                assert!(l.problems.iter().all(|p| !p.completed));
            }
        }
        let intro = unit(&path, INTRO);
        assert_eq!(
            intro
                .lessons
                .iter()
                .map(|l| l.lesson_id.as_str())
                .collect::<Vec<_>>(),
            [FIRST, SECOND]
        );
        assert_eq!(intro.comprehensive_problems[0].problem_id, COMP);
        assert_eq!(intro.quiz.quiz_id, QUIZ);
        let quiz_meta = content.quiz(QUIZ).unwrap();
        assert_eq!(
            (intro.quiz.total_score, intro.quiz.passing_score),
            (quiz_meta.total_score, quiz_meta.passing_score)
        );
        assert_eq!(
            lesson(&path, FIRST).tutorial.title,
            content.tutorial(TUT_FIRST).unwrap().meta.title
        );
        assert_eq!(lesson(&path, FIRST).problems[0].problem_id, P_FIRST);
    }

    #[test]
    fn reading_tutorial_puts_lesson_and_unit_in_progress() {
        let content = content();
        let (no_problems, no_quizzes) = (HashMap::new(), HashMap::new());
        let path = derive(
            &content,
            &no_problems,
            &HashMap::from([read(TUT_FIRST, FIRST)]),
            &no_quizzes,
        );
        assert_eq!(lesson(&path, FIRST).status, LessonStatus::InProgress);
        assert_eq!(lesson(&path, SECOND).status, LessonStatus::NotStarted);
        assert_eq!(unit(&path, INTRO).status, UnitStatus::InProgress);
        assert_eq!(
            unit(&path, "variables-constants").status,
            UnitStatus::NotStarted
        );
        // 教程读了但练习没做：仍推荐本小单元。
        assert_eq!(
            path.recommended_item,
            Some(RecommendedItem::Lesson {
                lesson_id: FIRST.into()
            })
        );
    }

    #[test]
    fn lesson_completes_only_with_tutorial_read_and_all_lesson_problems() {
        let content = content();
        let (no_tutorials, no_quizzes) = (HashMap::new(), HashMap::new());
        let problems = HashMap::from([done(P_FIRST, VERSION)]);
        // 练习全 AC 但教程未读：小单元不完成。
        let path = derive(&content, &problems, &no_tutorials, &no_quizzes);
        assert_eq!(lesson(&path, FIRST).status, LessonStatus::InProgress);
        assert_eq!(
            path.recommended_item,
            Some(RecommendedItem::Lesson {
                lesson_id: FIRST.into()
            })
        );
        // 教程已读 ∧ 练习全 AC：小单元完成，推荐移到同单元下一个小单元。
        let path = derive(
            &content,
            &problems,
            &HashMap::from([read(TUT_FIRST, FIRST)]),
            &no_quizzes,
        );
        assert_eq!(lesson(&path, FIRST).status, LessonStatus::Completed);
        assert_eq!(unit(&path, INTRO).status, UnitStatus::InProgress);
        assert_eq!(
            path.recommended_item,
            Some(RecommendedItem::Lesson {
                lesson_id: SECOND.into()
            })
        );
    }

    #[test]
    fn unit_stays_in_progress_and_recommends_within_itself_until_quiz_passed() {
        let content = content();
        let mut problems = HashMap::from([done(P_FIRST, VERSION), done(P_SECOND, VERSION)]);
        let tutorials = HashMap::from([read(TUT_FIRST, FIRST), read(TUT_SECOND, SECOND)]);
        let no_quizzes = HashMap::new();
        // 小单元全完成 → 推荐本单元综合练习，不跨单元。
        let path = derive(&content, &problems, &tutorials, &no_quizzes);
        assert_eq!(unit(&path, INTRO).status, UnitStatus::InProgress);
        assert_eq!(
            path.recommended_item,
            Some(RecommendedItem::ComprehensiveProblem {
                problem_id: COMP.into()
            })
        );
        // 综合 AC 但测验未通过：大单元仍 IN_PROGRESS，推荐本单元测验，仍不跨单元。
        problems.extend([done(COMP, VERSION)]);
        let path = derive(&content, &problems, &tutorials, &no_quizzes);
        assert_eq!(unit(&path, INTRO).status, UnitStatus::InProgress);
        assert_eq!(
            path.recommended_item,
            Some(RecommendedItem::Quiz {
                quiz_id: QUIZ.into()
            })
        );
        // 测验通过 → 大单元完成，推荐进入下一个大单元的首个小单元。
        let next = content.unit("variables-constants").unwrap().lessons[0].clone();
        let path = derive(
            &content,
            &problems,
            &tutorials,
            &HashMap::from([(
                QUIZ.into(),
                QuizOutcome {
                    passed: true,
                    last_score: Some(8),
                    best_score: Some(9),
                },
            )]),
        );
        assert_eq!(unit(&path, INTRO).status, UnitStatus::Completed);
        assert_eq!(unit(&path, INTRO).quiz.status, QuizStatus::Passed);
        assert_eq!(
            (
                unit(&path, INTRO).quiz.last_score,
                unit(&path, INTRO).quiz.best_score
            ),
            (Some(8), Some(9))
        );
        assert_eq!(
            path.recommended_item,
            Some(RecommendedItem::Lesson { lesson_id: next })
        );
    }

    #[test]
    fn all_completed_clears_recommendation() {
        let content = content();
        let (mut problems, mut tutorials, mut quizzes) = others_done(&content);
        problems.extend([
            done(P_FIRST, VERSION),
            done(P_SECOND, VERSION),
            done(COMP, VERSION),
        ]);
        tutorials.extend([read(TUT_FIRST, FIRST), read(TUT_SECOND, SECOND)]);
        quizzes.insert(
            QUIZ.into(),
            QuizOutcome {
                passed: true,
                last_score: Some(10),
                best_score: Some(10),
            },
        );
        let path = derive(&content, &problems, &tutorials, &quizzes);
        assert!(path.all_completed);
        assert_eq!(path.recommended_item, None);
        assert!(
            path.units.iter().all(|u| u.status == UnitStatus::Completed),
            "{:?}",
            path.units.iter().map(|u| &u.unit_id).collect::<Vec<_>>()
        );
    }

    #[test]
    fn completion_from_older_content_version_counts_and_flags_update() {
        let content = content();
        // 旧版本完成：不撤销完成，只打「内容有更新」；派生仍按完成计。
        let path = derive(
            &content,
            &HashMap::from([done(P_FIRST, "0.0.0-old")]),
            &HashMap::from([read(TUT_FIRST, FIRST)]),
            &HashMap::new(),
        );
        assert!(lesson(&path, FIRST).problems[0].completed);
        assert!(lesson(&path, FIRST).problems[0].content_updated);
        assert_eq!(lesson(&path, FIRST).status, LessonStatus::Completed);
    }
}
