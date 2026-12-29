//! `ContentPack` 集成测试：真实内容包与最小夹具的加载、按需读盘，以及各类问题的归类
//! （架构 §13.2 运行期子集）。
//!
//! 「非法内容包」不单独入库：每个用例把 `tests/fixtures/content/valid-minimal` 复制到临时目录后
//! 只改一处，期望因此与变形方式放在一起，不会出现夹具与断言各说各话。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use content::{ContentError, ContentKind, ContentPack, IssueKind};
use serde_json::Value;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn repo_content_dir() -> PathBuf {
    repo_root().join("content")
}

fn fixture_dir() -> PathBuf {
    repo_root()
        .join("tests")
        .join("fixtures")
        .join("content")
        .join("valid-minimal")
}

/// 把最小夹具复制到临时目录，返回 (临时目录句柄, 内容包根)。
fn copy_fixture() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().expect("创建临时目录");
    let root = temp.path().join("content");
    copy_tree(&fixture_dir(), &root);
    (temp, root)
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("创建目录");
    for entry in fs::read_dir(from).expect("读取目录") {
        let entry = entry.expect("目录项");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("文件类型").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).expect("复制文件");
        }
    }
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).expect("读取 JSON")).expect("解析 JSON")
}

fn write_json(path: &Path, value: &Value) {
    fs::write(
        path,
        serde_json::to_string_pretty(value).expect("序列化 JSON") + "\n",
    )
    .expect("写入 JSON");
}

fn load_report(root: &Path) -> (ContentPack, Vec<content::Issue>) {
    ContentPack::load_with_report(root).expect("宽松加载只对清单缺失返回 Err")
}

fn kinds(issues: &[content::Issue]) -> BTreeSet<IssueKind> {
    issues.iter().map(|issue| issue.kind).collect()
}

fn messages(issues: &[content::Issue], kind: IssueKind) -> Vec<String> {
    issues
        .iter()
        .filter(|issue| issue.kind == kind)
        .map(|issue| issue.message.clone())
        .collect()
}

// ---------------------------------------------------------------- 真实内容包

const EXPECTED_UNITS: [&str; 12] = [
    "intro-c",
    "variables-constants",
    "formatted-io",
    "operators-expressions",
    "branch-control",
    "loops",
    "one-dimensional-arrays",
    "functions",
    "c-strings",
    "pointers-intro",
    "structures-intro",
    "debugging-intro",
];
const EXPECTED_PROBLEMS: [&str; 36] = [
    "hello-clearner",
    "two-line-message",
    "first-program-summary",
    "hello-again",
    "ticket-price",
    "student-profile",
    "format-three-values",
    "sum-two-numbers",
    "rectangle-report",
    "box-packing",
    "average-score",
    "arithmetic-expression",
    "pass-or-fail",
    "mini-calculator",
    "bmi-report",
    "sum-until-zero",
    "sum-even-to-n",
    "number-digit-stats",
    "array-sum",
    "array-min-max",
    "array-score-summary",
    "max-of-three-function",
    "rectangle-functions",
    "prime-count-with-function",
    "string-length-manual",
    "string-compare",
    "string-palindrome",
    "pointer-read-write",
    "swap-two-numbers",
    "sort-two-with-swap",
    "student-struct-output",
    "struct-array-total",
    "struct-top-student",
    "debug-format-and-output",
    "debug-loop-and-array",
    "debug-score-statistics",
];

#[test]
fn loads_repository_content_pack() {
    let pack = ContentPack::load(&repo_content_dir()).expect("仓库内容包必须能严格加载");

    assert_eq!(pack.unit_ids(), EXPECTED_UNITS);
    assert_eq!(pack.lessons().count(), EXPECTED_UNITS.len() * 2);
    assert_eq!(pack.tutorials().count(), EXPECTED_UNITS.len() * 2);
    assert_eq!(pack.problems().count(), EXPECTED_PROBLEMS.len());
    assert_eq!(pack.quizzes().count(), EXPECTED_UNITS.len());
    assert_eq!(pack.content_version(), "2026.12.1");

    // 学习路径顺序：大单元 → 两个小单元练习 → 大单元综合练习。
    assert_eq!(pack.ordered_problem_ids(), EXPECTED_PROBLEMS);
    for unit in pack.units() {
        assert_eq!(unit.lessons.len(), 2, "{} 应恰好有两课", unit.unit_id);
        assert_eq!(
            unit.comprehensive_problems.len(),
            1,
            "{} 应恰好有一道综合练习",
            unit.unit_id
        );
        for lesson_id in &unit.lessons {
            let lesson = pack.lesson(lesson_id).expect("小单元存在");
            assert_eq!(lesson.unit_id, unit.unit_id);
            assert_eq!(lesson.problems.len(), 1, "{lesson_id} 应恰好有一题");
        }
        let quiz = pack.quiz(&unit.quiz_id).expect("单元测验存在");
        assert_eq!(quiz.questions.len(), 10);
        assert_eq!(quiz.unit_id, unit.unit_id);
    }

    for tutorial in pack.tutorials() {
        let markdown = pack
            .tutorial_markdown(&tutorial.meta.tutorial_id)
            .expect("教程正文可读");
        assert!(!markdown.is_empty());
        assert!(!tutorial.anchors.is_empty(), "每篇教程都应有锚点");
    }
    for problem in pack.problems() {
        let id = &problem.meta.problem_id;
        assert!(!pack.problem_statement(id).expect("题面").is_empty());
        assert!(!pack.problem_solution(id).expect("解答").is_empty());
        assert!(!pack.problem_explanation(id).expect("解析").is_empty());
        assert!(!problem.hidden_cases.is_empty());
    }
}

#[test]
fn loads_minimal_fixture() {
    let pack = ContentPack::load(&fixture_dir()).expect("夹具必须能严格加载");
    assert_eq!(pack.unit_ids(), ["u1"]);
    assert_eq!(pack.ordered_problem_ids(), ["p1", "p2"]);
    let tutorial = pack.tutorial("t1").expect("教程");
    assert_eq!(
        tutorial.anchors,
        ["variables", "read-two", "no-expected", "plain"]
    );
    assert_eq!(
        pack.dir_of(ContentKind::Problem, "p1"),
        fixture_dir().join("problems").join("p1")
    );
}

// ---------------------------------------------------------------- 问题归类

#[test]
fn invalid_ids_are_reported_as_id_issues() {
    for bad in ["L_1", "aux", "入门"] {
        let (_temp, root) = copy_fixture();
        let path = root.join("units").join("u1").join("unit.json");
        let mut unit = read_json(&path);
        unit["lessons"]
            .as_array_mut()
            .expect("lessons 数组")
            .push(Value::String(bad.to_string()));
        write_json(&path, &unit);

        let (_pack, issues) = load_report(&root);
        let id_messages = messages(&issues, IssueKind::Id);
        assert!(
            id_messages
                .iter()
                .any(|m| m.contains("不符合语法") && m.contains(bad)),
            "{bad} 应报 ID 语法问题，实际：{id_messages:?}"
        );
        // 关联断裂也同时可见：content-lint 把它们归到不同检查项。
        assert!(kinds(&issues).contains(&IssueKind::Link));
    }
}

#[test]
fn overlong_id_is_reported() {
    let (_temp, root) = copy_fixture();
    let path = root.join("units").join("u1").join("unit.json");
    let mut unit = read_json(&path);
    unit["lessons"]
        .as_array_mut()
        .expect("lessons 数组")
        .push(Value::String("a".repeat(65)));
    write_json(&path, &unit);

    let (_pack, issues) = load_report(&root);
    assert!(
        messages(&issues, IssueKind::Id)
            .iter()
            .any(|m| m.contains("不符合语法"))
    );
}

#[test]
fn directory_name_mismatch_is_an_id_issue() {
    let (_temp, root) = copy_fixture();
    let path = root.join("lessons").join("l1").join("lesson.json");
    let mut lesson = read_json(&path);
    lesson["lessonId"] = Value::String("other".to_string());
    write_json(&path, &lesson);

    let (_pack, issues) = load_report(&root);
    assert!(
        messages(&issues, IssueKind::Id)
            .iter()
            .any(|m| m.contains("与目录名一致"))
    );
}

#[test]
fn missing_file_is_a_link_issue_and_strict_load_fails() {
    let (_temp, root) = copy_fixture();
    let index = root.join("tutorials").join("t1").join("index.md");
    fs::remove_file(&index).expect("删除 index.md");

    let (_pack, issues) = load_report(&root);
    let missing = issues
        .iter()
        .find(|issue| issue.kind == IssueKind::Link && issue.path == index)
        .expect("缺少文件应归关联问题并指向该文件");
    assert_eq!(missing.message, "缺少文件");

    match ContentPack::load(&root) {
        Err(ContentError::Corrupt { path, reason }) => {
            assert_eq!(path, index);
            assert!(reason.contains("缺少文件"), "{reason}");
        }
        other => panic!("严格加载应返回 Corrupt，实际 {other:?}"),
    }
}

#[test]
fn invalid_utf8_text_is_an_encoding_issue() {
    let (_temp, root) = copy_fixture();
    let explanation = root.join("problems").join("p1").join("explanation.md");
    fs::write(&explanation, [0xFF, 0xFE, b'x']).expect("写入非 UTF-8 字节");

    let (_pack, issues) = load_report(&root);
    let encoding = messages(&issues, IssueKind::Encoding);
    assert!(
        encoding.iter().any(|m| m.contains("UTF-8")),
        "实际：{encoding:?}"
    );
    assert!(matches!(
        ContentPack::load(&root),
        Err(ContentError::Corrupt { .. })
    ));
}

#[test]
fn json_with_bom_is_corrupt() {
    let (_temp, root) = copy_fixture();
    let path = root.join("units").join("u1").join("unit.json");
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(&fs::read(&path).expect("读取 unit.json"));
    fs::write(&path, bytes).expect("写入带 BOM 的 JSON");

    let (_pack, issues) = load_report(&root);
    assert!(
        messages(&issues, IssueKind::Schema)
            .iter()
            .any(|m| m.contains("BOM"))
    );
    assert!(matches!(
        ContentPack::load(&root),
        Err(ContentError::Corrupt { .. })
    ));
}

#[test]
fn bom_in_markdown_is_tolerated_at_runtime() {
    // 运行期剥 BOM（read_text），拒绝 BOM 是 content-lint ⑧ 的职责。
    let (_temp, root) = copy_fixture();
    let path = root.join("tutorials").join("t1").join("index.md");
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(&fs::read(&path).expect("读取 index.md"));
    fs::write(&path, bytes).expect("写入带 BOM 的 Markdown");
    ContentPack::load(&root).expect("运行期应容忍 Markdown BOM");
}

#[test]
fn broken_links_are_link_issues() {
    let (_temp, root) = copy_fixture();
    let path = root.join("lessons").join("l1").join("lesson.json");
    let mut lesson = read_json(&path);
    lesson["problems"] = Value::Array(Vec::new());
    write_json(&path, &lesson);

    let (_pack, issues) = load_report(&root);
    let links = messages(&issues, IssueKind::Link);
    assert!(links.iter().any(|m| m.contains("没有关联任何练习")));
    // p1 未被登记，加载器看不见它；磁盘上的孤儿目录由 content-lint ② 的 check_directories 报告。
    assert!(!links.iter().any(|m| m.contains("未被任何清单引用")));
}

#[test]
fn wrong_problem_type_is_a_link_issue() {
    let (_temp, root) = copy_fixture();
    let path = root.join("problems").join("p1").join("problem.json");
    let mut problem = read_json(&path);
    problem["problemType"] = Value::String("UNIT_COMPREHENSIVE".to_string());
    write_json(&path, &problem);

    let (_pack, issues) = load_report(&root);
    assert!(
        messages(&issues, IssueKind::Link)
            .iter()
            .any(|m| m.contains("problemType"))
    );
}

#[test]
fn anchor_problems_are_all_reported() {
    let (_temp, root) = copy_fixture();
    let path = root.join("tutorials").join("t1").join("index.md");
    fs::write(
        &path,
        "# 一级 {#top}\n\n## 没有锚点\n\n## 重复 {#dup}\n\n## 再来 {#dup}\n\n```c\n# 不是标题\n```\n",
    )
    .expect("写入 index.md");

    let (_pack, issues) = load_report(&root);
    let anchors = messages(&issues, IssueKind::Anchor);
    // 一级标题、缺锚点、第二次出现的 dup 各一条；围栏里的 `#` 不算标题。
    assert_eq!(anchors.len(), 3, "实际：{anchors:?}");
    assert!(anchors.iter().any(|m| m.contains("一级标题")));
    assert!(anchors.iter().any(|m| m.contains("缺少合法")));
    assert!(anchors.iter().any(|m| m.contains("dup 重复")));
}

#[test]
fn several_kinds_are_reported_at_once() {
    let (_temp, root) = copy_fixture();
    let unit_path = root.join("units").join("u1").join("unit.json");
    let mut unit = read_json(&unit_path);
    unit["lessons"]
        .as_array_mut()
        .expect("lessons 数组")
        .push(Value::String("aux".to_string()));
    write_json(&unit_path, &unit);
    fs::remove_file(root.join("tutorials").join("t1").join("index.md")).expect("删除 index.md");
    fs::write(
        root.join("problems").join("p1").join("explanation.md"),
        [0xC3, 0x28],
    )
    .expect("写入非 UTF-8 字节");

    let (_pack, issues) = load_report(&root);
    let found = kinds(&issues);
    for kind in [IssueKind::Id, IssueKind::Link, IssueKind::Encoding] {
        assert!(found.contains(&kind), "缺少 {kind:?}，实际 {found:?}");
    }
}

// ---------------------------------------------------------------- 双解析器夹具（markdown-headings/）
//
// 前端 `remarkExplicitAnchors` 与 Rust `parse_headings` 是两套独立实现，靠
// `tests/fixtures/markdown-headings/` 保持同一锚点集合：Rust 这边读 `expected.json` 与
// 24 篇真实教程的快照 `repo-anchors.json`；vitest 读同一份文件比对 remark 的输出。
// 内容改动让快照过期时，用 `CLEARNER_UPDATE_SNAPSHOTS=1` 重跑本文件重新生成，
// 然后不带环境变量再跑一次确认。

fn headings_fixture_dir() -> PathBuf {
    repo_root()
        .join("tests")
        .join("fixtures")
        .join("markdown-headings")
}

fn headings_tuple(heading: content::Heading) -> (u8, String, Option<String>) {
    (heading.level, heading.text, heading.anchor)
}

/// `expected.json` 的条目：`text` 是去掉 `{#id}` 的原始 Markdown 文字（不解析行内标记）。
#[derive(serde::Deserialize)]
struct ExpectedHeading {
    level: u8,
    text: String,
    anchor: Option<String>,
}

#[test]
fn parse_headings_matches_the_shared_fixture() {
    let dir = headings_fixture_dir();
    let markdown = fs::read_to_string(dir.join("anchors.md")).expect("读取 anchors.md");
    let expected: Vec<(u8, String, Option<String>)> =
        serde_json::from_slice::<Vec<ExpectedHeading>>(
            &fs::read(dir.join("expected.json")).expect("读取 expected.json"),
        )
        .expect("解析 expected.json（[{level, text, anchor}]）")
        .into_iter()
        .map(|h| (h.level, h.text, h.anchor))
        .collect();
    let actual: Vec<_> = content::parse_headings(&markdown)
        .into_iter()
        .map(headings_tuple)
        .collect();
    assert_eq!(
        actual, expected,
        "anchors.md 的解析结果与 expected.json 不一致"
    );
}

#[test]
fn repository_tutorial_anchors_match_the_snapshot() {
    let pack = ContentPack::load(&repo_content_dir()).expect("仓库内容包应能加载");
    let mut actual: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for tutorial in pack.tutorials() {
        actual.insert(tutorial.meta.tutorial_id.clone(), tutorial.anchors.clone());
    }
    let snapshot = headings_fixture_dir().join("repo-anchors.json");
    if std::env::var_os("CLEARNER_UPDATE_SNAPSHOTS").is_some() {
        write_json(
            &snapshot,
            &serde_json::to_value(&actual).expect("序列化快照"),
        );
    }
    let expected: BTreeMap<String, Vec<String>> =
        serde_json::from_slice(&fs::read(&snapshot).expect("读取 repo-anchors.json"))
            .expect("解析 repo-anchors.json；内容改动后用 CLEARNER_UPDATE_SNAPSHOTS=1 重新生成");
    assert_eq!(
        actual, expected,
        "教程锚点与快照不一致；内容改动后用 CLEARNER_UPDATE_SNAPSHOTS=1 重新生成"
    );
    assert_eq!(actual.len(), 24, "首版 24 篇教程都在快照里");
}

// ---------------------------------------------------------------- NotFound

#[test]
fn missing_root_is_not_found() {
    let temp = tempfile::tempdir().expect("临时目录");
    let missing = temp.path().join("nope");
    assert!(matches!(
        ContentPack::load(&missing),
        Err(ContentError::NotFound { .. })
    ));
    assert!(matches!(
        ContentPack::load_with_report(&missing),
        Err(ContentError::NotFound { .. })
    ));
}

#[test]
fn unknown_tutorial_markdown_is_not_found() {
    let pack = ContentPack::load(&fixture_dir()).expect("夹具加载");
    assert!(matches!(
        pack.tutorial_markdown("nope"),
        Err(ContentError::NotFound { .. })
    ));
    assert!(matches!(
        pack.problem_statement("nope"),
        Err(ContentError::NotFound { .. })
    ));
    let error = pack.tutorial_markdown("nope").expect_err("应 NotFound");
    assert_eq!(
        error.to_operation().code,
        judge_core::OperationErrorCode::ContentNotFound
    );
}
