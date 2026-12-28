//! `content-lint`：内容包校验工具（架构 §13.2；SRS 14.2 / NFR-MNT-007）。
//!
//! 两个 profile：`coverage`（每次构建、CI、开发期改动）与 `release`（发布前：coverage + 绝对数量）。
//! 检查项编号沿用架构 §13.2 的九条：
//!
//! | 项 | 内容 | 来源 |
//! |---|---|---|
//! | ① | 全部 JSON 文件符合 `schemas/`，且目录里没有多余文件 | 本 crate [`schema`] |
//! | ② | ID 语法、唯一、与目录名一致；磁盘上的资源目录都被清单引用 | `content` 加载器 + [`coverage`] |
//! | ③ | 关联 ID 存在且类型正确；每小单元有教程与练习，每大单元有综合练习与测验 | `content::validate` |
//! | ④ | 教程唯一归属 | `content::validate` |
//! | ⑤ | 标题锚点显式且教程内唯一 | `content` 加载器 |
//! | ⑥ | 公开 1–2、隐藏 5–8、编号连续；`statement.md` 样例围栏与 `public.json` 一致 | `content::validate` + [`coverage`] |
//! | ⑦ | 测验题型 / 选项 / 答案 / 分值自洽，10 题 × 10 分、100 分满分、60 分及格（QUIZ-005） | `content::validate` + [`coverage`] |
//! | ⑧ | 所有内容文件 UTF-8 无 BOM + LF | 本 crate [`coverage`] |
//! | ⑨ | 参考解答全 AC、模板可编译、教程 `c runnable` 示例编译运行（SRS E11） | 本 crate [`regression`]，需 GCC 工具链 |
//! | ⑩ | `release` 专属：12 / 24 / 24 / 12 / 12 的绝对数量（ADR-018） | 本 crate [`release`] |
//!
//! 语义校验复用 `content` crate 的加载器与 `validate`（运行期同一套规则）；工具链定位、判题服务
//! 构造与用例映射复用 `application`，不做第三份拷贝。Linux CI 没有 GCC 工具链时用 `--skip regression`
//! 跳过 ⑨，报告会明确标为「已跳过」而不是通过。
//!
//! 退出码：`0` 通过；`1` 存在内容问题；`2` 操作错误（目录不存在、Schema 编译失败、工具链不可用）。

pub mod coverage;
pub mod regression;
pub mod release;
pub mod report;
pub mod schema;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

use content::{ContentPack, Issue, IssueKind, MANIFEST_FILE};
use serde::Serialize;

/// 校验 profile。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Profile {
    Coverage,
    Release,
}

impl Profile {
    pub fn name(self) -> &'static str {
        match self {
            Profile::Coverage => "coverage",
            Profile::Release => "release",
        }
    }
}

/// 一次校验的全部输入；`Default` 指向仓库内的 `content/` 与 `schemas/`。
#[derive(Debug, Clone)]
pub struct Options {
    pub profile: Profile,
    pub content_dir: PathBuf,
    pub schemas_dir: PathBuf,
    /// 显式工具链目录；`None` 时按 `application::toolchain::locate` 的顺序定位。
    pub toolchain_dir: Option<PathBuf>,
    /// 跳过 ⑨（Linux CI 没有工具链）。
    pub skip_regression: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            profile: Profile::Coverage,
            content_dir: repo_root().join("content"),
            schemas_dir: repo_root().join("schemas"),
            toolchain_dir: None,
            skip_regression: false,
        }
    }
}

/// 仓库根（`tools/content-lint` 的上两级，已去掉 `..`，便于 [`display_path`] 做前缀比较）。
pub fn repo_root() -> PathBuf {
    let raw = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    absolute(&raw).unwrap_or(raw)
}

/// 操作错误：不是内容问题，退出码 2。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintError {
    /// 为 `true` 表示工具链不可用（CLI 以此区分提示文案）。
    pub toolchain: bool,
    message: String,
}

impl LintError {
    pub fn operational(message: impl Into<String>) -> Self {
        Self {
            toolchain: false,
            message: message.into(),
        }
    }

    pub fn toolchain(message: impl Into<String>) -> Self {
        Self {
            toolchain: true,
            message: message.into(),
        }
    }
}

/// 单项检查的结论。`Skipped` 不算通过：只要有一项 `Failed` 整体就是失败。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Passed,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    /// 架构 §13.2 的检查项编号；`release` 的数量检查为 10。
    pub id: u8,
    pub title: String,
    pub status: Status,
    pub issues: Vec<Issue>,
}

impl Check {
    fn with_issues(id: u8, title: &str, issues: Vec<Issue>) -> Self {
        let status = if issues.is_empty() {
            Status::Passed
        } else {
            Status::Failed
        };
        Self {
            id,
            title: title.to_string(),
            status,
            issues,
        }
    }

    fn skipped(id: u8, title: &str) -> Self {
        Self {
            id,
            title: title.to_string(),
            status: Status::Skipped,
            issues: Vec::new(),
        }
    }

    /// 问题条数；跳过时为 0。
    pub fn issue_count(&self) -> usize {
        self.issues.len()
    }
}

/// 完整报告。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    pub profile: Profile,
    pub content_dir: PathBuf,
    pub content_version: Option<String>,
    /// 回归段实际编译运行的文件数（跳过时全为 0）。
    pub regression: regression::Outcome,
    pub checks: Vec<Check>,
}

impl Report {
    pub fn passed(&self) -> bool {
        self.checks
            .iter()
            .all(|check| check.status != Status::Failed)
    }

    pub fn issue_count(&self) -> usize {
        self.checks.iter().map(Check::issue_count).sum()
    }

    pub fn skipped_count(&self) -> usize {
        self.checks
            .iter()
            .filter(|check| check.status == Status::Skipped)
            .count()
    }
}

/// 执行一次校验。
pub fn run(options: &Options) -> Result<Report, LintError> {
    let content_dir = absolute(&options.content_dir)?;
    if !content_dir.join(MANIFEST_FILE).is_file() {
        return Err(LintError::operational(format!(
            "内容目录没有 {MANIFEST_FILE}：{}",
            content_dir.display()
        )));
    }
    let mut schemas = schema::Schemas::load(&options.schemas_dir)?;

    // ① Schema 与文件清单。加载器随后对同一文件报出的结构 / 编码问题按路径去重，避免一处问题报两遍。
    let schema_issues = schema::check_content_dir(&mut schemas, &content_dir)?;
    let schema_paths: BTreeSet<PathBuf> = schema_issues.iter().map(|i| i.path.clone()).collect();
    let mut checks = vec![Check::with_issues(
        1,
        "Schema：全部 JSON 文件结构与文件清单",
        schema_issues,
    )];

    let (pack, loader_issues) = ContentPack::load_with_report(&content_dir)
        .map_err(|err| LintError::operational(format!("内容包无法加载：{err}")))?;
    let mut by_kind: BTreeMap<IssueKind, Vec<Issue>> = BTreeMap::new();
    for issue in loader_issues {
        if matches!(issue.kind, IssueKind::Schema | IssueKind::Encoding)
            && schema_paths.contains(&issue.path)
        {
            continue;
        }
        by_kind.entry(issue.kind).or_default().push(issue);
    }

    // ⑧ 编码：lint 走磁盘得到更具体的原因（BOM / CR / 非 UTF-8），加载器对同一路径的记录让位。
    let encoding_issues = coverage::check_encoding(&content_dir);
    let encoding_paths: BTreeSet<PathBuf> =
        encoding_issues.iter().map(|i| i.path.clone()).collect();
    let encoding = by_kind
        .remove(&IssueKind::Encoding)
        .unwrap_or_default()
        .into_iter()
        .filter(|issue| !encoding_paths.contains(&issue.path))
        .chain(encoding_issues)
        .collect();

    let mut id_issues = by_kind.remove(&IssueKind::Id).unwrap_or_default();
    id_issues.extend(coverage::check_directories(&content_dir, &pack));
    // 未归类的加载器问题（不应出现）并入 ③，保证不丢。
    let mut link_issues = by_kind.remove(&IssueKind::Link).unwrap_or_default();
    link_issues.extend(by_kind.remove(&IssueKind::Schema).unwrap_or_default());

    let mut case_issues = by_kind.remove(&IssueKind::Case).unwrap_or_default();
    case_issues.extend(coverage::check_cases(&pack));
    let mut quiz_issues = by_kind.remove(&IssueKind::Quiz).unwrap_or_default();
    quiz_issues.extend(coverage::check_quiz_policy(&pack));

    checks.push(Check::with_issues(2, "ID 语法、唯一性与目录名", id_issues));
    checks.push(Check::with_issues(
        3,
        "关联 ID 存在且类型正确；每类资源的最少数量",
        link_issues,
    ));
    checks.push(Check::with_issues(
        4,
        "教程唯一归属",
        by_kind.remove(&IssueKind::Ownership).unwrap_or_default(),
    ));
    checks.push(Check::with_issues(
        5,
        "标题锚点显式且教程内唯一",
        by_kind.remove(&IssueKind::Anchor).unwrap_or_default(),
    ));
    checks.push(Check::with_issues(6, "公开样例与测试用例", case_issues));
    checks.push(Check::with_issues(
        7,
        "测验题型、答案与分值（QUIZ-005）",
        quiz_issues,
    ));
    checks.push(Check::with_issues(8, "UTF-8 无 BOM + LF", encoding));

    let mut outcome = regression::Outcome::default();
    if options.skip_regression {
        checks.push(Check::skipped(9, "编译运行回归（已跳过，未验证）"));
    } else {
        let (issues, regression_outcome) =
            regression::run(&pack, options.toolchain_dir.as_deref())?;
        outcome = regression_outcome;
        checks.push(Check::with_issues(
            9,
            "编译运行回归：参考解答 AC、模板可编译、教程示例",
            issues,
        ));
    }

    if options.profile == Profile::Release {
        checks.push(Check::with_issues(
            10,
            "release：绝对数量 12 / 24 / 24 / 12 / 12",
            release::check(&pack),
        ));
    }

    Ok(Report {
        profile: options.profile,
        content_dir,
        content_version: Some(pack.content_version().to_string()),
        regression: outcome,
        checks,
    })
}

/// 绝对化并去掉 `\\?\` 前缀；目录不存在不算错误，交给后面的检查报告。
pub(crate) fn absolute(dir: &Path) -> Result<PathBuf, LintError> {
    let path = std::path::absolute(dir)
        .map_err(|e| LintError::operational(format!("无法解析目录 {}：{e}", dir.display())))?;
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return Ok(PathBuf::from(format!(r"\\{rest}")));
    }
    Ok(text
        .strip_prefix(r"\\?\")
        .map_or_else(|| path.clone(), PathBuf::from))
}

/// 供 CLI 打印的简短路径：能相对仓库根时就相对。
pub fn display_path(path: &Path) -> String {
    let root = repo_root();
    path.strip_prefix(&root).map_or_else(
        |_| path.to_string_lossy().replace('\\', "/"),
        |p| p.to_string_lossy().replace('\\', "/"),
    )
}

impl fmt::Display for LintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.toolchain {
            write!(f, "工具链不可用：{}", self.message)
        } else {
            f.write_str(&self.message)
        }
    }
}
