/**
 * 测验页（QUIZ-001～011；架构 §7.1 #6、§9.1）：作答 / 结果 / 成绩历史在一页里。
 *
 * - `get_quiz` 与 `get_quiz_history` 并行；题干、选项与解析是 Markdown（react-markdown，路由懒加载分包）；
 * - 作答态 `[data-quiz-state="answering"]`：`fieldset[data-question-id]` → `input[data-option-id]`，
 *   单选 / 判断用 radio、多选用 checkbox；`button[data-quiz-submit]` 至少答 1 题才可用；
 * - 结果态 `[data-quiz-state="result"]`：`data-quiz-score / -total / -passed`，逐题 `data-correct`。
 *   正确答案与解析只在提交后出现（QUIZ-003/006），页面上没有任何「提交前可读到答案」的路径；
 * - 历史侧栏常驻：`li[data-attempt-id]` 点击 → `get_quiz_result` 进入结果态（QUIZ-008）；
 * - 草稿（QUIZ-011）：作答去抖写，卸载与关闭握手各 flush 一次，提交时由后端消费。
 */

import { useEffect, useMemo, useRef } from "react";
import ReactMarkdown from "react-markdown";
import { Link, useParams } from "react-router";
import remarkGfm from "remark-gfm";

import { MarkdownLink } from "../components/markdown/MarkdownLink";
import type { QuizAttemptDetail, QuizQuestion, QuizView, UserContext } from "../gateways/types";
import { formatDateTime } from "../lib/format";
import { markStartup } from "../lib/marks";
import {
  answeredCount,
  canSubmit,
  selectedOf,
  sortedSelection,
  toggleOption,
} from "../lib/quiz-view";
import { ROUTES } from "../lib/routes";
import { useBootStore } from "../stores/bootStore";
import { useQuizStore } from "../stores/quizStore";
import { useSaveStore } from "../stores/saveStore";

function Markdown({ text, className }: { text: string; className?: string }) {
  const classes = ["markdown", className].filter(Boolean).join(" ");
  return (
    <div className={classes}>
      <ReactMarkdown remarkPlugins={[remarkGfm]} components={{ a: MarkdownLink }}>
        {text}
      </ReactMarkdown>
    </div>
  );
}

function QuestionText({ text, points, index }: { text: string; points: number; index: number }) {
  return (
    <div className="question-text">
      <span className="question-number">{index + 1}.</span>
      <Markdown text={text} />
      <span className="muted question-points">（{points} 分）</span>
    </div>
  );
}

function QuizForm({
  view,
  answers,
  submitting,
  onAnswer,
  onSubmit,
}: {
  view: QuizView;
  answers: Record<string, string[]>;
  submitting: boolean;
  onAnswer: (question: QuizQuestion, optionId: string) => void;
  onSubmit: () => void;
}) {
  const answered = answeredCount(answers, view.questions);
  return (
    <form
      className="quiz-form"
      aria-label="作答"
      onSubmit={(event) => {
        event.preventDefault();
        onSubmit();
      }}
    >
      <ol className="quiz-questions">
        {view.questions.map((question, index) => {
          const selected = selectedOf(answers, question.questionId);
          return (
            <li key={question.questionId}>
              <fieldset
                className="panel quiz-question"
                data-question-id={question.questionId}
                data-kind={question.kind}
                disabled={submitting}
              >
                <QuestionText text={question.text} points={question.points} index={index} />
                <div className="quiz-options">
                  {question.options.map((option) => (
                    <label key={option.id} className="quiz-option">
                      <input
                        type={question.kind === "MULTIPLE_CHOICE" ? "checkbox" : "radio"}
                        name={question.questionId}
                        data-option-id={option.id}
                        checked={selected.includes(option.id)}
                        onChange={() => onAnswer(question, option.id)}
                      />
                      <span className="option-id">{option.id}.</span>
                      <Markdown text={option.text} className="option-text" />
                    </label>
                  ))}
                </div>
              </fieldset>
            </li>
          );
        })}
      </ol>
      <div className="quiz-actions">
        <span className="muted" data-answered-count={answered}>
          已答 {answered} / {view.questions.length}
        </span>
        <button
          type="submit"
          className="primary"
          data-quiz-submit
          disabled={!canSubmit(answers, view.questions, submitting)}
        >
          {submitting ? "正在提交…" : "提交"}
        </button>
      </div>
    </form>
  );
}

function QuizResult({
  view,
  result,
  onRetake,
}: {
  view: QuizView;
  result: QuizAttemptDetail;
  onRetake: () => void;
}) {
  const textOf = (questionId: string): string =>
    view.questions.find((question) => question.questionId === questionId)?.text ?? "（题目已不在当前内容版本中）";
  return (
    <section className="panel quiz-result" aria-label="测验结果">
      <header className="panel-header">
        <h2 data-quiz-verdict>{result.passed ? "通过" : "未通过"}</h2>
        <span className={`status ${result.passed ? "status-ok" : "status-fail"}`}>
          <strong data-quiz-score>{result.score}</strong> / <span data-quiz-total>{result.totalScore}</span>
        </span>
        <span className="muted">
          及格 {result.passingScore} 分 · {formatDateTime(result.submittedAt)} · 内容版本 {result.contentVersion}
        </span>
        <span className="spacer" />
        <button type="button" data-quiz-retake onClick={onRetake}>
          再测一次
        </button>
      </header>
      {result.contentVersion !== view.contentVersion ? (
        <div className="notice" role="status">
          这份成绩来自内容版本 {result.contentVersion}，题目可能已更新；下面的题干按当前版本显示。
        </div>
      ) : null}
      <ol className="quiz-outcomes">
        {result.questions.map((outcome, index) => {
          const correct = outcome.earned === outcome.points;
          return (
            <li key={outcome.questionId}>
              <fieldset
                className="quiz-outcome"
                data-question-id={outcome.questionId}
                data-correct={correct ? "true" : "false"}
              >
                <QuestionText text={textOf(outcome.questionId)} points={outcome.points} index={index} />
                <div className="outcome-summary">
                  <span className={correct ? "tag tag-ok" : "tag tag-fail"}>{outcome.earned} / {outcome.points} 分</span>
                  <span>你的答案：{outcome.selected.length > 0 ? sortedSelection(outcome.selected).join("、") : "未作答"}</span>
                  <span>正确答案：{sortedSelection(outcome.correct).join("、")}</span>
                </div>
                {outcome.explanation ? (
                  <div className="outcome-explanation">
                    <span className="label">解析</span>
                    <Markdown text={outcome.explanation} />
                  </div>
                ) : null}
              </fieldset>
            </li>
          );
        })}
      </ol>
    </section>
  );
}

export function QuizPage() {
  const { quizId = "" } = useParams<"quizId">();
  const context = useBootStore((state) => state.context);
  const userContext = useMemo<UserContext | null>(
    () => (context?.user ? { userId: context.user.userId, sessionId: context.sessionId } : null),
    [context],
  );
  const entry = useQuizStore((state) => state.quizzes[quizId]);
  const load = useQuizStore((state) => state.load);
  const setAnswers = useQuizStore((state) => state.setAnswers);
  const submit = useQuizStore((state) => state.submit);
  const openResult = useQuizStore((state) => state.openResult);
  const retake = useQuizStore((state) => state.retake);

  useEffect(() => {
    if (userContext) {
      void load(userContext, quizId);
    }
  }, [userContext, quizId, load]);

  // 草稿（QUIZ-011）：关闭握手经刷盘钩子把去抖中的作答送出去；卸载时也 flush 一次。
  // 写失败不阻止关闭（草稿不是必须保全的内容），错误留在条目里。
  useEffect(() =>
    useSaveStore.getState().registerFlushHook(async () => {
      if (userContext) {
        await useQuizStore.getState().flushDraft(userContext, quizId);
      }
    }), [userContext, quizId]);
  const latestContext = useRef(userContext);
  useEffect(() => {
    latestContext.current = userContext;
  }, [userContext]);
  useEffect(
    () => () => {
      const ctx = latestContext.current;
      if (ctx) {
        void useQuizStore.getState().flushDraft(ctx, quizId);
      }
    },
    [quizId],
  );

  // 冷启动终点之一（NFR-PERF-002）：测验页首次就绪；只报一次。
  const readyReported = useRef<string | null>(null);
  const status = entry?.status ?? "idle";
  useEffect(() => {
    if (status === "ready" && readyReported.current !== quizId) {
      readyReported.current = quizId;
      markStartup("quiz-ready", quizId);
    }
  }, [status, quizId]);

  const view = entry?.view ?? null;
  const phase = entry?.phase ?? "answering";
  const answers = entry?.answers ?? {};
  const result = entry?.result ?? null;
  const resultStatus = entry?.resultStatus ?? "idle";
  const history = entry?.history ?? [];
  const historyStatus = entry?.historyStatus ?? "idle";
  const submitting = entry?.submitting ?? false;

  const answer = (question: QuizQuestion, optionId: string) => {
    if (userContext) {
      setAnswers(userContext, quizId, toggleOption(answers, question, optionId));
    }
  };

  return (
    <main
      className="quiz-page"
      data-route="quiz"
      data-quiz-id={quizId}
      data-quiz-state={view ? phase : "loading"}
      data-quiz-score={result?.score}
      data-quiz-total={result?.totalScore}
      data-quiz-passed={result?.passed}
      data-quiz-history-count={history.length}
    >
      <div className="quiz-toolbar">
        <Link to={ROUTES.home} className="link">← 学习路径</Link>
        <h1 className="quiz-title">{view?.title ?? "单元测验"}</h1>
        {view ? (
          <span className="muted">
            满分 {view.totalScore} · 及格 {view.passingScore} · 内容版本 {view.contentVersion}
          </span>
        ) : null}
        <span className="spacer" />
        {entry?.draftSaving ? <span className="muted" role="status">正在保存草稿…</span> : null}
      </div>

      {status === "failed" ? (
        <div className="error" role="alert">
          测验载入失败：{entry?.error?.message}
          {entry?.error?.code === "CONTENT_NOT_FOUND" ? (
            <>
              {" "}
              <Link to={ROUTES.home} className="link">返回学习路径</Link>
            </>
          ) : (
            <>
              {" "}
              <button
                type="button"
                className="link"
                onClick={() => {
                  if (userContext) {
                    void load(userContext, quizId);
                  }
                }}
              >
                重试
              </button>
            </>
          )}
        </div>
      ) : null}
      {entry?.submitError ? (
        <div className="error sticky" role="alert" data-quiz-submit-error={entry.submitError.code}>
          提交失败：{entry.submitError.message}
          {entry.submitError.code === "QUIZ_ATTEMPT_CONFLICT" ? "（这次提交与已记录的成绩不一致，请重新提交）" : ""}
          {entry.submitError.code === "QUIZ_CONTENT_INVALID" ? "（作答与当前题目不一致，请检查后重新提交）" : ""}
        </div>
      ) : null}
      {entry?.draftError ? (
        <div className="error" role="alert">草稿保存失败：{entry.draftError.message}（作答仍在本地，可继续提交）</div>
      ) : null}
      {status === "loading" && !view ? <div className="muted list-status">正在载入测验…</div> : null}

      {view ? (
        <div className="quiz-grid">
          <div className="quiz-main">
            {view.instructions ? (
              <section className="panel quiz-instructions" aria-label="答题说明">
                <Markdown text={view.instructions} />
              </section>
            ) : null}
            {phase === "result" ? (
              resultStatus === "loading" ? (
                <section className="panel muted">正在载入成绩…</section>
              ) : result ? (
                <QuizResult view={view} result={result} onRetake={() => retake(quizId)} />
              ) : (
                <section className="panel quiz-result-missing">
                  <div className="error" role="alert">{entry?.resultError?.message ?? "成绩不可用"}</div>
                  <button type="button" className="link" onClick={() => retake(quizId)}>
                    回到作答
                  </button>
                </section>
              )
            ) : (
              <QuizForm
                view={view}
                answers={answers}
                submitting={submitting}
                onAnswer={answer}
                onSubmit={() => {
                  if (userContext) {
                    void submit(userContext, quizId);
                  }
                }}
              />
            )}
          </div>

          <aside className="panel quiz-history" aria-label="成绩历史">
            <header className="panel-header">
              <h2>成绩历史</h2>
            </header>
            {historyStatus === "failed" ? (
              <div className="error" role="alert">
                成绩历史载入失败
                {userContext ? (
                  <>
                    {" "}
                    <button type="button" className="link" onClick={() => void load(userContext, quizId)}>
                      重试
                    </button>
                  </>
                ) : null}
              </div>
            ) : null}
            {historyStatus === "ready" && history.length === 0 ? (
              <p className="muted quiz-history-empty">还没有成绩。提交后这里会列出每一次尝试。</p>
            ) : null}
            <ul className="attempt-list">
              {history.map((item) => {
                const current = result?.attemptId === item.attemptId;
                return (
                  <li
                    key={item.attemptId}
                    className="attempt-item"
                    data-attempt-id={item.attemptId}
                    data-attempt-current={current ? "true" : "false"}
                  >
                    <button
                      type="button"
                      className="attempt-button"
                      {...(current ? { "aria-current": "true" } : {})}
                      disabled={resultStatus === "loading"}
                      onClick={() => {
                        if (userContext) {
                          void openResult(userContext, quizId, item.attemptId);
                        }
                      }}
                    >
                      <span className={item.passed ? "tag tag-ok" : "tag"}>{item.passed ? "通过" : "未通过"}</span>
                      <span className="attempt-score">{item.score} / {item.totalScore}</span>
                      <span className="muted">
                        {formatDateTime(item.submittedAt)}
                        {item.contentVersion !== view.contentVersion ? " · 旧版本" : ""}
                      </span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </aside>
        </div>
      ) : null}
    </main>
  );
}
