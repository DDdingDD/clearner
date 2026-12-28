//! ① Schema 校验：`schemas/*.json` 只在这里使用（运行期不做 Schema，架构 §13.2 第 10 条）。
//!
//! 六个 Schema 文档与 `content::models` 的 serde 形状一一对应（`deny_unknown_fields` →
//! `additionalProperties: false`）。`hints.json`、`tests/public.json`、`tests/hidden.json`
//! 不是独立文档类型，分别对应 `problem.json` 里的 `$defs.hints` 与 `$defs.caseSet`。
//!
//! 同一次遍历也核对文件清单：内容包随安装包发布，多余文件既浪费空间也容易让人误以为被用到。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use content::{ContentKind, Issue, IssueKind};
use jsonschema::Validator;
use serde_json::Value;

use crate::LintError;

/// Schema 名 → `schemas/` 下的文件名。
const SCHEMA_FILES: [(&str, &str); 6] = [
    ("manifest", "manifest.json"),
    ("unit", "unit.json"),
    ("lesson", "lesson.json"),
    ("tutorial", "tutorial.json"),
    ("problem", "problem.json"),
    ("quiz", "quiz.json"),
];

/// 每类资源目录里应当出现的文件（相对资源目录）；`tests` 是练习目录下唯一的子目录。
const PROBLEM_FILES: [&str; 6] = [
    "problem.json",
    "statement.md",
    "template.c",
    "solution.c",
    "explanation.md",
    "hints.json",
];

/// 已编译的 Schema 集合。
pub struct Schemas {
    dir: PathBuf,
    validators: BTreeMap<&'static str, Validator>,
    /// `(Schema 名, $defs 名)` → 以该 `$def` 为根编译出的子模式。
    defs: BTreeMap<(&'static str, String), Validator>,
}

impl Schemas {
    /// 读取并编译六个 Schema；任一失败都是操作错误（退出码 2）。
    pub fn load(dir: &Path) -> Result<Self, LintError> {
        let mut validators = BTreeMap::new();
        for (name, file) in SCHEMA_FILES {
            let path = dir.join(file);
            let document = read_json(&path)?;
            let validator = jsonschema::validator_for(&document).map_err(|err| {
                LintError::operational(format!("Schema 无法编译 {}：{err}", path.display()))
            })?;
            validators.insert(name, validator);
        }
        Ok(Self {
            dir: dir.to_path_buf(),
            validators,
            defs: BTreeMap::new(),
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// 校验一个完整文档（如 `unit.json`）。
    pub fn validate(&self, name: &str, instance: &Value, path: &Path) -> Vec<Issue> {
        let Some(validator) = self.validators.get(name) else {
            return vec![Issue::new(
                IssueKind::Schema,
                path,
                format!("未知的 Schema 名「{name}」"),
            )];
        };
        issues_of(validator, instance, path)
    }

    /// 用某个 Schema 的 `$defs.<def>` 作为根模式校验实例（如 `problem` 的 `caseSet`）。
    pub fn validate_def(
        &mut self,
        name: &'static str,
        def: &str,
        instance: &Value,
        path: &Path,
    ) -> Result<Vec<Issue>, LintError> {
        let key = (name, def.to_string());
        if !self.defs.contains_key(&key) {
            let document = read_json(&self.dir.join(schema_file(name)))?;
            let Some(root) = def_root(&document, def) else {
                return Err(LintError::operational(format!(
                    "Schema {name} 没有 $defs.{def}"
                )));
            };
            let validator = jsonschema::validator_for(&root).map_err(|err| {
                LintError::operational(format!("Schema 无法编译 {name}#$defs.{def}：{err}"))
            })?;
            self.defs.insert(key.clone(), validator);
        }
        Ok(issues_of(&self.defs[&key], instance, path))
    }
}

fn schema_file(name: &str) -> &'static str {
    SCHEMA_FILES
        .iter()
        .find(|(schema, _)| *schema == name)
        .map_or("manifest.json", |(_, file)| *file)
}

fn read_json(path: &Path) -> Result<Value, LintError> {
    let bytes = std::fs::read(path)
        .map_err(|e| LintError::operational(format!("无法读取 {}：{e}", path.display())))?;
    serde_json::from_slice(&bytes).map_err(|e| {
        LintError::operational(format!("Schema 不是合法 JSON {}：{e}", path.display()))
    })
}

/// 以 `$defs.<def>` 为根构造子文档，保留 `$defs` 让内部的 `#/$defs/...` 引用可解析。
fn def_root(document: &Value, def: &str) -> Option<Value> {
    let defs = document.get("$defs")?.clone();
    let mut root = serde_json::Map::new();
    if let Some(schema) = document.get("$schema") {
        root.insert("$schema".to_string(), schema.clone());
    }
    root.insert("$ref".to_string(), Value::String(format!("#/$defs/{def}")));
    root.insert("$defs".to_string(), defs);
    Some(Value::Object(root))
}

fn issues_of(validator: &Validator, instance: &Value, path: &Path) -> Vec<Issue> {
    validator
        .iter_errors(instance)
        .map(|error| Issue::new(IssueKind::Schema, path, error.to_string()))
        .collect()
}

/// 遍历内容目录：每个应当存在的 JSON 文件按对应 Schema 校验，并报告多余文件。
/// `$defs` 子模式按需编译并缓存在 `schemas` 里。
pub fn check_content_dir(schemas: &mut Schemas, root: &Path) -> Result<Vec<Issue>, LintError> {
    let mut issues = Vec::new();

    let manifest_path = root.join(content::MANIFEST_FILE);
    if let Some(instance) = parse_json_file(&manifest_path, &mut issues) {
        issues.extend(schemas.validate("manifest", &instance, &manifest_path));
    }

    for (kind, schema_name, file) in [
        (ContentKind::Unit, "unit", "unit.json"),
        (ContentKind::Lesson, "lesson", "lesson.json"),
        (ContentKind::Quiz, "quiz", "quiz.json"),
    ] {
        for dir in resource_dirs(root, kind, &mut issues) {
            check_only_files(&dir, &[file], &mut issues);
            let path = dir.join(file);
            if let Some(instance) = parse_json_file(&path, &mut issues) {
                issues.extend(schemas.validate(schema_name, &instance, &path));
            }
        }
    }

    for dir in resource_dirs(root, ContentKind::Tutorial, &mut issues) {
        check_only_files(&dir, &["meta.json", "index.md"], &mut issues);
        let path = dir.join("meta.json");
        if let Some(instance) = parse_json_file(&path, &mut issues) {
            issues.extend(schemas.validate("tutorial", &instance, &path));
        }
    }

    for dir in resource_dirs(root, ContentKind::Problem, &mut issues) {
        let mut allowed = PROBLEM_FILES.map(|file| (file, false)).to_vec();
        allowed.push(("tests", true));
        check_only_entries(&dir, &allowed, &mut issues);
        let path = dir.join("problem.json");
        if let Some(instance) = parse_json_file(&path, &mut issues) {
            issues.extend(schemas.validate("problem", &instance, &path));
        }
        let hints_path = dir.join("hints.json");
        if let Some(instance) = parse_json_file(&hints_path, &mut issues) {
            issues.extend(schemas.validate_def("problem", "hints", &instance, &hints_path)?);
        }
        check_only_files(
            &dir.join("tests"),
            &["public.json", "hidden.json"],
            &mut issues,
        );
        for file in ["public.json", "hidden.json"] {
            let path = dir.join("tests").join(file);
            if let Some(instance) = parse_json_file(&path, &mut issues) {
                issues.extend(schemas.validate_def("problem", "caseSet", &instance, &path)?);
            }
        }
    }

    check_only_entries(
        root,
        &[
            (content::MANIFEST_FILE, false),
            ("units", true),
            ("lessons", true),
            ("tutorials", true),
            ("problems", true),
            ("quizzes", true),
        ],
        &mut issues,
    );
    Ok(issues)
}

/// 某类资源的全部子目录（不是目录的条目记为多余文件）。
fn resource_dirs(root: &Path, kind: ContentKind, issues: &mut Vec<Issue>) -> Vec<PathBuf> {
    let dir = root.join(kind.dir_name());
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(file_type) if file_type.is_dir() => dirs.push(path),
            _ => issues.push(Issue::new(
                IssueKind::Schema,
                &path,
                format!("{} 下只能有资源目录", kind.dir_name()),
            )),
        }
    }
    dirs.sort();
    dirs
}

/// 目录里只能有列出的文件；列出的文件缺失由加载器报告（避免重复）。
fn check_only_files(dir: &Path, allowed: &[&str], issues: &mut Vec<Issue>) {
    check_only_entries(
        dir,
        &allowed.iter().map(|f| (*f, false)).collect::<Vec<_>>(),
        issues,
    );
}

fn check_only_entries(dir: &Path, allowed: &[(&str, bool)], issues: &mut Vec<Issue>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_string();
        let allowed_here = allowed
            .iter()
            .any(|(file, is_dir)| *file == name && *is_dir == file_type.is_dir());
        if !allowed_here {
            issues.push(Issue::new(
                IssueKind::Schema,
                &path,
                "内容包不应包含此文件（会随安装包一起发布）",
            ));
        }
    }
}

/// 读 JSON 文件；缺失不报（加载器会报），解析失败记 Schema 问题。
fn parse_json_file(path: &Path, issues: &mut Vec<Issue>) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(value) => Some(value),
        Err(err) => {
            issues.push(Issue::new(
                IssueKind::Schema,
                path,
                format!("不是合法的 JSON：{err}"),
            ));
            None
        }
    }
}
