import { describe, expect, it } from "vitest";

import type { QuizAnswers, QuizQuestion } from "../gateways/types";
import { answeredCount, canSubmit, sanitizeAnswers, sortedSelection, toggleOption } from "./quiz-view";

const SINGLE: QuizQuestion = {
  questionId: "q1",
  kind: "SINGLE_CHOICE",
  text: "单选",
  options: [
    { id: "a", text: "甲" },
    { id: "b", text: "乙" },
  ],
  points: 10,
};
const MULTI: QuizQuestion = {
  questionId: "q2",
  kind: "MULTIPLE_CHOICE",
  text: "多选",
  options: [
    { id: "a", text: "甲" },
    { id: "b", text: "乙" },
    { id: "c", text: "丙" },
  ],
  points: 10,
};
const JUDGE: QuizQuestion = { ...SINGLE, questionId: "q3", kind: "TRUE_FALSE", options: [{ id: "t", text: "对" }, { id: "f", text: "错" }] };

describe("quiz-view", () => {
  it("单选 / 判断点选即替换且不可取消（QUIZ-004）", () => {
    const first = toggleOption({}, SINGLE, "a");
    expect(first).toEqual({ q1: ["a"] });
    const second = toggleOption(first, SINGLE, "b");
    expect(second).toEqual({ q1: ["b"] });
    expect(first).toEqual({ q1: ["a"] });
    expect(toggleOption({}, JUDGE, "t")).toEqual({ q3: ["t"] });
  });

  it("多选切换且不重复；全部取消时整键删掉", () => {
    let answers: QuizAnswers = toggleOption({}, MULTI, "b");
    answers = toggleOption(answers, MULTI, "a");
    expect(answers).toEqual({ q2: ["b", "a"] });
    answers = toggleOption(answers, MULTI, "a");
    expect(answers).toEqual({ q2: ["b"] });
    answers = toggleOption(answers, MULTI, "b");
    expect(answers).toEqual({});
    expect("q2" in answers).toBe(false);
    // 同一选项连点两次不产生重复项
    expect(toggleOption(toggleOption({}, MULTI, "c"), MULTI, "c")).toEqual({});
  });

  it("已答统计与提交条件：至少答 1 题、无在途提交", () => {
    const questions = [SINGLE, MULTI];
    expect(answeredCount({}, questions)).toBe(0);
    expect(canSubmit({}, questions, false)).toBe(false);
    expect(canSubmit({}, questions, true)).toBe(false);
    const partial = { q2: ["a"] };
    expect(answeredCount(partial, questions)).toBe(1);
    expect(canSubmit(partial, questions, false)).toBe(true);
    expect(canSubmit(partial, questions, true)).toBe(false);
    // 不在题目集合里的键不计
    expect(answeredCount({ nope: ["a"] }, questions)).toBe(0);
  });

  it("草稿过滤：丢掉未知题 / 未知选项，单选只留第一个", () => {
    const dirty: QuizAnswers = {
      q1: ["b", "a", "zzz"],
      q2: ["c", "c", "nope"],
      gone: ["a"],
    };
    expect(sanitizeAnswers(dirty, [SINGLE, MULTI])).toEqual({ q1: ["b"], q2: ["c", "c"] });
    expect(sanitizeAnswers({ q1: ["nope"] }, [SINGLE])).toEqual({});
    expect(sanitizeAnswers({}, [SINGLE])).toEqual({});
  });

  it("多选答案按选项顺序展示", () => {
    expect(sortedSelection(["c", "a", "b"])).toEqual(["a", "b", "c"]);
    expect(sortedSelection([])).toEqual([]);
  });
});
