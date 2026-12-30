/**
 * 测验页的纯逻辑（QUIZ-004/009/011）：作答切换、已答统计、草稿过滤。无 DOM、无 store，
 * Vitest 在 node 环境直接覆盖。
 *
 * - 单选 / 判断：点选即替换（单选语义，不可取消）；多选：切换且不重复；
 * - 全部返回新对象：store 以引用变化触发订阅；
 * - `canSubmit` 是「至少答 1 题」的前端一半，后端对全空作答仍接受并判 0 分。
 */

import type { QuizAnswers, QuizQuestion } from "../gateways/types";

function withSelection(answers: QuizAnswers, questionId: string, selection: string[]): QuizAnswers {
  const next = { ...answers };
  // 没有选中项时整键删掉：草稿与提交都不带空数组（与后端 canonical 形状一致）。
  if (selection.length === 0) {
    delete next[questionId];
  } else {
    next[questionId] = selection;
  }
  return next;
}

export function selectedOf(answers: QuizAnswers, questionId: string): readonly string[] {
  return answers[questionId] ?? [];
}

export function toggleOption(answers: QuizAnswers, question: QuizQuestion, optionId: string): QuizAnswers {
  const current = selectedOf(answers, question.questionId);
  if (question.kind === "MULTIPLE_CHOICE") {
    const next = current.includes(optionId)
      ? current.filter((id) => id !== optionId)
      : [...current, optionId];
    return withSelection(answers, question.questionId, next);
  }
  return withSelection(answers, question.questionId, [optionId]);
}

export function isAnswered(answers: QuizAnswers, questionId: string): boolean {
  return selectedOf(answers, questionId).length > 0;
}

export function answeredCount(answers: QuizAnswers, questions: readonly QuizQuestion[]): number {
  return questions.filter((question) => isAnswered(answers, question.questionId)).length;
}

/** 提交条件：没有在途提交，且至少答了 1 题。 */
export function canSubmit(answers: QuizAnswers, questions: readonly QuizQuestion[], busy: boolean): boolean {
  return !busy && answeredCount(answers, questions) > 0;
}

/**
 * 只保留当前题目集合里、选项确实存在的作答：恢复的草稿与内容版本一致时不会命中，
 * 这里是对旧版本残留或异常数据的兜底，避免提交被后端以 QUIZ_CONTENT_INVALID 拒绝。
 */
export function sanitizeAnswers(answers: QuizAnswers, questions: readonly QuizQuestion[]): QuizAnswers {
  const next: QuizAnswers = {};
  for (const question of questions) {
    const valid = new Set(question.options.map((option) => option.id));
    const kept = (answers[question.questionId] ?? []).filter((id) => valid.has(id));
    const first = kept.at(0);
    if (first === undefined) {
      continue;
    }
    // 单选 / 判断只可能有一个：异常数据里多出来的选项丢弃。
    next[question.questionId] = question.kind === "MULTIPLE_CHOICE" ? kept : [first];
  }
  return next;
}

/** 多选按选项顺序展示（提交与比较都不依赖顺序）。 */
export function sortedSelection(selection: readonly string[]): string[] {
  return [...selection].sort();
}

export function formatScore(score: number, total: number): string {
  return `${score} / ${total}`;
}
