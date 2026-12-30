//! `content-lint` 集成测试：仓库内容包通过 coverage，最小夹具的每一项检查都能被一处变形触发，
//! Schema 反向夹具全部被拒绝，release 数量对阶段 1 内容必然不足（架构 §13.2；ADR-018）。
//!
//! 回归段（⑨）需要 GCC 工具链；没有工具链时相关用例**跳过并打印「跳过不等于通过」**，
//! 与 `judge-cli` matrix 测试的约定一致。

use std::fs;
use std::path::{Path, PathBuf};

use content_lint::{LintError, Options, Profile, Report, Status, release, report, schema};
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

fn schemas_dir() -> PathBuf {
    repo_root().join("schemas")
}

/// 有工具链就返回其目录；没有时打印提醒并返回 `None`（调用方跳过）。
fn toolchain_available() -> Option<PathBuf> {
    match application::toolchain::locate() {
        Ok(dir) => Some(dir),
        Err(err) => {
            eprintln!(
                "跳过不等于通过：未找到 GCC 工具链（{}），回归段用例未执行",
                err.message
            );
            None
        }
    }
}

fn options(content_dir: PathBuf) -> Options {
    Options {
        profile: Profile::Coverage,
        content_dir,
        schemas_dir: schemas_dir(),
        toolchain_dir: None,
        skip_regression: true,
    }
}

/// 把最小夹具复制到临时目录，返回 (句柄, 内容包根)。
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
        serde_json::to_string_pretty(value).expect("序列化") + "\n",
    )
    .expect("写入 JSON");
}

fn run(content_dir: PathBuf) -> Report {
    content_lint::run(&options(content_dir)).expect("校验应得到报告")
}

fn check(results: &Report, id: u8) -> &content_lint::Check {
    report::find(results, id).unwrap_or_else(|| panic!("报告缺少检查项 {id}"))
}

fn assert_failed(results: &Report, id: u8, path: &Path, needle: &str) {
    let check = check(results, id);
    assert_eq!(
        check.status,
        Status::Failed,
        "检查项 {id} 应失败：{:?}",
        check.issues
    );
    assert!(
        check
            .issues
            .iter()
            .any(|issue| issue.path == path && issue.message.contains(needle)),
        "检查项 {id} 应在 {} 报「{needle}」，实际：{:?}",
        path.display(),
        check.issues
    );
}

// ---------------------------------------------------------------- 整体

#[test]
fn repository_content_passes_coverage_when_regression_skipped() {
    let results = run(repo_content_dir());
    assert!(results.passed(), "{results:#?}");
    assert_eq!(results.checks.len(), 9);
    assert_eq!(check(&results, 9).status, Status::Skipped);
    assert_eq!(results.skipped_count(), 1);
    assert_eq!(
        results.regression,
        content_lint::regression::Outcome::default()
    );
    assert_eq!(results.content_version.as_deref(), Some("2026.12.1"));

    let text = report::text(&results);
    assert!(text.contains("SKIP"));
    assert!(text.contains("跳过不等于验证通过"));
    for mark in ["①", "②", "③", "④", "⑤", "⑥", "⑦", "⑧", "⑨"] {
        assert!(text.contains(mark), "文本报告缺少 {mark}");
    }
}

#[test]
fn repository_content_passes_full_regression_with_toolchain() {
    let Some(_) = toolchain_available() else {
        return;
    };
    let results = content_lint::run(&Options {
        skip_regression: false,
        ..options(repo_content_dir())
    })
    .expect("应得到报告");
    assert!(results.passed(), "{results:#?}");
    assert_eq!(check(&results, 9).status, Status::Passed);
    assert_eq!(results.regression.templates, 36);
    assert_eq!(results.regression.solutions, 36);
    assert!(results.regression.examples >= 24, "{results:#?}");
}

#[test]
fn minimal_fixture_passes_everything_with_toolchain() {
    let Some(_) = toolchain_available() else {
        return;
    };
    let results = content_lint::run(&Options {
        skip_regression: false,
        ..options(fixture_dir())
    })
    .expect("应得到报告");
    assert!(results.passed(), "{results:#?}");
    assert_eq!(results.regression.templates, 2);
    assert_eq!(results.regression.solutions, 2);
    assert_eq!(results.regression.examples, 3);
}

// ---------------------------------------------------------------- ① Schema

#[test]
fn check1_rejects_unknown_fields_and_extra_files() {
    let (_temp, root) = copy_fixture();
    let unit_path = root.join("units").join("u1").join("unit.json");
    let mut unit = read_json(&unit_path);
    unit["order"] = Value::from(1);
    write_json(&unit_path, &unit);
    let stray = root.join("units").join("u1").join("notes.txt");
    fs::write(&stray, "多余文件").expect("写入多余文件");

    let results = run(root.clone());
    // jsonschema 的原文是「Additional properties are not allowed ('order' was unexpected)」。
    assert_failed(&results, 1, &unit_path, "'order'");
    assert_failed(&results, 1, &stray, "不应包含此文件");
    // 同一文件的结构问题不再在其它检查项里重复出现。
    assert_eq!(check(&results, 3).status, Status::Passed);
}

// ---------------------------------------------------------------- ② 目录

#[test]
fn check2_flags_invalid_and_orphan_directories() {
    let (_temp, root) = copy_fixture();
    let unit = read_json(&root.join("units").join("u1").join("unit.json"));
    let aux_dir = root.join("units").join("aux");
    fs::create_dir_all(&aux_dir).expect("创建 aux 目录");
    let mut aux = unit.clone();
    aux["unitId"] = Value::String("aux".to_string());
    write_json(&aux_dir.join("unit.json"), &aux);
    let orphan_dir = root.join("units").join("orphan");
    fs::create_dir_all(&orphan_dir).expect("创建 orphan 目录");
    let mut orphan = unit;
    orphan["unitId"] = Value::String("orphan".to_string());
    write_json(&orphan_dir.join("unit.json"), &orphan);

    let results = run(root.clone());
    assert_failed(&results, 2, &aux_dir, "不是合法 ID");
    assert_failed(&results, 2, &orphan_dir, "未被清单引用");
}

// ---------------------------------------------------------------- ③ 关联与最少数量

#[test]
fn check3_fails_when_unit_has_no_comprehensive_problem() {
    let (_temp, root) = copy_fixture();
    let unit_path = root.join("units").join("u1").join("unit.json");
    let mut unit = read_json(&unit_path);
    unit["comprehensiveProblems"] = Value::Array(Vec::new());
    write_json(&unit_path, &unit);

    let results = run(root);
    assert_failed(&results, 3, &unit_path, "没有关联任何综合练习");
}

// ---------------------------------------------------------------- ④ 教程唯一归属

#[test]
fn check4_fails_when_tutorial_is_shared_by_two_lessons() {
    let (_temp, root) = copy_fixture();
    let unit_path = root.join("units").join("u1").join("unit.json");
    let mut unit = read_json(&unit_path);
    unit["lessons"]
        .as_array_mut()
        .expect("lessons 数组")
        .push(Value::String("l2".to_string()));
    write_json(&unit_path, &unit);
    let l2_dir = root.join("lessons").join("l2");
    fs::create_dir_all(&l2_dir).expect("创建 l2 目录");
    let l2_path = l2_dir.join("lesson.json");
    write_json(
        &l2_path,
        &serde_json::json!({
            "lessonId": "l2", "unitId": "u1", "title": "第二课", "tutorialId": "t1", "problems": ["p1"]
        }),
    );

    let results = run(root);
    assert_failed(&results, 4, &l2_path, "被多个小单元引用");
}

// ---------------------------------------------------------------- ⑤ 锚点

#[test]
fn check5_fails_on_heading_without_anchor() {
    let (_temp, root) = copy_fixture();
    let index = root.join("tutorials").join("t1").join("index.md");
    let mut text = fs::read_to_string(&index).expect("读取 index.md");
    text.push_str("\n## 忘了写锚点\n");
    fs::write(&index, text).expect("写入 index.md");

    let results = run(root);
    assert_failed(&results, 5, &index, "缺少合法的 {#id} 锚点");
}

// ---------------------------------------------------------------- ⑥ 样例与用例

#[test]
fn check6_fails_when_statement_sample_differs_from_public_cases() {
    let (_temp, root) = copy_fixture();
    let statement = root.join("problems").join("p1").join("statement.md");
    let text = fs::read_to_string(&statement)
        .expect("读取 statement.md")
        .replace("sample-expected\n3\n", "sample-expected\n4\n");
    fs::write(&statement, text).expect("写入 statement.md");

    let results = run(root);
    assert_failed(&results, 6, &statement, "与 public.json 第 1 条不一致");
}

#[test]
fn check6_fails_on_unpaired_sample_fence_and_hidden_count() {
    let (_temp, root) = copy_fixture();
    let statement = root.join("problems").join("p2").join("statement.md");
    let text = fs::read_to_string(&statement).expect("读取 statement.md");
    // 去掉第二组样例的 expected 围栏开栏行，使其后的内容都落进 input 围栏。
    let broken = text.replacen("```sample-expected\n不及格\n", "", 1);
    fs::write(&statement, broken).expect("写入 statement.md");
    let hidden_path = root
        .join("problems")
        .join("p2")
        .join("tests")
        .join("hidden.json");
    let mut hidden = read_json(&hidden_path);
    hidden.as_array_mut().expect("hidden 数组").truncate(4);
    write_json(&hidden_path, &hidden);

    let results = run(root);
    assert_failed(&results, 6, &statement, "后应紧跟 sample-expected 围栏");
    assert_failed(
        &results,
        6,
        &hidden_path,
        "隐藏用例应为 5–8 个，实际为 4 个",
    );
}

// ---------------------------------------------------------------- ⑦ 测验

#[test]
fn check7_fails_on_quiz_policy() {
    let (_temp, root) = copy_fixture();
    let quiz_path = root.join("quizzes").join("q1").join("quiz.json");
    let mut quiz = read_json(&quiz_path);
    quiz["passingScore"] = Value::from(50);
    quiz["questions"][0]["points"] = Value::from(5);
    quiz["totalScore"] = Value::from(95);
    write_json(&quiz_path, &quiz);

    let results = run(root);
    assert_failed(&results, 7, &quiz_path, "passingScore 应为 60");
    assert_failed(&results, 7, &quiz_path, "题目 q01 分值应为 10 分");
    assert_failed(&results, 7, &quiz_path, "totalScore 应为 100");
}

// ---------------------------------------------------------------- ⑧ 编码

#[test]
fn check8_fails_on_crlf_bom_and_invalid_utf8() {
    let (_temp, root) = copy_fixture();
    let crlf = root.join("problems").join("p1").join("explanation.md");
    fs::write(&crlf, "第一行\r\n第二行\r\n").expect("写入 CRLF 文本");
    let bom = root.join("tutorials").join("t1").join("index.md");
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(&fs::read(&bom).expect("读取 index.md"));
    fs::write(&bom, bytes).expect("写入带 BOM 的 Markdown");
    let raw = root.join("problems").join("p2").join("solution.c");
    fs::write(&raw, [b'i', b'n', b't', 0xFF]).expect("写入非 UTF-8 字节");

    let results = run(root);
    assert_failed(&results, 8, &crlf, "含回车符");
    assert_failed(&results, 8, &bom, "含 UTF-8 BOM");
    assert_failed(&results, 8, &raw, "不是合法的 UTF-8");
}

// ---------------------------------------------------------------- ⑨ 回归

#[test]
fn check9_reports_broken_solution_template_and_missing_examples() {
    let Some(toolchain_dir) = toolchain_available() else {
        return;
    };
    let (_temp, root) = copy_fixture();
    let solution = root.join("problems").join("p1").join("solution.c");
    fs::write(
        &solution,
        "#include <stdio.h>\nint main(void) {\n    int a = 0, b = 0;\n    scanf(\"%d %d\", &a, &b);\n    printf(\"%d\\n\", a - b);\n    return 0;\n}\n",
    )
    .expect("写入错误解答");
    let template = root.join("problems").join("p2").join("template.c");
    fs::write(
        &template,
        "#include <stdio.h>\nint main(void) { int x = ; }\n",
    )
    .expect("写入错误模板");
    let index = root.join("tutorials").join("t1").join("index.md");
    let text = fs::read_to_string(&index)
        .expect("读取 index.md")
        .replace("c runnable", "c");
    fs::write(&index, text).expect("去掉 runnable 标记");

    let results = content_lint::run(&Options {
        toolchain_dir: Some(toolchain_dir),
        skip_regression: false,
        ..options(root)
    })
    .expect("应得到报告");
    assert_failed(&results, 9, &solution, "参考解答必须通过全部用例");
    assert!(
        check(&results, 9)
            .issues
            .iter()
            .any(|issue| issue.path == solution && issue.message.contains("WA"))
    );
    assert_failed(&results, 9, &template, "模板必须能编译");
    assert_failed(&results, 9, &index, "至少一个可运行示例");
}

#[test]
fn check9_with_broken_example_expectation() {
    let Some(toolchain_dir) = toolchain_available() else {
        return;
    };
    let (_temp, root) = copy_fixture();
    let index = root.join("tutorials").join("t1").join("index.md");
    let text = fs::read_to_string(&index).expect("读取 index.md").replacen(
        "```expected\n18\n",
        "```expected\n19\n",
        1,
    );
    fs::write(&index, text).expect("改错 expected");

    let results = content_lint::run(&Options {
        toolchain_dir: Some(toolchain_dir),
        skip_regression: false,
        ..options(root)
    })
    .expect("应得到报告");
    assert_failed(
        &results,
        9,
        &index,
        "行的可运行示例必须得到 expected 围栏的输出",
    );
    assert!(
        check(&results, 9)
            .issues
            .iter()
            .any(|issue| issue.message.contains("WA/用例 1 WA"))
    );
}

// ---------------------------------------------------------------- ⑩ release

#[test]
fn release_profile_passes_on_absolute_counts() {
    let results = content_lint::run(&Options {
        profile: Profile::Release,
        ..options(repo_content_dir())
    })
    .expect("应得到报告");
    assert!(results.passed(), "{results:#?}");
    assert_eq!(results.checks.len(), 10);
    let counts = check(&results, 10);
    assert_eq!(counts.status, Status::Passed);
    assert_eq!(counts.issues, [] as [_; 0]);
    assert!(report::text(&results).contains("release profile"));
}

#[test]
fn release_profile_fails_on_absolute_counts_for_minimal_fixture() {
    let results = content_lint::run(&Options {
        profile: Profile::Release,
        ..options(fixture_dir())
    })
    .expect("应得到报告");
    assert!(!results.passed());
    let counts = check(&results, 10);
    assert_eq!(counts.status, Status::Failed);
    assert_eq!(counts.issues.len(), 5);
    assert!(
        counts
            .issues
            .iter()
            .any(|issue| issue.message.contains("12 个大单元，实际为 1"))
    );
}

#[test]
fn release_counts_match_learning_path_ordering() {
    let pack = content::ContentPack::load(&repo_content_dir()).expect("仓库内容包");
    assert_eq!(
        release::counts(&pack),
        release::Counts {
            units: 12,
            lessons: 24,
            lesson_problems: 24,
            comprehensive_problems: 12,
            quizzes: 12,
        }
    );
    let minimal = content::ContentPack::load(&fixture_dir()).expect("夹具");
    assert_eq!(
        release::counts(&minimal),
        release::Counts {
            units: 1,
            lessons: 1,
            lesson_problems: 1,
            comprehensive_problems: 1,
            quizzes: 1,
        }
    );
}

// ---------------------------------------------------------------- 操作错误

#[test]
fn bad_toolchain_dir_is_an_operational_error() {
    let temp = tempfile::tempdir().expect("临时目录");
    let error = content_lint::run(&Options {
        toolchain_dir: Some(temp.path().join("nope")),
        skip_regression: false,
        ..options(fixture_dir())
    })
    .expect_err("不存在的工具链目录应报错");
    assert!(error.toolchain);
    assert!(error.to_string().starts_with("工具链不可用"));
}

#[test]
fn missing_content_dir_is_an_operational_error() {
    let temp = tempfile::tempdir().expect("临时目录");
    let error =
        content_lint::run(&options(temp.path().join("nope"))).expect_err("不存在的目录应报错");
    assert!(!error.toolchain);
    assert!(error.to_string().contains("manifest.json"));
}

// ---------------------------------------------------------------- Schema 反向

#[test]
fn schemas_reject_every_negative_fixture() {
    let mut schemas = schema::Schemas::load(&schemas_dir()).expect("编译 schemas/");
    let negative = repo_root()
        .join("tests")
        .join("fixtures")
        .join("schema-negative");
    let mut rejected = 0;
    for schema_name in ["manifest", "unit", "lesson", "tutorial", "problem", "quiz"] {
        let dir = negative.join(schema_name);
        for entry in fs::read_dir(&dir).expect("schema 目录") {
            let path = entry.expect("目录项").path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let instance: Value = serde_json::from_slice(&fs::read(&path).expect("读取夹具"))
                .expect("夹具是合法 JSON");
            assert!(
                !schemas.validate(schema_name, &instance, &path).is_empty(),
                "{} 应被 {schema_name}.json 拒绝",
                path.display()
            );
            rejected += 1;
        }
        // `problem` 的子目录名即 $defs 名（hints / caseSet）。
        for def in ["hints", "caseSet"] {
            let def_dir = dir.join(def);
            if !def_dir.is_dir() {
                continue;
            }
            for entry in fs::read_dir(&def_dir).expect("$def 目录") {
                let path = entry.expect("目录项").path();
                let instance: Value = serde_json::from_slice(&fs::read(&path).expect("读取夹具"))
                    .expect("夹具是合法 JSON");
                let issues = schemas
                    .validate_def(schema_name, def, &instance, &path)
                    .expect("$defs 子模式存在");
                assert!(
                    !issues.is_empty(),
                    "{} 应被 {schema_name}.json#$defs.{def} 拒绝",
                    path.display()
                );
                rejected += 1;
            }
        }
    }
    assert!(rejected >= 20, "反向夹具数量异常：{rejected}");
}

#[test]
fn schemas_accept_every_fixture_file() {
    let mut schemas = schema::Schemas::load(&schemas_dir()).expect("编译 schemas/");
    let root = fixture_dir();
    for (name, path) in [
        ("manifest", root.join("manifest.json")),
        ("unit", root.join("units/u1/unit.json")),
        ("lesson", root.join("lessons/l1/lesson.json")),
        ("tutorial", root.join("tutorials/t1/meta.json")),
        ("problem", root.join("problems/p1/problem.json")),
        ("quiz", root.join("quizzes/q1/quiz.json")),
    ] {
        let instance = read_json(&path);
        assert!(
            schemas.validate(name, &instance, &path).is_empty(),
            "{}",
            path.display()
        );
    }
    let hints = read_json(&root.join("problems/p1/hints.json"));
    assert_eq!(
        schemas
            .validate_def(
                "problem",
                "hints",
                &hints,
                &root.join("problems/p1/hints.json")
            )
            .expect("hints $def"),
        [] as [_; 0]
    );
    let cases = read_json(&root.join("problems/p1/tests/hidden.json"));
    assert_eq!(
        schemas
            .validate_def(
                "problem",
                "caseSet",
                &cases,
                &root.join("problems/p1/tests/hidden.json")
            )
            .expect("caseSet $def"),
        [] as [_; 0]
    );
}

#[test]
fn lint_error_display_distinguishes_toolchain() {
    let operational = LintError::operational("目录不存在");
    assert_eq!(operational.to_string(), "目录不存在");
    let toolchain = LintError::toolchain("缺 gcc");
    assert_eq!(toolchain.to_string(), "工具链不可用：缺 gcc");
}
