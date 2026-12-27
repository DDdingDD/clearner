//! 夹具矩阵：`tests/fixtures/<name>/fixture.json` 的 schema、加载、运行与核对（`selftest`）。
//!
//! 每个夹具目录含学生源码（默认 `main.c`）与 `fixture.json`：用例列表 + 期望结论。
//! 期望可以只写 `status`，也可以精确到用例级状态、`limitEventAtMs` 区间、退出码、提示文案、
//! 诊断内容等；此外每个夹具都会做几项**通用检查**（用例数一致、隐藏用例不带 I/O、任务目录已清理、
//! 没有意外的 `SYSTEM_ERROR`）。
//!
//! `{{pidFile}}`：`spawn_children` 这类夹具需要把一个由测试控制的路径喂给学生程序（经 stdin），
//! 判题结束后据此检查文件里列出的进程是否全部消失。

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, bail};
use judge_core::ResourceLimits;
use judge_core::error::OperationErrorCode;
use judge_core::protocol::{
    CaseStatus, DiagnosticSeverity, JudgeMode, JudgeReport, JudgeRequest, OutputChannel,
    PROTOCOL_VERSION, TaskStatus, TestCase,
};
use judge_core::service::JudgeService;
use serde::{Deserialize, Serialize};

// ------------------------------------------------------------------ schema

/// `expectedStdout` 前面重复 `text` × `count` 次（大输出夹具不必把 64 KiB 写进 JSON）。
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Repeat {
    pub text: String,
    pub count: usize,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FixtureCase {
    pub number: u32,
    #[serde(default = "default_true")]
    pub is_public: bool,
    #[serde(default)]
    pub input: String,
    #[serde(default)]
    pub expected_stdout: String,
    #[serde(default)]
    pub expected_repeat: Option<Repeat>,
}

impl FixtureCase {
    /// 期望 stdout：`repeat.text × repeat.count + expectedStdout`。
    pub fn expected(&self) -> String {
        let mut out = String::new();
        if let Some(repeat) = &self.expected_repeat {
            out.extend(std::iter::repeat_n(repeat.text.as_str(), repeat.count));
        }
        out.push_str(&self.expected_stdout);
        out
    }
}

/// 闭区间约束；`min` / `max` 任缺。
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Range {
    pub min: Option<u64>,
    pub max: Option<u64>,
}

impl Range {
    fn check(&self, value: u64, what: &str, problems: &mut Vec<String>) {
        if self.min.is_some_and(|min| value < min) || self.max.is_some_and(|max| value > max) {
            problems.push(format!(
                "{what} = {value}，期望在 [{}, {}] 内",
                self.min.unwrap_or(0),
                self.max.unwrap_or(u64::MAX)
            ));
        }
    }
}

/// 期望结论；全部可选，只有写出的项会被核对。
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Expectation {
    pub status: Option<TaskStatus>,
    pub case_statuses: Vec<CaseStatus>,
    pub failed_case_number: Option<u32>,
    pub limit_event_at_ms: Option<Range>,
    /// 夹具整体墙钟（含清理）。
    pub duration_ms: Option<Range>,
    /// 第一个非 SKIPPED 用例的退出码。
    pub exit_code: Option<i32>,
    pub limit_channel: Option<OutputChannel>,
    pub hint_contains: Option<String>,
    /// 第一个非 SKIPPED 用例的实际 stdout（展示值）。
    pub case_stdout: Option<String>,
    pub diagnostics_min: Option<usize>,
    pub diagnostic_contains: Option<String>,
    /// 含 `diagnosticContains` 的那条诊断的行号。
    pub diagnostic_line: Option<u32>,
    pub compile_exit_code: Option<i32>,
    pub compile_warnings_min: Option<usize>,
    /// 期望在进入判题前返回该操作错误（此时不产生报告）。
    pub operation_error: Option<OperationErrorCode>,
    /// 用例输入含 `{{pidFile}}`；判题后文件里的进程必须全部不存在。
    pub pids_from_stdin: bool,
    pub pids_min: Option<usize>,
    pub stdout_original_bytes_min: Option<u64>,
    pub stderr_original_bytes_min: Option<u64>,
}

/// 一个夹具（`fixture.json`）。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fixture {
    pub name: String,
    pub description: String,
    #[serde(default = "default_mode")]
    pub mode: JudgeMode,
    #[serde(default = "default_source")]
    pub source_file: String,
    /// 非空时**整体替换**默认编译参数（如 `-shared-libgcc`）。
    #[serde(default)]
    pub flags: Vec<String>,
    /// 只写出的字段覆盖默认值（`ResourceLimits` 带 `#[serde(default)]`）。
    #[serde(default)]
    pub limits: Option<ResourceLimits>,
    /// 执行器是否启用 Job 内存上限（TBD-03）。
    #[serde(default)]
    pub memory_limit: bool,
    pub cases: Vec<FixtureCase>,
    pub expect: Expectation,
    /// 同一夹具在关闭内存上限时的期望（夹具本身 `memoryLimit: true` 时才有意义）。
    #[serde(default)]
    pub expect_without_memory_limit: Option<Expectation>,
    #[serde(skip)]
    pub dir: PathBuf,
}

fn default_true() -> bool {
    true
}

fn default_mode() -> JudgeMode {
    JudgeMode::Submit
}

fn default_source() -> String {
    "main.c".to_string()
}

/// 加载目录下全部夹具（按名字排序；没有 `fixture.json` 的目录忽略）。
pub fn load_all(root: &Path) -> anyhow::Result<Vec<Fixture>> {
    let mut fixtures = Vec::new();
    for entry in
        std::fs::read_dir(root).with_context(|| format!("读取夹具目录失败: {}", root.display()))?
    {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let path = entry.path().join("fixture.json");
        if !path.is_file() {
            continue;
        }
        let mut fixture: Fixture = serde_json::from_slice(&std::fs::read(&path)?)
            .with_context(|| format!("解析 {}", path.display()))?;
        if fixture.name != entry.file_name().to_string_lossy() {
            bail!("{}: name ({}) 必须等于目录名", path.display(), fixture.name);
        }
        if !entry.path().join(&fixture.source_file).is_file() {
            bail!("{}: 源文件 {} 不存在", path.display(), fixture.source_file);
        }
        if fixture.cases.is_empty() {
            bail!("{}: 至少要有一个用例", path.display());
        }
        if fixture.expect_without_memory_limit.is_some() && !fixture.memory_limit {
            bail!(
                "{}: expectWithoutMemoryLimit 只在 memoryLimit 为 true 时有意义",
                path.display()
            );
        }
        fixture.dir = entry.path();
        fixtures.push(fixture);
    }
    fixtures.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(fixtures)
}

impl Fixture {
    pub fn source_path(&self) -> PathBuf {
        self.dir.join(&self.source_file)
    }

    /// 构造判题请求；`pid_file` 替换输入里的 `{{pidFile}}`。
    pub fn request(&self, pid_file: Option<&Path>) -> anyhow::Result<JudgeRequest> {
        let source = std::fs::read_to_string(self.source_path())?;
        let pid_text = pid_file.map_or_else(String::new, |p| p.to_string_lossy().into_owned());
        let cases = self
            .cases
            .iter()
            .map(|c| TestCase {
                number: c.number,
                is_public: c.is_public,
                input: c.input.replace("{{pidFile}}", &pid_text),
                expected_stdout: c.expected(),
            })
            .collect();
        Ok(JudgeRequest {
            protocol_version: PROTOCOL_VERSION,
            task_id: self.task_id(),
            user_id: "selftest".to_string(),
            problem_id: self.name.clone(),
            content_version: "fixture".to_string(),
            mode: self.mode,
            source,
            test_cases: cases,
            limits: self.limits.clone().unwrap_or_default(),
        })
    }

    pub fn task_id(&self) -> String {
        format!("selftest-{}", self.name)
    }
}

// ------------------------------------------------------------------ 运行

/// 一次夹具运行的结果（供表格 / JSON 输出）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FixtureRun {
    pub name: String,
    pub description: String,
    /// `默认` 或 `无内存上限`（TBD-03 对照）。
    pub variant: String,
    pub expected: String,
    pub actual: String,
    pub duration_ms: u64,
    pub problems: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<JudgeReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation_error: Option<String>,
}

impl FixtureRun {
    pub fn passed(&self) -> bool {
        self.problems.is_empty()
    }
}

/// 夹具要跑的执行器内存上限设置：默认开启；夹具自己声明 `memoryLimit` 时再补一组关闭上限的
/// 对照（期望取 `expectWithoutMemoryLimit`）；`no_memory_limit` 为 true 时整体只跑关闭的一组。
pub fn memory_variants(fixture: &Fixture, no_memory_limit: bool) -> Vec<bool> {
    if no_memory_limit {
        vec![false]
    } else if fixture.memory_limit {
        vec![true, false]
    } else {
        vec![true]
    }
}

/// 运行一个夹具并核对期望。
///
/// `memory_limit` 是执行器的实际设置；夹具 `memoryLimit` 为 false 时只跑默认变体，
/// 为 true 时矩阵会分别以开/关各跑一次（后者取 `expectWithoutMemoryLimit`）。
pub async fn run_fixture(
    fixture: &Fixture,
    memory_limit: bool,
    service: &JudgeService,
    scratch: &Path,
) -> FixtureRun {
    let variant = if memory_limit {
        "默认"
    } else {
        "无内存上限"
    };
    let expectation = if memory_limit {
        &fixture.expect
    } else {
        fixture
            .expect_without_memory_limit
            .as_ref()
            .unwrap_or(&fixture.expect)
    };
    let expected = describe_expectation(expectation);

    let pid_file = expectation
        .pids_from_stdin
        .then(|| scratch.join(format!("{}.pids", fixture.name)));
    if let Some(path) = &pid_file {
        let _ = std::fs::remove_file(path);
    }

    let request = match fixture.request(pid_file.as_deref()) {
        Ok(request) => request,
        Err(err) => {
            return failed_run(fixture, variant, expected, format!("构造请求失败: {err:#}"));
        }
    };
    let started = Instant::now();
    let outcome = service
        .run(
            &request,
            tokio_util::sync::CancellationToken::new(),
            &judge_core::service::NoopSink,
        )
        .await;
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    let mut problems = Vec::new();
    let mut report = None;
    let mut operation_error = None;
    let actual = match outcome {
        Err(err) => {
            operation_error = Some(err.to_string());
            match expectation.operation_error {
                Some(code) if code == err.code => err.code.to_string(),
                Some(code) => {
                    problems.push(format!("期望操作错误 {code}，实际 {}", err.code));
                    err.code.to_string()
                }
                None => {
                    problems.push(format!("不应返回操作错误，实际: {err}"));
                    err.code.to_string()
                }
            }
        }
        Ok(rep) => {
            let status = rep.status.to_string();
            if let Some(code) = expectation.operation_error {
                problems.push(format!("期望操作错误 {code}，实际得到报告 {status}"));
            } else {
                check_report(
                    expectation,
                    &rep,
                    &request,
                    duration_ms,
                    service,
                    &mut problems,
                );
            }
            report = Some(rep);
            status
        }
    };
    if let Some(path) = &pid_file {
        check_pids(path, expectation, &mut problems);
    }
    FixtureRun {
        name: fixture.name.clone(),
        description: fixture.description.clone(),
        variant: variant.to_string(),
        expected,
        actual,
        duration_ms,
        problems,
        report,
        operation_error,
    }
}

fn failed_run(fixture: &Fixture, variant: &str, expected: String, problem: String) -> FixtureRun {
    FixtureRun {
        name: fixture.name.clone(),
        description: fixture.description.clone(),
        variant: variant.to_string(),
        expected,
        actual: "（未运行）".to_string(),
        duration_ms: 0,
        problems: vec![problem],
        report: None,
        operation_error: None,
    }
}

fn describe_expectation(expectation: &Expectation) -> String {
    if let Some(code) = expectation.operation_error {
        return format!("操作错误 {code}");
    }
    let mut text = expectation
        .status
        .map_or("任意".to_string(), |s| s.to_string());
    if let Some(range) = expectation.limit_event_at_ms {
        let _ = write!(
            text,
            " @{}..{} ms",
            range.min.unwrap_or(0),
            range.max.unwrap_or(u64::MAX)
        );
    }
    text
}

/// 用例级期望（`exitCode` / `caseStdout` / `hintContains` 等）针对的用例：
/// 第一个没通过的（非 PASSED / SKIPPED）；全通过时取第一个执行过的。
fn first_executed(report: &JudgeReport) -> Option<&judge_core::CaseResult> {
    report
        .case_results
        .iter()
        .find(|r| !matches!(r.status, CaseStatus::Passed | CaseStatus::Skipped))
        .or_else(|| {
            report
                .case_results
                .iter()
                .find(|r| r.status != CaseStatus::Skipped)
        })
}

#[allow(clippy::too_many_lines)]
fn check_report(
    expectation: &Expectation,
    report: &JudgeReport,
    request: &JudgeRequest,
    duration_ms: u64,
    service: &JudgeService,
    problems: &mut Vec<String>,
) {
    // ---- 通用检查（每个夹具都做）
    let selected = request.selected_cases().len();
    if report.case_results.len() != selected {
        problems.push(format!(
            "caseResults 数量 {} ≠ 选中的用例数 {selected}",
            report.case_results.len()
        ));
    }
    for case in &report.case_results {
        if !case.is_public
            && (case.input.is_some()
                || case.expected.is_some()
                || case.stdout.is_some()
                || case.stderr.is_some())
        {
            problems.push(format!("隐藏用例 {} 泄露了输入/输出", case.case_number));
        }
    }
    let task_dir = service.temp_root().join(&request.task_id);
    if task_dir.exists() {
        problems.push(format!("任务目录未清理: {}", task_dir.display()));
    }
    if report.status == TaskStatus::SystemError
        && expectation.status != Some(TaskStatus::SystemError)
    {
        problems.push(format!(
            "意外的 SYSTEM_ERROR: {:?} {:?}",
            report.system_error_code, report.system_error_message
        ));
    }
    if report.status != TaskStatus::SystemError && report.system_error_code.is_some() {
        problems.push("非 SYSTEM_ERROR 却带 systemErrorCode".to_string());
    }
    if report.protocol_version != PROTOCOL_VERSION {
        problems.push(format!("protocolVersion = {}", report.protocol_version));
    }

    // ---- 逐项核对期望
    if let Some(status) = expectation.status
        && report.status != status
    {
        problems.push(format!("status = {}，期望 {status}", report.status));
    }
    if !expectation.case_statuses.is_empty() {
        let actual: Vec<CaseStatus> = report.case_results.iter().map(|r| r.status).collect();
        if actual != expectation.case_statuses {
            problems.push(format!(
                "caseStatuses = {actual:?}，期望 {:?}",
                expectation.case_statuses
            ));
        }
    }
    if let Some(number) = expectation.failed_case_number
        && report.failed_case_number != Some(number)
    {
        problems.push(format!(
            "failedCaseNumber = {:?}，期望 {number}",
            report.failed_case_number
        ));
    }
    if let Some(range) = expectation.limit_event_at_ms {
        match report.limit_event_at_ms {
            Some(at) => range.check(at, "limitEventAtMs", problems),
            None => problems.push("期望有 limitEventAtMs，实际没有".to_string()),
        }
    }
    if let Some(range) = expectation.duration_ms {
        range.check(duration_ms, "墙钟 ms", problems);
    }
    if let Some(code) = expectation.compile_exit_code
        && report.compile_exit_code != Some(code)
    {
        problems.push(format!(
            "compileExitCode = {:?}，期望 {code}",
            report.compile_exit_code
        ));
    }
    let diagnostics = &report.compile_diagnostics;
    if let Some(min) = expectation.diagnostics_min
        && diagnostics.len() < min
    {
        problems.push(format!(
            "编译诊断 {} 条，期望至少 {min} 条",
            diagnostics.len()
        ));
    }
    if let Some(text) = &expectation.diagnostic_contains {
        match diagnostics.iter().find(|d| d.message.contains(text)) {
            None => problems.push(format!("没有含 {text:?} 的诊断；实际: {diagnostics:?}")),
            Some(found) => {
                if let Some(line) = expectation.diagnostic_line
                    && found.line != line
                {
                    problems.push(format!(
                        "诊断 {text:?} 在第 {} 行，期望第 {line} 行",
                        found.line
                    ));
                }
            }
        }
    }
    if let Some(min) = expectation.compile_warnings_min {
        let warnings = diagnostics
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Warning)
            .count();
        if warnings < min {
            problems.push(format!("编译警告 {warnings} 条，期望至少 {min} 条"));
        }
    }
    for d in diagnostics {
        if d.file == "main.c" && (!d.message.is_ascii() || d.context.iter().any(|c| !c.is_ascii()))
        {
            problems.push(format!("诊断正文不是英文（TBD-17）: {:?}", d.raw));
        }
    }

    if let Some(case) = first_executed(report) {
        if let Some(code) = expectation.exit_code
            && case.exit_code != Some(code)
        {
            problems.push(format!("exitCode = {:?}，期望 {code}", case.exit_code));
        }
        if let Some(channel) = expectation.limit_channel
            && case.limit_channel != Some(channel)
        {
            problems.push(format!(
                "limitChannel = {:?}，期望 {channel:?}",
                case.limit_channel
            ));
        }
        if let Some(text) = &expectation.hint_contains
            && !case.hint.as_deref().is_some_and(|h| h.contains(text))
        {
            problems.push(format!("hint = {:?}，期望含 {text:?}", case.hint));
        }
        // 展示值保留程序原始换行（文本模式下是 CRLF）；期望值按 LF 书写，比较前归一化
        let actual_stdout = case.stdout.as_deref().map(|s| s.replace("\r\n", "\n"));
        if let Some(stdout) = &expectation.case_stdout
            && actual_stdout.as_deref() != Some(stdout.as_str())
        {
            problems.push(format!(
                "stdout = {:?}，期望 {stdout:?}",
                actual_stdout
                    .as_deref()
                    .map(|s| s.chars().take(80).collect::<String>())
            ));
        }
        if let Some(min) = expectation.stdout_original_bytes_min
            && case.stdout_original_bytes < min
        {
            problems.push(format!(
                "stdout 原始字节 {} < {min}",
                case.stdout_original_bytes
            ));
        }
        if let Some(min) = expectation.stderr_original_bytes_min
            && case.stderr_original_bytes < min
        {
            problems.push(format!(
                "stderr 原始字节 {} < {min}",
                case.stderr_original_bytes
            ));
        }
    } else if expectation.exit_code.is_some()
        || expectation.case_stdout.is_some()
        || expectation.hint_contains.is_some()
    {
        problems.push("期望核对用例级字段，但没有已执行的用例".to_string());
    }
}

fn check_pids(path: &Path, expectation: &Expectation, problems: &mut Vec<String>) {
    let Ok(text) = std::fs::read_to_string(path) else {
        problems.push(format!("PID 文件不存在: {}", path.display()));
        return;
    };
    let pids: Vec<(String, u32)> = text
        .lines()
        .filter_map(|line| {
            let (role, pid) = line.trim().split_once(' ')?;
            Some((role.to_string(), pid.parse().ok()?))
        })
        .collect();
    if let Some(min) = expectation.pids_min
        && pids.len() < min
    {
        problems.push(format!(
            "PID 文件只有 {} 项，期望至少 {min} 项: {text:?}",
            pids.len()
        ));
    }
    for (role, pid) in &pids {
        if process_alive(*pid) {
            problems.push(format!("{role} (pid {pid}) 在判题结束后仍然存活"));
        }
    }
}

/// 进程是否仍在运行（PID 已释放或进程已退出都算「不存在」）。
#[cfg(windows)]
fn process_alive(pid: u32) -> bool {
    judge_windows::process::is_alive(pid)
}

#[cfg(not(windows))]
fn process_alive(_pid: u32) -> bool {
    false
}

// ------------------------------------------------------------------ 输出

/// 文本表格（夹具 / 变体 / 期望 / 实际 / 耗时 / 结论），失败项的明细列在表格之后。
pub fn format_table(runs: &[FixtureRun]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:<26} {:<12} {:<26} {:<26} {:>8}  结论",
        "夹具", "变体", "期望", "实际", "耗时ms"
    );
    out.push_str(&"-".repeat(110));
    out.push('\n');
    for run in runs {
        let _ = writeln!(
            out,
            "{:<26} {:<12} {:<26} {:<26} {:>8}  {}",
            run.name,
            run.variant,
            run.expected,
            run.actual,
            run.duration_ms,
            if run.passed() { "通过" } else { "不符" }
        );
    }
    let failed: Vec<&FixtureRun> = runs.iter().filter(|r| !r.passed()).collect();
    if !failed.is_empty() {
        out.push('\n');
        for run in &failed {
            let _ = writeln!(out, "{}（{}）:", run.name, run.variant);
            for problem in &run.problems {
                let _ = writeln!(out, "  - {problem}");
            }
        }
    }
    let _ = writeln!(
        out,
        "\n共 {} 项，通过 {}，不符 {}",
        runs.len(),
        runs.len() - failed.len(),
        failed.len()
    );
    out
}
