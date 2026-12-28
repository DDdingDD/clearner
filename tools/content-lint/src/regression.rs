//! ⑨ 编译运行回归（SRS E11；架构 §13.2 第 1、9 条）：参考解答全部 AC、模板可编译、
//! 教程里标记为 `c runnable` 的示例编译运行并核对输出。需要 GCC 工具链。
//!
//! 判题走与桌面端完全相同的 `JudgeService`（工具链定位、资源限制、用例映射都复用 `application`），
//! 这里只决定「什么算通过」：解答 = `AC`；模板与无 `expected` 的示例 = 除 `CE` / `COMPILE_TIMEOUT`
//! / `SYSTEM_ERROR` 外的任何状态（允许 WA / RE / TLE，模板本来就是给学生改的）。

use std::path::{Path, PathBuf};

use content::{ContentKind, ContentPack, Issue, IssueKind, runnable_examples};
use judge_core::PROTOCOL_VERSION;
use judge_core::protocol::{JudgeMode, JudgeReport, JudgeRequest, TaskStatus, TestCase};
use judge_core::service::NoopSink;
use tokio_util::sync::CancellationToken;

use crate::LintError;

/// 回归段实际跑过的文件数；报告用它证明「跳过不等于通过」。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub templates: u32,
    pub solutions: u32,
    pub examples: u32,
}

pub fn run(
    pack: &ContentPack,
    toolchain_dir: Option<&Path>,
) -> Result<(Vec<Issue>, Outcome), LintError> {
    let toolchain_dir = locate(toolchain_dir)?;
    let scratch = tempfile::tempdir()
        .map_err(|e| LintError::operational(format!("无法创建临时目录：{e}")))?;
    let service = application::toolchain::build_service(&toolchain_dir, scratch.path());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| LintError::operational(format!("无法创建 tokio 运行时：{e}")))?;

    let mut issues = Vec::new();
    let mut outcome = Outcome::default();
    judge_problems(pack, &runtime, &service, &mut issues, &mut outcome)?;
    judge_tutorials(pack, &runtime, &service, &mut issues, &mut outcome)?;
    Ok((issues, outcome))
}

/// 每道题：模板必须能编译；参考解答必须全部 AC。
fn judge_problems(
    pack: &ContentPack,
    runtime: &tokio::runtime::Runtime,
    service: &judge_core::service::JudgeService,
    issues: &mut Vec<Issue>,
    outcome: &mut Outcome,
) -> Result<(), LintError> {
    for (index, problem_id) in pack.ordered_problem_ids().iter().enumerate() {
        let Some(problem) = pack.problem(problem_id) else {
            continue;
        };
        let dir = pack.dir_of(ContentKind::Problem, problem_id);
        let cases = application::content_source::test_cases(problem);

        let template_path = dir.join("template.c");
        let template_request = request(
            &format!("lint-template-{index}"),
            problem_id,
            pack.content_version(),
            problem.template.clone(),
            cases.clone(),
            JudgeMode::Run,
        );
        let report = judge(runtime, service, &template_request, &template_path)?;
        outcome.templates += 1;
        check_compiles(&report, &template_path, "模板必须能编译", issues);

        let solution_path = dir.join("solution.c");
        match pack.problem_solution(problem_id) {
            Err(err) => issues.push(Issue::new(
                IssueKind::Regression,
                &solution_path,
                format!("参考解答无法读取：{err}"),
            )),
            Ok(source) => {
                let solution_request = request(
                    &format!("lint-solution-{index}"),
                    problem_id,
                    pack.content_version(),
                    source,
                    cases,
                    JudgeMode::Submit,
                );
                let report = judge(runtime, service, &solution_request, &solution_path)?;
                outcome.solutions += 1;
                if report.status != TaskStatus::Ac {
                    issues.push(Issue::new(
                        IssueKind::Regression,
                        &solution_path,
                        format!(
                            "参考解答必须通过全部用例，实际 {}/{}",
                            report.status.as_str(),
                            detail(&report)
                        ),
                    ));
                }
            }
        }
    }
    Ok(())
}

/// 每篇教程：至少一个 `c runnable` 示例；有 `expected` 的示例必须原样输出，没有的只要求能编译。
fn judge_tutorials(
    pack: &ContentPack,
    runtime: &tokio::runtime::Runtime,
    service: &judge_core::service::JudgeService,
    issues: &mut Vec<Issue>,
    outcome: &mut Outcome,
) -> Result<(), LintError> {
    for (t_index, tutorial) in pack.tutorials().enumerate() {
        let tutorial_id = &tutorial.meta.tutorial_id;
        let index_path = pack
            .dir_of(ContentKind::Tutorial, tutorial_id)
            .join(content::TUTORIAL_INDEX_FILE);
        let markdown = match pack.tutorial_markdown(tutorial_id) {
            Err(err) => {
                issues.push(Issue::new(
                    IssueKind::Regression,
                    &index_path,
                    format!("教程正文无法读取：{err}"),
                ));
                continue;
            }
            Ok(markdown) => markdown,
        };
        let examples = runnable_examples(&markdown);
        if examples.is_empty() {
            issues.push(Issue::new(
                IssueKind::Regression,
                &index_path,
                "教程没有标记为 `c runnable` 的示例（SRS E11：每篇教程至少一个可运行示例）",
            ));
        }
        for (e_index, example) in examples.iter().enumerate() {
            let input = match &example.input {
                Some(text) if !text.is_empty() && !text.ends_with('\n') => format!("{text}\n"),
                other => other.clone().unwrap_or_default(),
            };
            let expected = example.expected.clone();
            let cases = vec![TestCase {
                number: 1,
                is_public: true,
                input,
                expected_stdout: expected.clone().unwrap_or_default(),
            }];
            let example_request = request(
                &format!("lint-example-{t_index}-{e_index}"),
                tutorial_id,
                pack.content_version(),
                example.code.clone(),
                cases,
                JudgeMode::Submit,
            );
            let report = judge(runtime, service, &example_request, &index_path)?;
            outcome.examples += 1;
            let at = format!("第 {} 行的可运行示例", example.line);
            match expected {
                Some(_) if report.status != TaskStatus::Ac => issues.push(Issue::new(
                    IssueKind::Regression,
                    &index_path,
                    format!(
                        "{at}必须得到 expected 围栏的输出，实际 {}/{}",
                        report.status.as_str(),
                        detail(&report)
                    ),
                )),
                None => check_compiles(&report, &index_path, &at, issues),
                Some(_) => {}
            }
        }
    }
    Ok(())
}

fn locate(dir: Option<&Path>) -> Result<PathBuf, LintError> {
    match dir {
        Some(dir) => {
            let dir = crate::absolute(dir)?;
            if application::toolchain::looks_like_toolchain(&dir) {
                Ok(dir)
            } else {
                Err(LintError::toolchain(format!(
                    "指定的目录不是 ucrt64 工具链（缺 bin/gcc.exe）：{}",
                    dir.display()
                )))
            }
        }
        None => application::toolchain::locate().map_err(|err| LintError::toolchain(err.message)),
    }
}

fn request(
    task_id: &str,
    problem_id: &str,
    content_version: &str,
    source: String,
    test_cases: Vec<TestCase>,
    mode: JudgeMode,
) -> JudgeRequest {
    JudgeRequest {
        protocol_version: PROTOCOL_VERSION,
        task_id: task_id.to_string(),
        user_id: "content-lint".to_string(),
        problem_id: problem_id.to_string(),
        content_version: content_version.to_string(),
        mode,
        source,
        test_cases,
        limits: application::judge::limits(),
    }
}

fn judge(
    runtime: &tokio::runtime::Runtime,
    service: &judge_core::service::JudgeService,
    request: &JudgeRequest,
    path: &Path,
) -> Result<JudgeReport, LintError> {
    runtime
        .block_on(service.run(request, CancellationToken::new(), &NoopSink))
        .map_err(|err| {
            LintError::operational(format!(
                "{}：判题未能启动（{:?}）{}",
                path.display(),
                err.code,
                err.message
            ))
        })
}

fn check_compiles(report: &JudgeReport, path: &Path, what: &str, issues: &mut Vec<Issue>) {
    if matches!(
        report.status,
        TaskStatus::Ce | TaskStatus::CompileTimeout | TaskStatus::SystemError
    ) {
        issues.push(Issue::new(
            IssueKind::Regression,
            path,
            format!("{what}，实际 {}/{}", report.status.as_str(), detail(report)),
        ));
    }
}

/// 报告里最能定位问题的一句话：用例号、退出码、系统错误码或首条编译诊断。
fn detail(report: &JudgeReport) -> String {
    if let Some(code) = report.system_error_code {
        return format!(
            "{code}：{}",
            report.system_error_message.as_deref().unwrap_or("")
        );
    }
    if report.status == TaskStatus::Ce || report.status == TaskStatus::CompileTimeout {
        return report.compile_diagnostics.first().map_or_else(
            || format!("编译退出码 {:?}", report.compile_exit_code),
            |d| format!("{}:{}:{}: {}", d.file, d.line, d.column, d.message),
        );
    }
    let failed = report
        .case_results
        .iter()
        .find(|case| case.status.is_failure());
    match failed {
        Some(case) => format!(
            "用例 {} {}{}",
            case.case_number,
            case.status.as_str(),
            case.limit_event_at_ms
                .map(|ms| format!("（限制事件 @ {ms} ms）"))
                .unwrap_or_default()
        ),
        None => format!("状态 {}", report.status.as_str()),
    }
}
