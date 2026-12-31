//! Tauri 命令（架构 §9.1 末）：只做参数转换 → 调 application → 返回 DTO，不含判题分类逻辑。
//! 参数按 Tauri 约定自动 camelCase ↔ `snake_case`；错误原样返回 `OperationError`，
//! 前端只按 `code` 分支、不解析 `message`（§8.5）。

use application::{
    BootContext, CancelOutcome, CodeRow, CodeSnapshot, CompletionFilter, CurrentJudge, JudgeResult,
    LearningPath, LicenseText, ProblemDetail, ProblemFilter, ProblemListItem, QuizAttemptDetail,
    QuizAttemptSummary, QuizView, ResetCodeResult, SaveCodeRequest, SettingsPatch, Solution,
    StartJudgeResult, SubmitQuizRequest, ThirdPartyNotices, ToolchainStatus, TutorialDetail,
    TutorialProgressResult, TutorialProgressUpdate, UserContext, UserSettings, UserSummary,
    boot_context, license_text, third_party_notices,
};
use content::{Difficulty, ProblemType};
use judge_core::{OperationError, protocol::JudgeMode};
use tauri::{AppHandle, State};

use crate::dto::{QuizAnswers, StartupMetrics};
use crate::state::AppState;
use crate::{events, window};

#[tauri::command]
pub async fn get_boot_context(state: State<'_, AppState>) -> Result<BootContext, OperationError> {
    let context = boot_context(&state.services, env!("CARGO_PKG_VERSION")).await?;
    // 冷启动分段：main 入口 → setup（含 DB 迁移）→ 首个 IPC 返回（NFR-PERF-002）。
    tracing::info!(
        elapsed_ms = state.app_started.elapsed().as_millis(),
        "boot_context 已返回"
    );
    Ok(context)
}

#[tauri::command]
pub async fn create_user(
    state: State<'_, AppState>,
    display_name: String,
) -> Result<UserSummary, OperationError> {
    let user = state.services.users.create(&display_name).await?;
    tracing::info!(user_id = %user.user_id, "用户已建档");
    Ok(user)
}

/// 档案列表（USR-005 的切换菜单），按建档时间排序。
#[tauri::command]
pub async fn list_users(
    state: State<'_, AppState>,
    user_context: UserContext,
) -> Result<Vec<UserSummary>, OperationError> {
    state.services.users.list(&user_context).await
}

/// 切换当前用户（USR-005；架构 §9.3）：判题进行中 → `USER_SWITCH_BLOCKED`，当前上下文照常可用；
/// 成功返回带新 `sessionId` 的完整 `BootContext`，前端与 `SESSION_EXPIRED` 重引导共用一条路径。
#[tauri::command]
pub async fn switch_user(
    state: State<'_, AppState>,
    user_context: UserContext,
    user_id: String,
) -> Result<BootContext, OperationError> {
    application::switch_user(
        &state.services,
        &user_context,
        &user_id,
        env!("CARGO_PKG_VERSION"),
    )
    .await
}

/// 重命名档案（USR-006；架构 §8.1）：`userId` 与数据归属不变、会话不轮换；名称规则与建档共用。
#[tauri::command]
pub async fn rename_user(
    state: State<'_, AppState>,
    user_context: UserContext,
    user_id: String,
    display_name: String,
) -> Result<UserSummary, OperationError> {
    application::rename_user(&state.services, &user_context, &user_id, &display_name).await
}

/// 删除档案（USR-006；架构 §8.1）：前端二次确认后调用。只能删非当前档案且至少保留一个；
/// 判题进行中 → `USER_SWITCH_BLOCKED{judge-active}`（取消后可重试）。成功返回剩余档案。
#[tauri::command]
pub async fn delete_user(
    state: State<'_, AppState>,
    user_context: UserContext,
    user_id: String,
) -> Result<Vec<UserSummary>, OperationError> {
    application::delete_user(&state.services, &user_context, &user_id).await
}

/// 清空当前用户的学习进度（DAT-003/004）：前端二次确认后调用；同样返回带新 `sessionId` 的 `BootContext`。
#[tauri::command]
pub async fn clear_progress(
    state: State<'_, AppState>,
    user_context: UserContext,
) -> Result<BootContext, OperationError> {
    application::clear_progress(&state.services, &user_context, env!("CARGO_PKG_VERSION")).await
}

/// 第三方许可（INS-006）：内置工具链的许可清单；不可用时 `available = false`，不返回错误。
#[tauri::command]
pub async fn get_third_party_notices(
    state: State<'_, AppState>,
) -> Result<ThirdPartyNotices, OperationError> {
    Ok(third_party_notices(
        state.services.content.content_version(),
        env!("CARGO_PKG_VERSION"),
    ))
}

/// 按需取一条许可全文（INS-006、TBD-23；编译期内嵌的 `license-texts.json`）。组名不认识、包不在清单里、
/// 或该包没有收录全文都返回 `null`——前端显示「未收录」，永不返回错误。首次调用才解析内嵌文件，
/// 同步 `fn`、不进启动路径；参数借用 IPC 消息（`&str`），不另拷贝。
#[tauri::command]
pub fn get_license_text(group: &str, name: &str, version: &str) -> Option<LicenseText> {
    license_text(group, name, version)
}

/// 手动触发工具链 (b) 级完整性校验（INS-003、架构 §11.4）：进度经 `toolchain-status` 事件推送，
/// 返回最终状态；不带 `user_context`（与档案无关），任何失败都在 `state / detail` 里而不返回错误。
#[tauri::command]
pub async fn verify_toolchain(
    state: State<'_, AppState>,
    app_handle: AppHandle,
) -> Result<ToolchainStatus, OperationError> {
    Ok(
        application::verify_toolchain(&state.services, env!("CARGO_PKG_VERSION"), &|status| {
            events::emit_toolchain_status(&app_handle, status);
        })
        .await,
    )
}

/// 练习列表（PRB-001/002）：筛选项平铺为独立参数，全部可选；`null` 等于不筛。
#[tauri::command]
pub async fn list_problems(
    state: State<'_, AppState>,
    user_context: UserContext,
    unit_id: Option<String>,
    lesson_id: Option<String>,
    problem_type: Option<ProblemType>,
    difficulty: Option<Difficulty>,
    status: Option<CompletionFilter>,
) -> Result<Vec<ProblemListItem>, OperationError> {
    let filter = ProblemFilter {
        unit_id,
        lesson_id,
        problem_type,
        difficulty,
        status,
    };
    state.services.problems.list(&user_context, &filter).await
}

/// 题面（PRB-003/005）：隐藏用例与参考解答不在返回里（架构 §7.4）。
#[tauri::command]
pub async fn get_problem(
    state: State<'_, AppState>,
    user_context: UserContext,
    problem_id: String,
) -> Result<ProblemDetail, OperationError> {
    state
        .services
        .problems
        .get(&user_context, &problem_id)
        .await
}

/// 参考解答（RST-008）：前端先经二次确认再调用；这里不做完成状态变更。
#[tauri::command]
pub async fn get_solution(
    state: State<'_, AppState>,
    user_context: UserContext,
    problem_id: String,
) -> Result<Solution, OperationError> {
    tracing::info!(problem_id = %problem_id, "参考解答已请求");
    state
        .services
        .problems
        .solution(&user_context, &problem_id)
        .await
}

/// 学习路径（LRN-001～014）：整棵路径树 + 推荐项，全部由后端派生，前端只展示。
#[tauri::command]
pub async fn get_learning_path(
    state: State<'_, AppState>,
    user_context: UserContext,
) -> Result<LearningPath, OperationError> {
    state.services.learning.path(&user_context).await
}

/// 教程正文与目录（LRN-002/003）；已读状态与最近锚点一并返回。
#[tauri::command]
pub async fn get_tutorial(
    state: State<'_, AppState>,
    user_context: UserContext,
    tutorial_id: String,
) -> Result<TutorialDetail, OperationError> {
    state
        .services
        .tutorials
        .get(&user_context, &tutorial_id)
        .await
}

/// 阅读进度写入（LRN-004/010/011）：`readState=false` 且只带 `anchorId` 即「保存位置」；
/// `anchorId` 为 `null` 表示不改变已有位置。锚点不属于该教程 → `CONTENT_CORRUPT`，不写入。
#[tauri::command]
pub async fn update_tutorial_progress(
    state: State<'_, AppState>,
    user_context: UserContext,
    tutorial_id: String,
    read_state: bool,
    anchor_id: Option<String>,
) -> Result<TutorialProgressResult, OperationError> {
    let update = TutorialProgressUpdate {
        read_state,
        anchor_id,
    };
    state
        .services
        .tutorials
        .update_progress(&user_context, &tutorial_id, &update)
        .await
}

#[tauri::command]
pub async fn get_settings(
    state: State<'_, AppState>,
    user_context: UserContext,
) -> Result<UserSettings, OperationError> {
    state.services.settings.get(&user_context).await
}

/// 只接收白名单键（1(b) 只有 `fontSize`，范围 12–28 由后端校验）；`null` 等于不改。
#[tauri::command]
pub async fn set_settings(
    state: State<'_, AppState>,
    user_context: UserContext,
    font_size: Option<u32>,
) -> Result<UserSettings, OperationError> {
    let patch = SettingsPatch { font_size };
    state.services.settings.update(&user_context, &patch).await
}

#[tauri::command]
pub async fn load_code(
    state: State<'_, AppState>,
    user_context: UserContext,
    problem_id: String,
) -> Result<CodeSnapshot, OperationError> {
    state.services.code.load(&user_context, &problem_id).await
}

/// 回到模板（SAV-005）：与保存共用 `(userId, problemId)` 临界区，`generation` 为 If-Match 语义。
#[tauri::command]
pub async fn reset_code(
    state: State<'_, AppState>,
    user_context: UserContext,
    problem_id: String,
    generation: i64,
) -> Result<ResetCodeResult, OperationError> {
    let result = state
        .services
        .code
        .reset(&user_context, &problem_id, generation)
        .await?;
    tracing::info!(
        problem_id = %result.row.problem_id,
        generation = result.row.generation,
        "代码已重置为模板"
    );
    Ok(result)
}

#[tauri::command]
pub async fn save_code(
    state: State<'_, AppState>,
    user_context: UserContext,
    problem_id: String,
    source: String,
    generation: i64,
    revision: i64,
) -> Result<CodeRow, OperationError> {
    state
        .services
        .code
        .save(
            &user_context,
            &SaveCodeRequest {
                problem_id,
                source,
                generation,
                revision,
            },
        )
        .await
}

/// 参数保持平铺：Tauri 把 invoke 载荷的每个顶层键映射到一个命令参数（§8.3 的扁平形状），
/// 因此这里的参数个数由线上形状决定，不另行打包。
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn start_judge(
    app: AppHandle,
    state: State<'_, AppState>,
    user_context: UserContext,
    problem_id: String,
    mode: JudgeMode,
    source: String,
    generation: i64,
    revision: i64,
) -> Result<StartJudgeResult, OperationError> {
    let request = application::StartJudgeRequest {
        problem_id,
        mode,
        source,
        generation,
        revision,
    };
    let result = state
        .services
        .judges
        .start(&user_context, request, events::judge_sink(&app))
        .await?;
    tracing::info!(task_id = %result.task_id, mode = ?result.mode, "判题任务已受理");
    Ok(result)
}

#[tauri::command]
pub async fn cancel_judge(
    state: State<'_, AppState>,
    user_context: UserContext,
    task_id: String,
) -> Result<CancelOutcome, OperationError> {
    state.services.judges.cancel(&user_context, &task_id).await
}

#[tauri::command]
pub async fn get_current_judge(
    state: State<'_, AppState>,
    user_context: UserContext,
) -> Result<CurrentJudge, OperationError> {
    state.services.judges.current(&user_context).await
}

/// 题面与草稿（QUIZ-001/003/011）：返回里没有 `correct` / `explanation`，草稿只在内容版本一致时非空。
#[tauri::command]
pub async fn get_quiz(
    state: State<'_, AppState>,
    user_context: UserContext,
    quiz_id: String,
) -> Result<QuizView, OperationError> {
    state.services.quizzes.get(&user_context, &quiz_id).await
}

/// 提交测验（QUIZ-004～010）：`client_attempt_id` 是前端一次提交动作的幂等键；参数平铺（§8.3）。
#[tauri::command]
pub async fn submit_quiz(
    state: State<'_, AppState>,
    user_context: UserContext,
    quiz_id: String,
    client_attempt_id: String,
    answers: QuizAnswers,
) -> Result<QuizAttemptDetail, OperationError> {
    let request = SubmitQuizRequest {
        quiz_id,
        client_attempt_id,
        answers,
    };
    let detail = state
        .services
        .quizzes
        .submit(&user_context, &request)
        .await?;
    tracing::info!(
        attempt_id = %detail.attempt_id,
        score = detail.score,
        passed = detail.passed,
        "测验提交已受理"
    );
    Ok(detail)
}

/// 成绩历史（QUIZ-008）：跨内容版本、最新在前。
#[tauri::command]
pub async fn get_quiz_history(
    state: State<'_, AppState>,
    user_context: UserContext,
    quiz_id: String,
) -> Result<Vec<QuizAttemptSummary>, OperationError> {
    state
        .services
        .quizzes
        .history(&user_context, &quiz_id)
        .await
}

/// 按成绩 ID 取详情（QUIZ-006/008）：`None` 序列化为 `null`，表示不存在或不属于当前用户。
#[tauri::command]
pub async fn get_quiz_result(
    state: State<'_, AppState>,
    user_context: UserContext,
    attempt_id: String,
) -> Result<Option<QuizAttemptDetail>, OperationError> {
    state
        .services
        .quizzes
        .result(&user_context, &attempt_id)
        .await
}

/// 作答草稿（QUIZ-011）：前端去抖写；提交时在同一事务内消费。
#[tauri::command]
pub async fn save_quiz_draft(
    state: State<'_, AppState>,
    user_context: UserContext,
    quiz_id: String,
    answers: QuizAnswers,
) -> Result<(), OperationError> {
    state
        .services
        .quizzes
        .save_draft(&user_context, &quiz_id, &answers)
        .await
}

/// 按任务 ID 取判题结果（JDG-011）：`None` 序列化为 `null`，表示任务不存在或不属于当前用户。
#[tauri::command]
pub async fn get_judge_result(
    state: State<'_, AppState>,
    user_context: UserContext,
    task_id: String,
) -> Result<Option<JudgeResult>, OperationError> {
    state.services.judges.result(&user_context, &task_id).await
}

#[tauri::command]
pub async fn confirm_close(app: AppHandle, attempt_id: String) -> Result<(), OperationError> {
    window::confirm_close(&app, &attempt_id).await
}

#[tauri::command]
pub async fn cancel_close(
    app: AppHandle,
    attempt_id: String,
    reason: String,
) -> Result<(), OperationError> {
    window::cancel_close(&app, &attempt_id, &reason)
}

/// 前端启动打点只进日志（NFR-PERF-002 度量），不回传数据。
#[tauri::command]
pub fn report_startup(metrics: StartupMetrics) {
    let StartupMetrics {
        phase,
        elapsed_ms,
        detail,
    } = metrics;
    tracing::info!(
        phase = %phase,
        elapsed_ms,
        detail = ?detail,
        "前端启动打点"
    );
}
