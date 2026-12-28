//! 内容包加载：只读目录 → 内存索引（架构 §13.1 布局、§13.2 加载策略）。
//!
//! 运行期只做结构 + 语义校验，不做 JSON Schema（Schema 只给 content-lint）。元数据、模板、
//! 提示与用例在启动时一次读入（量很小）；教程正文、题面、参考解答与解析按需读盘。
//!
//! 加载器对文件级问题采取「记录并跳过」：`load_with_report` 把全部问题交给 content-lint，
//! `load` 则对第一条问题就返回 `CONTENT_CORRUPT`，运行期不会带着半套内容继续工作。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde::de::DeserializeOwned;

use crate::error::ContentError;
use crate::ids::is_valid_id;
use crate::markdown;
use crate::models::{
    CaseSpec, LessonMeta, Manifest, ProblemMeta, ProblemRecord, QuizMeta, TutorialMeta,
    TutorialRecord, UnitMeta,
};
use crate::validate::{self, Issue, IssueKind};

pub const MANIFEST_FILE: &str = "manifest.json";
pub const TUTORIAL_INDEX_FILE: &str = "index.md";
/// 内容版本的最大长度。
pub const CONTENT_VERSION_MAX_CHARS: usize = 64;

/// 五类内容资源；目录名即复数形式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContentKind {
    Unit,
    Lesson,
    Tutorial,
    Problem,
    Quiz,
}

impl ContentKind {
    /// `content/` 下的子目录名。
    pub fn dir_name(self) -> &'static str {
        match self {
            ContentKind::Unit => "units",
            ContentKind::Lesson => "lessons",
            ContentKind::Tutorial => "tutorials",
            ContentKind::Problem => "problems",
            ContentKind::Quiz => "quizzes",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ContentKind::Unit => "大单元",
            ContentKind::Lesson => "小单元",
            ContentKind::Tutorial => "教程",
            ContentKind::Problem => "练习",
            ContentKind::Quiz => "测验",
        }
    }
}

/// 已加载的内容包：不可变索引 + 按需读盘的正文访问器。`Send + Sync`，放在 `Arc` 里共享。
#[derive(Debug, Clone)]
pub struct ContentPack {
    root: PathBuf,
    manifest: Manifest,
    units: BTreeMap<String, UnitMeta>,
    lessons: BTreeMap<String, LessonMeta>,
    tutorials: BTreeMap<String, TutorialRecord>,
    problems: BTreeMap<String, ProblemRecord>,
    quizzes: BTreeMap<String, QuizMeta>,
}

impl ContentPack {
    /// 严格加载（运行期）：任一问题都是 `Err(ContentError::Corrupt)`。
    pub fn load(root: &Path) -> Result<Self, ContentError> {
        let (pack, issues) = Self::load_with_report(root)?;
        if let Some(first) = issues.first() {
            return Err(ContentError::corrupt(
                &first.path,
                format!("{}（共 {} 处问题）", first.message, issues.len()),
            ));
        }
        Ok(pack)
    }

    /// 宽松加载（content-lint）：只有 `manifest.json` 不可读才是 `Err`，其余问题全部收集返回。
    pub fn load_with_report(root: &Path) -> Result<(Self, Vec<Issue>), ContentError> {
        Loader::new(root).run()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn content_version(&self) -> &str {
        &self.manifest.content_version
    }

    /// 大单元 ID，按清单顺序（LRN-006）。
    pub fn unit_ids(&self) -> &[String] {
        &self.manifest.units
    }

    /// 某类资源的目录（不管是否存在）。
    pub fn dir_of(&self, kind: ContentKind, id: &str) -> PathBuf {
        self.root.join(kind.dir_name()).join(id)
    }

    pub fn unit(&self, id: &str) -> Option<&UnitMeta> {
        self.units.get(id)
    }

    /// 全部大单元，按清单顺序。
    pub fn units(&self) -> impl Iterator<Item = &UnitMeta> {
        self.manifest
            .units
            .iter()
            .filter_map(|id| self.units.get(id))
    }

    pub fn lesson(&self, id: &str) -> Option<&LessonMeta> {
        self.lessons.get(id)
    }

    pub fn lessons(&self) -> impl Iterator<Item = &LessonMeta> {
        self.lessons.values()
    }

    pub fn tutorial(&self, id: &str) -> Option<&TutorialRecord> {
        self.tutorials.get(id)
    }

    pub fn tutorials(&self) -> impl Iterator<Item = &TutorialRecord> {
        self.tutorials.values()
    }

    pub fn problem(&self, id: &str) -> Option<&ProblemRecord> {
        self.problems.get(id)
    }

    pub fn problems(&self) -> impl Iterator<Item = &ProblemRecord> {
        self.problems.values()
    }

    pub fn quiz(&self, id: &str) -> Option<&QuizMeta> {
        self.quizzes.get(id)
    }

    pub fn quizzes(&self) -> impl Iterator<Item = &QuizMeta> {
        self.quizzes.values()
    }

    /// 练习 ID，按学习路径顺序：大单元 → 小单元练习 → 大单元综合练习。
    pub fn ordered_problem_ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        for unit in self.units() {
            for lesson_id in &unit.lessons {
                if let Some(lesson) = self.lesson(lesson_id) {
                    ids.extend(lesson.problems.iter().cloned());
                }
            }
            ids.extend(unit.comprehensive_problems.iter().cloned());
        }
        ids
    }

    /// 教程正文 `index.md`。
    pub fn tutorial_markdown(&self, tutorial_id: &str) -> Result<String, ContentError> {
        let path = self.tutorial_file(tutorial_id, TUTORIAL_INDEX_FILE)?;
        read_text(&path)
    }

    /// 题面 `statement.md`（Markdown，由前端渲染；公开样例另由 `public_cases` 提供）。
    pub fn problem_statement(&self, problem_id: &str) -> Result<String, ContentError> {
        let path = self.problem_file(problem_id, "statement.md")?;
        read_text(&path)
    }

    /// 参考解答 `solution.c`：只在用户明确请求后经 `get_solution` 返回。
    pub fn problem_solution(&self, problem_id: &str) -> Result<String, ContentError> {
        let path = self.problem_file(problem_id, "solution.c")?;
        read_text(&path)
    }

    /// 参考解答说明 `explanation.md`。
    pub fn problem_explanation(&self, problem_id: &str) -> Result<String, ContentError> {
        let path = self.problem_file(problem_id, "explanation.md")?;
        read_text(&path)
    }

    fn tutorial_file(&self, tutorial_id: &str, name: &str) -> Result<PathBuf, ContentError> {
        if !self.tutorials.contains_key(tutorial_id) {
            return Err(ContentError::not_found(format!("tutorial/{tutorial_id}")));
        }
        Ok(self.dir_of(ContentKind::Tutorial, tutorial_id).join(name))
    }

    fn problem_file(&self, problem_id: &str, name: &str) -> Result<PathBuf, ContentError> {
        if !self.problems.contains_key(problem_id) {
            return Err(ContentError::not_found(format!("problem/{problem_id}")));
        }
        Ok(self.dir_of(ContentKind::Problem, problem_id).join(name))
    }
}

/// 读 UTF-8 文本文件：BOM 在运行期被剥掉（content-lint 才拒绝 BOM），非法 UTF-8 算损坏。
pub(crate) fn read_text(path: &Path) -> Result<String, ContentError> {
    let bytes = std::fs::read(path).map_err(|e| io_error(path, e))?;
    decode_text(path, &bytes).map(|(text, _)| text)
}

/// 返回 (文本, 是否含 BOM)；调用方决定 BOM 是错误还是问题记录。
pub(crate) fn decode_text(path: &Path, bytes: &[u8]) -> Result<(String, bool), ContentError> {
    let has_bom = bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
    let body = if has_bom { &bytes[3..] } else { bytes };
    let text = String::from_utf8(body.to_vec())
        .map_err(|e| ContentError::corrupt(path, format!("不是合法的 UTF-8 文本（{e}）")))?;
    Ok((text, has_bom))
}

/// 读 JSON 文件；BOM 在 JSON 里一律视为损坏。
pub(crate) fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, ContentError> {
    let bytes = std::fs::read(path).map_err(|e| io_error(path, e))?;
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Err(ContentError::corrupt(path, "含 UTF-8 BOM"));
    }
    serde_json::from_slice(&bytes)
        .map_err(|e| ContentError::corrupt(path, format!("JSON 解析失败：{e}")))
}

pub(crate) fn io_error(path: &Path, source: std::io::Error) -> ContentError {
    if source.kind() == std::io::ErrorKind::NotFound {
        ContentError::not_found(path.to_string_lossy().to_string())
    } else {
        ContentError::io(path, source)
    }
}

/// 问题文件名清单：加载期检查可读，lint 用来核对编码。
pub(crate) static PROBLEM_TEXT_FILES: LazyLock<[&str; 3]> =
    LazyLock::new(|| ["statement.md", "solution.c", "explanation.md"]);

struct Loader<'a> {
    root: &'a Path,
    issues: Vec<Issue>,
    /// ID → 资源类型；五类 ID 全局唯一。
    registered: BTreeMap<String, ContentKind>,
}

impl<'a> Loader<'a> {
    fn new(root: &'a Path) -> Self {
        Self {
            root,
            issues: Vec::new(),
            registered: BTreeMap::new(),
        }
    }

    fn run(mut self) -> Result<(ContentPack, Vec<Issue>), ContentError> {
        let manifest: Manifest = read_json(&self.root.join(MANIFEST_FILE))?;
        let manifest_path = self.root.join(MANIFEST_FILE);
        if manifest.content_version.trim().is_empty()
            || manifest.content_version.chars().count() > CONTENT_VERSION_MAX_CHARS
        {
            self.issues.push(Issue::new(
                IssueKind::Id,
                manifest_path,
                format!("contentVersion 必须是 1–{CONTENT_VERSION_MAX_CHARS} 个字符"),
            ));
        }

        let mut units = BTreeMap::new();
        for unit_id in &manifest.units {
            if !self.register(unit_id, ContentKind::Unit) {
                continue;
            }
            if let Some(unit) = self.load_unit(unit_id) {
                units.insert(unit_id.clone(), unit);
            }
        }

        let mut lessons = BTreeMap::new();
        for unit in units.values() {
            for lesson_id in &unit.lessons {
                if !self.register(lesson_id, ContentKind::Lesson) {
                    continue;
                }
                if let Some(lesson) = self.load_lesson(lesson_id) {
                    lessons.insert(lesson_id.clone(), lesson);
                }
            }
        }

        let mut tutorials = BTreeMap::new();
        for lesson in lessons.values() {
            if !self.register(&lesson.tutorial_id, ContentKind::Tutorial) {
                continue;
            }
            if let Some(tutorial) = self.load_tutorial(&lesson.tutorial_id) {
                tutorials.insert(lesson.tutorial_id.clone(), tutorial);
            }
        }

        let mut problems = BTreeMap::new();
        let mut problem_ids: Vec<&String> = lessons
            .values()
            .flat_map(|lesson| lesson.problems.iter())
            .collect();
        problem_ids.extend(
            units
                .values()
                .flat_map(|unit| unit.comprehensive_problems.iter()),
        );
        for problem_id in problem_ids {
            if !self.register(problem_id, ContentKind::Problem) {
                continue;
            }
            if let Some(problem) = self.load_problem(problem_id) {
                problems.insert(problem_id.clone(), problem);
            }
        }

        let mut quizzes = BTreeMap::new();
        for unit in units.values() {
            if !self.register(&unit.quiz_id, ContentKind::Quiz) {
                continue;
            }
            match read_json::<QuizMeta>(
                &self.dir(ContentKind::Quiz, &unit.quiz_id).join("quiz.json"),
            ) {
                Ok(quiz) if quiz.quiz_id == unit.quiz_id => {
                    quizzes.insert(unit.quiz_id.clone(), quiz);
                }
                Ok(quiz) => self.issues.push(Issue::new(
                    IssueKind::Id,
                    self.dir(ContentKind::Quiz, &unit.quiz_id).join("quiz.json"),
                    format!("quizId 应为 {}，实际为 {}", unit.quiz_id, quiz.quiz_id),
                )),
                Err(err) => self.record(err, IssueKind::Schema),
            }
        }

        let pack = ContentPack {
            root: self.root.to_path_buf(),
            manifest,
            units,
            lessons,
            tutorials,
            problems,
            quizzes,
        };
        let mut issues = std::mem::take(&mut self.issues);
        issues.extend(validate::validate(&pack));
        Ok((pack, issues))
    }

    fn dir(&self, kind: ContentKind, id: &str) -> PathBuf {
        self.root.join(kind.dir_name()).join(id)
    }

    /// 登记 ID：语法合法且全局唯一才继续加载。
    fn register(&mut self, id: &str, kind: ContentKind) -> bool {
        let path = self.dir(kind, id);
        if !is_valid_id(id) {
            self.issues.push(Issue::new(
                IssueKind::Id,
                path,
                format!(
                    "{} ID「{id}」不符合语法（小写字母、数字、连字符，且不是 Windows 保留名）",
                    kind.label()
                ),
            ));
            return false;
        }
        if let Some(previous) = self.registered.insert(id.to_string(), kind) {
            self.issues.push(Issue::new(
                IssueKind::Id,
                path,
                format!("ID「{id}」重复：已作为{}存在", previous.label()),
            ));
            return false;
        }
        true
    }

    /// 文件级错误：缺文件归关联，JSON 结构归 Schema，读不出来归编码。
    fn record(&mut self, err: ContentError, kind: IssueKind) {
        match err {
            ContentError::NotFound { what } => {
                self.issues.push(Issue::new(
                    IssueKind::Link,
                    PathBuf::from(&what),
                    "缺少文件",
                ));
            }
            ContentError::Corrupt { path, reason } => {
                self.issues.push(Issue::new(kind, path, reason));
            }
            ContentError::Io { path, source } => self.issues.push(Issue::new(
                IssueKind::Encoding,
                path,
                format!("读取失败：{source}"),
            )),
        }
    }

    /// 读 JSON：失败记为 Schema 问题并返回 `None`。
    fn json<T: DeserializeOwned>(&mut self, path: &Path) -> Option<T> {
        match read_json(path) {
            Ok(value) => Some(value),
            Err(err) => {
                self.record(err, IssueKind::Schema);
                None
            }
        }
    }

    /// 读文本：失败记为编码问题并返回 `None`。
    fn text(&mut self, path: &Path) -> Option<String> {
        match read_text(path) {
            Ok(text) => Some(text),
            Err(err) => {
                self.record(err, IssueKind::Encoding);
                None
            }
        }
    }

    fn load_unit(&mut self, unit_id: &str) -> Option<UnitMeta> {
        let path = self.dir(ContentKind::Unit, unit_id).join("unit.json");
        let unit: UnitMeta = self.json(&path)?;
        if unit.unit_id != unit_id {
            self.issues.push(Issue::new(
                IssueKind::Id,
                &path,
                format!(
                    "unitId 应为 {unit_id}（与目录名一致），实际为 {}",
                    unit.unit_id
                ),
            ));
        }
        Some(unit)
    }

    fn load_lesson(&mut self, lesson_id: &str) -> Option<LessonMeta> {
        let path = self.dir(ContentKind::Lesson, lesson_id).join("lesson.json");
        let lesson: LessonMeta = self.json(&path)?;
        if lesson.lesson_id != lesson_id {
            self.issues.push(Issue::new(
                IssueKind::Id,
                &path,
                format!(
                    "lessonId 应为 {lesson_id}（与目录名一致），实际为 {}",
                    lesson.lesson_id
                ),
            ));
        }
        Some(lesson)
    }

    fn load_tutorial(&mut self, tutorial_id: &str) -> Option<TutorialRecord> {
        let dir = self.dir(ContentKind::Tutorial, tutorial_id);
        let meta_path = dir.join("meta.json");
        let meta: TutorialMeta = self.json(&meta_path)?;
        if meta.tutorial_id != tutorial_id {
            self.issues.push(Issue::new(
                IssueKind::Id,
                &meta_path,
                format!(
                    "tutorialId 应为 {tutorial_id}（与目录名一致），实际为 {}",
                    meta.tutorial_id
                ),
            ));
        }
        let index_path = dir.join(TUTORIAL_INDEX_FILE);
        let markdown = self.text(&index_path)?;
        let headings = markdown::parse_headings(&markdown);
        self.check_headings(&index_path, &headings);
        let anchors = headings.iter().filter_map(|h| h.anchor.clone()).collect();
        Some(TutorialRecord {
            meta,
            headings,
            anchors,
        })
    }

    /// 标题规则：不用一级标题（教程标题来自 `meta.json`）；每个标题都要有合法 `{#id}` 且教程内唯一。
    fn check_headings(&mut self, path: &Path, headings: &[markdown::Heading]) {
        if headings.is_empty() {
            self.issues.push(Issue::new(
                IssueKind::Anchor,
                path,
                "教程正文没有任何带 {#id} 的标题",
            ));
        }
        let mut seen = BTreeSet::new();
        for heading in headings {
            let at = format!("第 {} 行标题「{}」", heading.line, heading.text);
            if heading.level == 1 {
                self.issues.push(Issue::new(
                    IssueKind::Anchor,
                    path,
                    format!("{at}：教程正文不应使用一级标题"),
                ));
            }
            if heading.text.trim().is_empty() {
                self.issues.push(Issue::new(
                    IssueKind::Anchor,
                    path,
                    format!("{at}：标题文字为空"),
                ));
            }
            match &heading.anchor {
                None => self.issues.push(Issue::new(
                    IssueKind::Anchor,
                    path,
                    format!("{at}：缺少合法的 {{#id}} 锚点"),
                )),
                Some(anchor) => {
                    if !seen.insert(anchor) {
                        self.issues.push(Issue::new(
                            IssueKind::Anchor,
                            path,
                            format!("{at}：锚点 {anchor} 重复"),
                        ));
                    }
                }
            }
        }
    }

    fn load_problem(&mut self, problem_id: &str) -> Option<ProblemRecord> {
        let dir = self.dir(ContentKind::Problem, problem_id);
        let meta_path = dir.join("problem.json");
        let meta: ProblemMeta = self.json(&meta_path)?;
        if meta.problem_id != problem_id {
            self.issues.push(Issue::new(
                IssueKind::Id,
                &meta_path,
                format!(
                    "problemId 应为 {problem_id}（与目录名一致），实际为 {}",
                    meta.problem_id
                ),
            ));
        }
        let template = self.text(&dir.join("template.c"))?;
        let hints: Vec<String> = self.json(&dir.join("hints.json"))?;
        let public_cases: Vec<CaseSpec> = self.json(&dir.join("tests").join("public.json"))?;
        let hidden_cases: Vec<CaseSpec> = self.json(&dir.join("tests").join("hidden.json"))?;
        for name in PROBLEM_TEXT_FILES.iter() {
            // 只确认可读：内容由 get_problem / get_solution 按需读。
            self.text(&dir.join(name))?;
        }
        Some(ProblemRecord {
            meta,
            template,
            hints,
            public_cases,
            hidden_cases,
        })
    }
}
