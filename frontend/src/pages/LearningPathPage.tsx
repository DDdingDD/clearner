/**
 * 学习路径页（LRN-001～015；架构 §9.1）：整棵树与推荐项由后端派生，这里只展示与导航。
 *
 * - 推荐卡 `data-recommended-type / data-recommended-id`：按单元推进（LRN-014）；全部完成显示完成文案。
 *   推荐项落在测验时不可点（1c 接入），显示「后续版本提供」；
 * - 大单元 `section[data-unit-id][data-unit-status]` → 小单元 `li[data-lesson-id][data-lesson-status][data-tutorial-read]`
 *   （教程链接 `data-tutorial-id`）→ 综合练习 → 测验行 `.quiz-node[data-quiz-id][data-quiz-status]`；
 * - 用户可自由进入任一单元（LRN-005），推荐只是提示；
 * - 本页不得 import react-markdown / ProblemPanel（首屏体积，TBD-20）。
 */

import { useEffect, useMemo, useRef } from "react";
import { Link } from "react-router";

import { ProblemLink } from "../components/problem/ProblemLink";
import type {
  LessonStatus,
  LearningPath,
  ProblemListItem,
  QuizStatus,
  RecommendedItem,
  UnitNode,
  UnitStatus,
  UserContext,
} from "../gateways/types";
import { markStartup } from "../lib/marks";
import { ROUTES } from "../lib/routes";
import { useBootStore } from "../stores/bootStore";
import { useLearningStore } from "../stores/learningStore";

const STATUS_LABEL: Record<LessonStatus | UnitStatus, string> = {
  NOT_STARTED: "未开始",
  IN_PROGRESS: "进行中",
  COMPLETED: "已完成",
};
const QUIZ_LABEL: Record<QuizStatus, string> = { NOT_PASSED: "未通过", PASSED: "已通过" };
const RECOMMENDED_LABEL: Record<RecommendedItem["type"], string> = {
  LESSON: "小单元",
  COMPREHENSIVE_PROBLEM: "综合练习",
  QUIZ: "单元测验",
};
const QUIZ_COMING_SOON = "测验将在后续版本提供；可以先复习本单元的教程与练习。";

function StatusTag({ status }: { status: LessonStatus | UnitStatus }) {
  const className = status === "COMPLETED" ? "tag tag-ok" : status === "IN_PROGRESS" ? "tag tag-info" : "tag";
  return <span className={className}>{STATUS_LABEL[status]}</span>;
}

function recommendedId(item: RecommendedItem): string {
  if (item.type === "LESSON") {
    return item.lessonId;
  }
  if (item.type === "COMPREHENSIVE_PROBLEM") {
    return item.problemId;
  }
  return item.quizId;
}

interface Recommendation {
  title: string;
  /** 不可点（测验）时为 null。 */
  to: string | null;
  hint: string | null;
}

/** 在树里找到推荐项：小单元优先去读教程，已读则去第一道未完成练习。 */
function resolveRecommendation(path: LearningPath, item: RecommendedItem): Recommendation | null {
  for (const unit of path.units) {
    if (item.type === "QUIZ") {
      if (unit.quiz.quizId === item.quizId) {
        return { title: unit.quiz.title, to: null, hint: QUIZ_COMING_SOON };
      }
      continue;
    }
    if (item.type === "COMPREHENSIVE_PROBLEM") {
      const problem = unit.comprehensiveProblems.find((candidate) => candidate.problemId === item.problemId);
      if (problem) {
        return { title: problem.title, to: ROUTES.problem(problem.problemId), hint: null };
      }
      continue;
    }
    const lesson = unit.lessons.find((candidate) => candidate.lessonId === item.lessonId);
    if (lesson) {
      const nextProblem = lesson.tutorial.read ? lesson.problems.find((problem) => !problem.completed) : undefined;
      if (nextProblem) {
        return { title: `${lesson.title} · ${nextProblem.title}`, to: ROUTES.problem(nextProblem.problemId), hint: null };
      }
      return { title: `${lesson.title} · 教程`, to: ROUTES.tutorial(lesson.tutorial.tutorialId), hint: null };
    }
  }
  return null;
}

function ComprehensiveProblems({ problems }: { problems: ProblemListItem[] }) {
  if (problems.length === 0) {
    return null;
  }
  return (
    <div className="unit-problems">
      <h3 className="muted">综合练习</h3>
      <ul className="problem-items">
        {problems.map((problem) => (
          <li key={problem.problemId} className="problem-item">
            <ProblemLink problem={problem} />
          </li>
        ))}
      </ul>
    </div>
  );
}

function UnitSection({ unit }: { unit: UnitNode }) {
  const done = unit.lessons.filter((lesson) => lesson.status === "COMPLETED").length;
  const quiz = unit.quiz;
  return (
    <section className="unit panel" data-unit-id={unit.unitId} data-unit-status={unit.status} aria-label={unit.title}>
      <header className="panel-header unit-header">
        <h2>{unit.title}</h2>
        <StatusTag status={unit.status} />
        <span className="muted">小单元 {done} / {unit.lessons.length}</span>
      </header>
      {unit.summary ? <p className="muted unit-summary">{unit.summary}</p> : null}
      <ul className="lessons">
        {unit.lessons.map((lesson) => (
          <li
            key={lesson.lessonId}
            className="lesson"
            data-lesson-id={lesson.lessonId}
            data-lesson-status={lesson.status}
            data-tutorial-read={lesson.tutorial.read ? "true" : "false"}
          >
            <div className="lesson-head">
              <span className="lesson-title">{lesson.title}</span>
              <StatusTag status={lesson.status} />
            </div>
            <ul className="lesson-items">
              <li>
                <Link
                  to={ROUTES.tutorial(lesson.tutorial.tutorialId)}
                  className="tutorial-link"
                  data-tutorial-id={lesson.tutorial.tutorialId}
                >
                  <span className="problem-title">{lesson.tutorial.title}</span>
                  <span className="muted problem-meta">
                    教程 · 约 {lesson.tutorial.readingMinutes} 分钟 · {lesson.tutorial.read ? "已读" : "未读"}
                    {lesson.tutorial.lastAnchor ? " · 可续读" : ""}
                  </span>
                  {lesson.tutorial.read ? <span className="tag tag-ok">已读</span> : null}
                </Link>
              </li>
              {lesson.problems.map((problem) => (
                <li key={problem.problemId}>
                  <ProblemLink problem={problem} />
                </li>
              ))}
            </ul>
          </li>
        ))}
      </ul>
      <ComprehensiveProblems problems={unit.comprehensiveProblems} />
      <div
        className="quiz-node"
        data-quiz-id={quiz.quizId}
        data-quiz-status={quiz.status}
        aria-disabled="true"
        title={QUIZ_COMING_SOON}
      >
        <span className="problem-title">单元测验：{quiz.title}</span>
        <span className="muted problem-meta">
          满分 {quiz.totalScore} · 及格 {quiz.passingScore}
          {quiz.lastScore !== null ? ` · 最近 ${quiz.lastScore}` : ""}
          {quiz.bestScore !== null ? ` · 最好 ${quiz.bestScore}` : ""}
        </span>
        <span className={quiz.status === "PASSED" ? "tag tag-ok" : "tag"}>{QUIZ_LABEL[quiz.status]}</span>
        <span className="muted">后续版本提供</span>
      </div>
    </section>
  );
}

export function LearningPathPage() {
  const context = useBootStore((state) => state.context);
  const userContext = useMemo<UserContext | null>(
    () => (context?.user ? { userId: context.user.userId, sessionId: context.sessionId } : null),
    [context],
  );
  const path = useLearningStore((state) => state.path);
  const status = useLearningStore((state) => state.status);
  const refreshing = useLearningStore((state) => state.refreshing);
  const error = useLearningStore((state) => state.error);
  const load = useLearningStore((state) => state.load);

  useEffect(() => {
    if (userContext) {
      void load(userContext);
    }
  }, [userContext, load]);

  // 冷启动终点之一：学习路径首屏就绪（NFR-PERF-002）；只报一次，刷新不报。
  const reported = useRef(false);
  useEffect(() => {
    if (path && !reported.current) {
      reported.current = true;
      markStartup("learning-path-ready", `${path.units.length} 单元`);
    }
  }, [path]);

  const recommendation = path?.recommendedItem && path ? resolveRecommendation(path, path.recommendedItem) : null;
  const lessonsDone = path?.units.reduce((sum, unit) => sum + unit.lessons.filter((l) => l.status === "COMPLETED").length, 0) ?? 0;
  const lessonsTotal = path?.units.reduce((sum, unit) => sum + unit.lessons.length, 0) ?? 0;

  return (
    <main className="learning-path" data-route="learning-path">
      <header className="list-header">
        <h1>学习路径</h1>
        {path ? <span className="muted">已完成小单元 {lessonsDone} / {lessonsTotal}</span> : null}
        <span className="spacer" />
        {refreshing ? <span className="muted" role="status">正在刷新…</span> : null}
      </header>

      {error ? (
        <div className="error" role="alert">
          学习路径载入失败：{error.message}
          {status === "failed" ? (
            <>
              {" "}
              <button
                type="button"
                className="link"
                onClick={() => {
                  if (userContext) {
                    void load(userContext);
                  }
                }}
              >
                重试
              </button>
            </>
          ) : null}
        </div>
      ) : null}
      {status === "loading" && !path ? <div className="muted list-status">正在载入学习路径…</div> : null}

      {path ? (
        <>
          <section
            className="recommended"
            data-recommended-type={path.recommendedItem ? path.recommendedItem.type : "NONE"}
            data-recommended-id={path.recommendedItem ? recommendedId(path.recommendedItem) : undefined}
            data-all-completed={path.allCompleted ? "true" : "false"}
            aria-label="推荐下一步"
          >
            <span className="recommended-label">推荐下一步</span>
            {path.recommendedItem === null ? (
              <span>全部大单元已完成。可以到练习列表复习，或等后续内容更新。</span>
            ) : recommendation ? (
              <>
                <span className="tag">{RECOMMENDED_LABEL[path.recommendedItem.type]}</span>
                {recommendation.to ? (
                  <Link to={recommendation.to} className="recommended-target">{recommendation.title}</Link>
                ) : (
                  <span className="recommended-target">{recommendation.title}</span>
                )}
                {recommendation.hint ? <span className="muted">{recommendation.hint}</span> : null}
              </>
            ) : (
              <span className="muted">推荐项暂不可用</span>
            )}
          </section>

          <div className="units">
            {path.units.map((unit) => (
              <UnitSection key={unit.unitId} unit={unit} />
            ))}
          </div>
        </>
      ) : null}
    </main>
  );
}
