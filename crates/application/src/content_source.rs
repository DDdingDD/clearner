//! 内容包接入：目录定位（架构 §16.1）、用例映射与 [`ProblemTemplates`] 实现。
//!
//! 内容包是只读磁盘目录，解析顺序：`CLEARNER_CONTENT_DIR`（须为绝对路径）→ `<exe_dir>/content`
//! → 从 `current_exe()` 向上逐级找 `content/manifest.json`（开发态 `target/debug` → 仓库根）。
//! 安装包布局随 TBD-08 在阶段 2 确定，届时只需在候选列表里再加一项。
//!
//! `judge-core` 不读内容包：用例由这里的 [`test_cases`] 从 `CaseSpec` 映射成 `TestCase`
//!（`is_public` 取自文件来源），再注入 `JudgeRequest`（架构 §8.2）。

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use content::{ContentPack, ProblemRecord};
use judge_core::{OperationError, OperationErrorCode, protocol::TestCase};
use storage::ProblemTemplates;

/// 覆盖内容目录的环境变量（测试、冒烟与开发态隔离）。
pub const CONTENT_DIR_ENV: &str = "CLEARNER_CONTENT_DIR";
/// 内容目录名与清单文件名。
pub const CONTENT_DIR_NAME: &str = "content";
pub const MANIFEST_FILE: &str = "manifest.json";

/// 按解析顺序定位内容目录并加载；桌面壳 `setup` 与 content-lint 的入口。
pub fn load_default_content() -> Result<Arc<ContentPack>, OperationError> {
    let dir = locate_content_dir()?;
    let pack = load_content(&dir)?;
    tracing::info!(dir = %dir.display(), version = pack.content_version(), "内容包已加载");
    Ok(Arc::new(pack))
}

/// 定位内容目录：环境变量 → 可执行文件所在目录及各级祖先。
pub fn locate_content_dir() -> Result<PathBuf, OperationError> {
    let exe = std::env::current_exe().map_err(|e| current_exe_error(&e.to_string()))?;
    let env_dir = std::env::var_os(CONTENT_DIR_ENV).map(PathBuf::from);
    locate_with(|| Ok(exe), env_dir)
}

/// [`locate_content_dir`] 的可测形式：注入 `current_exe` 与环境变量取值。
pub(crate) fn locate_with(
    current_exe: impl FnOnce() -> io::Result<PathBuf>,
    env_dir: Option<PathBuf>,
) -> Result<PathBuf, OperationError> {
    if let Some(dir) = env_dir {
        if !dir.is_absolute() {
            return Err(
                OperationError::from_code(OperationErrorCode::ContentNotFound).with_detail(
                    serde_json::json!({
                        "reason": "env-not-absolute",
                        "dir": dir.to_string_lossy(),
                    }),
                ),
            );
        }
        if is_content_dir(&dir) {
            return Ok(dir);
        }
        return Err(
            OperationError::from_code(OperationErrorCode::ContentNotFound).with_detail(
                serde_json::json!({
                    "reason": "env-not-found",
                    "dir": dir.to_string_lossy(),
                }),
            ),
        );
    }
    let exe = current_exe().map_err(|e| current_exe_error(&e.to_string()))?;
    let mut dir = exe.parent().map(Path::to_path_buf);
    while let Some(current) = dir {
        let candidate = current.join(CONTENT_DIR_NAME);
        if is_content_dir(&candidate) {
            return Ok(candidate);
        }
        dir = current.parent().map(Path::to_path_buf);
    }
    Err(
        OperationError::from_code(OperationErrorCode::ContentNotFound).with_detail(
            serde_json::json!({
                "reason": "not-found-from-exe",
                "exe": exe.to_string_lossy(),
            }),
        ),
    )
}

fn current_exe_error(io_error: &str) -> OperationError {
    OperationError::from_code(OperationErrorCode::ContentNotFound).with_detail(serde_json::json!({
        "reason": "current-exe-unavailable",
        "ioError": io_error,
    }))
}

fn is_content_dir(dir: &Path) -> bool {
    dir.join(MANIFEST_FILE).is_file()
}

/// 严格加载：任一内容问题都是 `CONTENT_CORRUPT`（运行期不带着半套内容启动）。
pub fn load_content(dir: &Path) -> Result<ContentPack, OperationError> {
    ContentPack::load(dir).map_err(|err| err.to_operation())
}

/// 让内容包充当启动期恢复的模板来源（孤儿规则：`ProblemTemplates` 与 `ContentPack`
/// 都定义在别的 crate，只能在这里包一层）。
pub struct ContentTemplates<'a>(pub &'a ContentPack);

impl ProblemTemplates for ContentTemplates<'_> {
    fn template(&self, problem_id: &str) -> Option<String> {
        self.0
            .problem(problem_id)
            .map(|problem| problem.template.clone())
    }

    fn content_version(&self, problem_id: &str) -> Option<String> {
        self.0
            .problem(problem_id)
            .map(|_| self.0.content_version().to_string())
    }
}

/// 仓库内容目录（测试与 content-lint 的默认值）。
pub fn repo_content_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content")
}

/// 判题用例：公开在前、隐藏在后，编号从 1 连续（`judge-core::validate` 的要求）。
pub fn test_cases(problem: &ProblemRecord) -> Vec<TestCase> {
    problem
        .public_cases
        .iter()
        .map(|case| (case, true))
        .chain(problem.hidden_cases.iter().map(|case| (case, false)))
        .enumerate()
        .map(|(index, (case, is_public))| TestCase {
            number: u32::try_from(index + 1).unwrap_or(u32::MAX),
            is_public,
            input: case.input.clone(),
            expected_stdout: case.expected_stdout.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn repo_content_is_found_by_walking_up_from_the_exe() {
        let exe = repo_root().join("target/debug/clearner.exe");
        let located =
            locate_with(|| Ok(exe), None).expect("应从 target/debug 向上找到仓库 content/");
        assert_eq!(
            std::path::absolute(&located).unwrap(),
            std::path::absolute(repo_content_dir()).unwrap()
        );
        let pack = load_content(&located).expect("仓库内容包应能加载");
        assert_ne!(pack.unit_ids(), [] as [String; 0]);
    }

    #[test]
    fn exe_dir_content_wins_over_ancestors() {
        let temp = tempfile::tempdir().expect("临时目录");
        let app = temp.path().join("app");
        std::fs::create_dir_all(app.join("content")).unwrap();
        std::fs::write(app.join("content").join(MANIFEST_FILE), b"{}").unwrap();
        std::fs::create_dir_all(temp.path().join("content")).unwrap();
        std::fs::write(temp.path().join("content").join(MANIFEST_FILE), b"{}").unwrap();
        let exe = app.join("clearner.exe");
        assert_eq!(locate_with(|| Ok(exe), None).unwrap(), app.join("content"));
    }

    #[test]
    fn env_override_must_be_absolute_and_exist() {
        let temp = tempfile::tempdir().expect("临时目录");
        let err = locate_with(
            || Ok(temp.path().join("x.exe")),
            Some(PathBuf::from("content")),
        )
        .expect_err("相对路径应被拒绝");
        assert_eq!(err.code, OperationErrorCode::ContentNotFound);
        assert_eq!(err.detail["reason"], "env-not-absolute");

        let missing = temp.path().join("nowhere");
        let err = locate_with(|| Ok(temp.path().join("x.exe")), Some(missing.clone()))
            .expect_err("不存在的目录应被拒绝");
        assert_eq!(err.detail["reason"], "env-not-found");
        assert_eq!(err.detail["dir"], missing.to_string_lossy().to_string());

        let found = temp.path().join("elsewhere").join("content");
        std::fs::create_dir_all(&found).unwrap();
        std::fs::write(found.join(MANIFEST_FILE), b"{}").unwrap();
        assert_eq!(
            locate_with(|| Ok(temp.path().join("x.exe")), Some(found.clone())).unwrap(),
            found
        );
    }

    #[test]
    fn nothing_found_reports_the_exe() {
        let temp = tempfile::tempdir().expect("临时目录");
        let exe = temp.path().join("x.exe");
        let err = locate_with(|| Ok(exe.clone()), None).expect_err("空目录里没有 content/");
        assert_eq!(err.code, OperationErrorCode::ContentNotFound);
        assert_eq!(err.detail["exe"], exe.to_string_lossy().to_string());
    }

    #[test]
    fn test_cases_are_public_first_and_numbered_from_one() {
        let pack = load_content(&repo_content_dir()).expect("仓库内容包");
        for problem in pack.problems() {
            let cases = test_cases(problem);
            assert_eq!(
                cases.len(),
                problem.public_cases.len() + problem.hidden_cases.len()
            );
            for (index, case) in cases.iter().enumerate() {
                assert_eq!(
                    case.number as usize,
                    index + 1,
                    "{}",
                    problem.meta.problem_id
                );
            }
            let (public, hidden) = cases.split_at(problem.public_cases.len());
            assert!(public.iter().all(|c| c.is_public));
            assert!(hidden.iter().all(|c| !c.is_public));
            assert!(!hidden.is_empty(), "每题都应有隐藏用例");
        }
    }
}
