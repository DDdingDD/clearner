//! 两级判定优先级（SRS 7.6 判定要求 3、4；架构 10.6）。纯函数，不涉及 I/O。
//!
//! - 互斥分类硬优先级 `SYSTEM_ERROR > CANCELLED > CE / COMPILE_TIMEOUT > 运行态` 由 `JudgeService`
//!   的控制流保证（编译未成功不会进入运行阶段；系统错误/取消直接短路）。
//! - 本模块负责**运行态内部**的分类：
//!   - 限制事件（TLE/OLE/MLE）与 RE/WA 互斥：只要有限制事件，进程就是被执行器终止的，退出码不可信；
//!   - 限制事件之间按触发时间戳**先触发者优先**，相同/无法判定时按 `OLE > MLE > TLE`；
//!   - 进程自行结束时，退出码非零 → `RE` 优先于 `WA`（SRS 7.5：stdout 匹配但退出码非零仍为 RE）。

use crate::protocol::{CaseResult, CaseStatus, JudgeMode, LimitKind, OutputChannel, TaskStatus};

/// 执行器或判题服务记录的限制触发事件；`at_ms` 相对进程启动时刻。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitEvent {
    pub kind: LimitKind,
    pub at_ms: u64,
    /// 仅 OLE 使用：说明是 stdout 还是 stderr 触发上限（SRS 7.7）。
    pub channel: Option<OutputChannel>,
}

/// 单个用例的观测事实（执行器 + 判题服务共同给出）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseObservation {
    /// `None` 表示执行器无法给出可信退出码（例如被终止且未取到）。
    pub exit_code: Option<i32>,
    /// 规范化后的 stdout 是否与期望一致（SRS 7.5）。
    pub output_match: bool,
    pub limit_events: Vec<LimitEvent>,
}

/// 限制事件之间选胜者：`at_ms` 最小者；相同时 `OLE > MLE > TLE`（`LimitKind` 的派生顺序即该次序）。
pub fn select_limit_event(events: &[LimitEvent]) -> Option<&LimitEvent> {
    events.iter().min_by_key(|e| (e.at_ms, e.kind))
}

/// 运行态分类（SRS 7.6 判定要求 4）。
pub fn classify_case(observation: &CaseObservation) -> CaseStatus {
    if let Some(limit) = select_limit_event(&observation.limit_events) {
        return limit.kind.case_status();
    }
    match observation.exit_code {
        Some(0) if observation.output_match => CaseStatus::Passed,
        Some(0) => CaseStatus::Wa,
        // 非零退出码 → RE；没有退出码也没有限制事件只可能是执行器异常，上层会按 SYSTEM_ERROR 处理，
        // 这里兜底同样记为 RE。
        Some(_) | None => CaseStatus::Re,
    }
}

/// 任务级聚合：首个失败用例的状态映射到任务级（SRS 7.6）；全部通过时 RUN ⇒ `PUBLIC_PASSED`，
/// SUBMIT ⇒ `AC`。空列表只会出现在内容损坏的情况，由调用方先行拦截；这里兜底为 `SYSTEM_ERROR`，
/// 绝不把「什么都没跑」当成 AC。
pub fn aggregate_task(results: &[CaseResult], mode: JudgeMode) -> TaskStatus {
    if results.is_empty() {
        return TaskStatus::SystemError;
    }
    results
        .iter()
        .find(|r| r.status.is_failure())
        .and_then(|r| TaskStatus::from_case_failure(r.status))
        .unwrap_or(match mode {
            JudgeMode::Submit => TaskStatus::Ac,
            JudgeMode::Run => TaskStatus::PublicPassed,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: LimitKind, at_ms: u64) -> LimitEvent {
        LimitEvent {
            kind,
            at_ms,
            channel: None,
        }
    }

    /// SRS 7.6 E06：限制事件之间先触发者优先。
    #[test]
    fn earliest_limit_event_wins() {
        let events = vec![ev(LimitKind::Tle, 2_000), ev(LimitKind::Ole, 1_500)];
        assert_eq!(select_limit_event(&events).unwrap().kind, LimitKind::Ole);
        let events = vec![ev(LimitKind::Ole, 900), ev(LimitKind::Mle, 850)];
        assert_eq!(select_limit_event(&events).unwrap().kind, LimitKind::Mle);
    }

    /// SRS 7.6 E07：时间戳相同则 OLE > MLE > TLE。
    #[test]
    fn tie_break_is_ole_mle_tle() {
        let events = vec![
            ev(LimitKind::Tle, 1_000),
            ev(LimitKind::Mle, 1_000),
            ev(LimitKind::Ole, 1_000),
        ];
        assert_eq!(select_limit_event(&events).unwrap().kind, LimitKind::Ole);
        assert_eq!(
            select_limit_event(&[ev(LimitKind::Tle, 5), ev(LimitKind::Mle, 5)])
                .unwrap()
                .kind,
            LimitKind::Mle
        );
        assert!(select_limit_event(&[]).is_none());
    }

    /// SRS 7.6 判定要求 4：限制事件与 RE/WA 互斥；退出码非零时 RE 优先于 WA。
    #[test]
    fn classify_case_priority() {
        // 限制事件存在：即使退出码非零、输出不匹配，也只看限制事件
        let s = classify_case(&CaseObservation {
            exit_code: Some(1),
            output_match: false,
            limit_events: vec![ev(LimitKind::Tle, 2_000)],
        });
        assert_eq!(s, CaseStatus::Tle);
        let s = classify_case(&CaseObservation {
            exit_code: None,
            output_match: true,
            limit_events: vec![ev(LimitKind::Ole, 300)],
        });
        assert_eq!(s, CaseStatus::Ole);

        // 正常退出 + 匹配 → PASSED
        assert_eq!(
            classify_case(&CaseObservation {
                exit_code: Some(0),
                output_match: true,
                limit_events: vec![]
            }),
            CaseStatus::Passed
        );
        // 正常退出 + 不匹配 → WA
        assert_eq!(
            classify_case(&CaseObservation {
                exit_code: Some(0),
                output_match: false,
                limit_events: vec![]
            }),
            CaseStatus::Wa
        );
        // 非零退出 + 匹配 → RE（SRS 7.5 比较示例最后一行）
        assert_eq!(
            classify_case(&CaseObservation {
                exit_code: Some(1),
                output_match: true,
                limit_events: vec![]
            }),
            CaseStatus::Re
        );
        assert_eq!(
            classify_case(&CaseObservation {
                exit_code: Some(crate::feedback::STATUS_ACCESS_VIOLATION),
                output_match: false,
                limit_events: vec![]
            }),
            CaseStatus::Re
        );
    }

    #[test]
    fn aggregate_maps_first_failure_and_all_pass() {
        let mk = |n: u32, s: CaseStatus| CaseResult {
            status: s,
            case_number: n,
            ..CaseResult::skipped(&crate::protocol::TestCase {
                number: n,
                is_public: true,
                input: String::new(),
                expected_stdout: String::new(),
            })
        };
        assert_eq!(
            aggregate_task(
                &[mk(1, CaseStatus::Passed), mk(2, CaseStatus::Passed)],
                JudgeMode::Run
            ),
            TaskStatus::PublicPassed
        );
        assert_eq!(
            aggregate_task(
                &[mk(1, CaseStatus::Passed), mk(2, CaseStatus::Passed)],
                JudgeMode::Submit
            ),
            TaskStatus::Ac
        );
        assert_eq!(
            aggregate_task(
                &[
                    mk(1, CaseStatus::Passed),
                    mk(2, CaseStatus::Wa),
                    mk(3, CaseStatus::Skipped)
                ],
                JudgeMode::Submit
            ),
            TaskStatus::Wa
        );
        assert_eq!(
            aggregate_task(
                &[mk(1, CaseStatus::Re), mk(2, CaseStatus::Skipped)],
                JudgeMode::Submit
            ),
            TaskStatus::Re
        );
        // SKIPPED 不算失败
        assert_eq!(
            aggregate_task(
                &[mk(1, CaseStatus::Passed), mk(2, CaseStatus::Skipped)],
                JudgeMode::Run
            ),
            TaskStatus::PublicPassed
        );
        assert_eq!(
            aggregate_task(&[], JudgeMode::Submit),
            TaskStatus::SystemError,
            "空结果不得判 AC"
        );
    }
}
