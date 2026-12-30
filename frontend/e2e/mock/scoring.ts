/**
 * 测验评分：镜像 `quiz-core`（QUIZ-004/005/010）。单选 / 判断唯一；多选精确集合、顺序无关、无部分分；
 * 未答 = 0 分。答案引用与当前题目不一致 → `AnswerInvalid`（调用方映射成 `QUIZ_CONTENT_INVALID`）。
 */

import type { QuizAnswers, QuizQuestionOutcome } from "../../src/gateways/types";
import type { MockQuiz, MockQuizQuestion } from "./content";

export interface ScoreResult {
  score: number;
  totalScore: number;
  passingScore: number;
  passed: boolean;
  outcomes: QuizQuestionOutcome[];
}

export class AnswerInvalid extends Error {
  constructor(
    readonly field: string,
    readonly reason: string,
  ) {
    super(`${field}: ${reason}`);
  }
}

/** 与 `quiz_core::canonical_answers` 同义：题目 id 排序、每题选项排序去重后的紧凑 JSON。 */
export function canonicalAnswers(answers: QuizAnswers): string {
  return JSON.stringify(
    Object.entries(answers)
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
      .map(([questionId, selection]) => {
        const unique = [...new Set(selection)];
        unique.sort();
        return [questionId, unique];
      }),
  );
}

function validate(quiz: MockQuiz, answers: QuizAnswers): void {
  for (const [questionId, selection] of Object.entries(answers)) {
    const question = quiz.questions.find((candidate) => candidate.questionId === questionId);
    if (!question) {
      throw new AnswerInvalid(questionId, "unknown-question");
    }
    if (new Set(selection).size !== selection.length) {
      throw new AnswerInvalid(questionId, "duplicate-option");
    }
    for (const optionId of selection) {
      if (!question.options.some((option) => option.id === optionId)) {
        throw new AnswerInvalid(questionId, `unknown-option ${optionId}`);
      }
    }
    if (question.kind !== "MULTIPLE_CHOICE" && selection.length > 1) {
      throw new AnswerInvalid(questionId, "single-choice-with-multiple-options");
    }
  }
}

const sameSet = (a: readonly string[], b: readonly string[]): boolean => a.length === b.length && [...a].sort().every((id, index) => id === [...b].sort()[index]);

export function score(quiz: MockQuiz, answers: QuizAnswers): ScoreResult {
  validate(quiz, answers);
  const outcomes = quiz.questions.map((question: MockQuizQuestion): QuizQuestionOutcome => {
    const selected = [...(answers[question.questionId] ?? [])].sort();
    const earned = sameSet(selected, question.correct) ? question.points : 0;
    return {
      questionId: question.questionId,
      kind: question.kind,
      points: question.points,
      earned,
      selected,
      correct: [...question.correct].sort(),
      explanation: question.explanation,
    };
  });
  const totalScore = outcomes.reduce((sum, outcome) => sum + outcome.points, 0);
  const earned = outcomes.reduce((sum, outcome) => sum + outcome.earned, 0);
  return { score: earned, totalScore, passingScore: quiz.passingScore, passed: earned >= quiz.passingScore, outcomes };
}
