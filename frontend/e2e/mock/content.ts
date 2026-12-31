/**
 * E2E 用的最小内容模型（架构 §18.1）：MockGateway 的数据源。
 *
 * 不是内容包解析器——没有 Schema、不读磁盘，只是常量：两个大单元、两个小单元（各一篇教程、
 * 一到两道练习）、两道综合练习、两份测验。判题结果由源码里的标记决定（见 judge.ts），
 * 正确答案只存在于这个文件和 MockGateway 的内存里，永远不进发布产物（check:offline 扫哨兵）。
 */

import type { Difficulty, LicenseText, NoticeEntry, ProblemType, QuestionKind } from "../../src/gateways/types";

export const CONTENT_VERSION = "2026.12.1";
export const APP_VERSION = "0.1.0";

export interface MockCase {
  input: string;
  expected: string;
  isPublic: boolean;
}

export interface MockProblem {
  problemId: string;
  unitId: string;
  lessonId: string | null;
  problemType: ProblemType;
  difficulty: Difficulty;
  title: string;
  statement: string;
  template: string;
  solution: string;
  explanation: string;
  hints: string[];
  cases: MockCase[];
}

export interface MockHeading {
  level: number;
  text: string;
  anchor: string;
}

export interface MockTutorial {
  tutorialId: string;
  lessonId: string;
  unitId: string;
  title: string;
  readingMinutes: number;
  markdown: string;
  headings: MockHeading[];
}

export interface MockQuizQuestion {
  questionId: string;
  kind: QuestionKind;
  text: string;
  options: Array<{ id: string; text: string }>;
  points: number;
  /** 正确答案：`get_quiz` 的 DTO 不带它（QUIZ-003）。 */
  correct: string[];
  explanation: string;
}

export interface MockQuiz {
  quizId: string;
  unitId: string;
  title: string;
  instructions: string;
  passingScore: number;
  questions: MockQuizQuestion[];
}

export interface MockLesson {
  lessonId: string;
  title: string;
  tutorialId: string;
  problemIds: string[];
}

export interface MockUnit {
  unitId: string;
  title: string;
  summary: string;
  lessons: MockLesson[];
  comprehensiveProblemIds: string[];
  quizId: string;
}

// ------------------------------------------------------------------ 教程

const BASICS_MARKDOWN = [
  "C 程序从 `main` 函数开始执行。这一节只做一件事：把一句话打印到屏幕上，再把结果存进变量。",
  "",
  "## 第一个程序 {#first-program}",
  "",
  "```c runnable",
  "#include <stdio.h>",
  "",
  "int main(void) {",
  '    printf("Hello, C!\\n");',
  "    return 0;",
  "}",
  "```",
  "",
  "```input",
  "```",
  "",
  "```expected",
  "Hello, C!",
  "```",
  "",
  "`#include <stdio.h>` 让编译器知道 `printf` 的存在；`\\n` 表示换行。",
  "",
  "## 变量与类型 {#variables}",
  "",
  "整数用 `int`，小数用 `double`。变量必须先声明再使用：",
  "",
  "```c runnable",
  "#include <stdio.h>",
  "",
  "int main(void) {",
  "    int answer = 42;",
  '    printf("%d\\n", answer);',
  "    return 0;",
  "}",
  "```",
  "",
  "声明时可以同时赋初值；未赋初值的局部变量的值是不确定的，读取它是未定义行为。",
  "同一个 `int` 一般占 4 个字节，能表示大约 -21 亿到 21 亿；超出范围会溢出。",
  "",
  "## 用 printf 输出 {#printf}",
  "",
  "`%d` 输出 `int`，`%lf` 输出 `double`，格式串里的普通字符原样输出。更多说明见 [cppreference](https://en.cppreference.com/w/c/io/fprintf)。",
  "",
  "```c runnable",
  "#include <stdio.h>",
  "",
  "int main(void) {",
  "    int count = 3;",
  "    double ratio = 0.5;",
  '    printf("count=%d ratio=%lf\\n", count, ratio);',
  "    return 0;",
  "}",
  "```",
  "",
  "格式符与参数类型要一一对应：用 `%d` 输出 `double`、用 `%lf` 输出 `int` 都是未定义行为。",
  "",
  "## 注释与命名 {#comments}",
  "",
  "`//` 到行尾是注释，`/* … */` 之间也是注释；编译器忽略注释，它只给读代码的人看。",
  "",
  "```c",
  "/* 把摄氏度换算成华氏度 */",
  "double to_fahrenheit(double celsius) {",
  "    return celsius * 9 / 5 + 32;  // 先乘后除，减少截断误差",
  "}",
  "```",
  "",
  "变量名由字母、数字和下划线组成，不能以数字开头，也不能是 `int`、`return` 这样的关键字；",
  "习惯上用小写字母加下划线，例如 `max_score`。",
  "",
  "## 常见错误 {#common-mistakes}",
  "",
  "初学者最常遇到的几类问题：",
  "",
  "- 忘记语句末尾的分号；",
  "- 用 `printf` 却没有 `#include <stdio.h>`；",
  "- 格式符数量与参数数量不一致；",
  "- 把 `=`（赋值）当成 `==`（比较）。",
  "",
  "遇到编译错误时先看第一条诊断：后面的错误往往是由第一条引起的连锁反应。",
].join("\n");

const IF_ELSE_MARKDOWN = [
  "`if` 根据条件决定执行哪一段代码；`else` 在条件不成立时执行。",
  "",
  "## if 语句 {#if-statement}",
  "",
  "```c runnable",
  "#include <stdio.h>",
  "",
  "int main(void) {",
  "    int score = 60;",
  '    if (score >= 60) {',
  '        printf("及格\\n");',
  "    }",
  "    return 0;",
  "}",
  "```",
  "",
  "## else 与多分支 {#else-branches}",
  "",
  "`else if` 可以串起多个条件，从上到下只执行第一个成立的分支。",
].join("\n");

// ------------------------------------------------------------------ 练习

const INCLUDE = ["#include <stdio.h>", "", "int main(void) {"];

const HELLO_TEMPLATE = [...INCLUDE, "    /* 在这里输出 Hello, C! */", "    return 0;", "}", ""].join("\n");
const HELLO_SOLUTION = [...INCLUDE, '    printf("Hello, C!\\n");', "    return 0;", "}", ""].join("\n");

const SUM_TEMPLATE = [
  ...INCLUDE,
  "    int a = 0;",
  "    int b = 0;",
  "    /* 读入 a、b，输出 a + b */",
  "    return 0;",
  "}",
  "",
].join("\n");
const SUM_SOLUTION = [
  ...INCLUDE,
  "    int a = 0;",
  "    int b = 0;",
  '    scanf("%d %d", &a, &b);',
  '    printf("%d\\n", a + b);',
  "    return 0;",
  "}",
  "",
].join("\n");

const SUM_STATEMENT = [
  "读入两个整数 `a` 和 `b`（用空格隔开），输出它们的和。",
  "",
  "## 输入格式",
  "",
  "一行两个整数。",
  "",
  "## 输出格式",
  "",
  "一行一个整数：`a + b`。",
  "",
  "```sample-input",
  "1 2",
  "```",
  "",
  "```sample-expected",
  "3",
  "```",
  "",
  "```sample-input",
  "10 20",
  "```",
  "",
  "```sample-expected",
  "30",
  "```",
].join("\n");

const HELLO_STATEMENT = [
  "在屏幕上输出一行 `Hello, C!`。",
  "",
  "## 输出格式",
  "",
  "一行，内容恰为 `Hello, C!`。",
  "",
  "```sample-input",
  "```",
  "",
  "```sample-expected",
  "Hello, C!",
  "```",
].join("\n");

const CELSIUS_TEMPLATE = [
  ...INCLUDE,
  "    int c = 0;",
  "    /* 读入摄氏温度 c，输出华氏温度 c * 9 / 5 + 32 */",
  "    return 0;",
  "}",
  "",
].join("\n");
const CELSIUS_SOLUTION = [
  ...INCLUDE,
  "    int c = 0;",
  '    scanf("%d", &c);',
  '    printf("%d\\n", c * 9 / 5 + 32);',
  "    return 0;",
  "}",
  "",
].join("\n");
const CELSIUS_STATEMENT = [
  "读入一个整数摄氏温度 `c`，输出对应的华氏温度 `c * 9 / 5 + 32`（整数运算，先乘再除）。",
  "",
  "```sample-input",
  "0",
  "```",
  "",
  "```sample-expected",
  "32",
  "```",
].join("\n");

const MAX_TEMPLATE = [
  ...INCLUDE,
  "    int a = 0;",
  "    int b = 0;",
  "    /* 读入 a、b，输出较大的那个 */",
  "    return 0;",
  "}",
  "",
].join("\n");
const MAX_SOLUTION = [
  ...INCLUDE,
  "    int a = 0;",
  "    int b = 0;",
  '    scanf("%d %d", &a, &b);',
  '    printf("%d\\n", a > b ? a : b);',
  "    return 0;",
  "}",
  "",
].join("\n");

const GRADE_TEMPLATE = [
  ...INCLUDE,
  "    int score = 0;",
  "    /* 读入 score，输出等级：>= 90 A，>= 80 B，>= 70 C，>= 60 D，否则 F */",
  "    return 0;",
  "}",
  "",
].join("\n");
const GRADE_SOLUTION = [
  ...INCLUDE,
  "    int score = 0;",
  '    scanf("%d", &score);',
  '    if (score >= 90) {',
  '        printf("A\\n");',
  "    } else if (score >= 80) {",
  '        printf("B\\n");',
  "    } else if (score >= 70) {",
  '        printf("C\\n");',
  "    } else if (score >= 60) {",
  '        printf("D\\n");',
  "    } else {",
  '        printf("F\\n");',
  "    }",
  "    return 0;",
  "}",
  "",
].join("\n");

const cases = (pairs: Array<[string, string]>, publicCount: number): MockCase[] =>
  pairs.map(([input, expected], index) => ({ input, expected, isPublic: index < publicCount }));

export const PROBLEMS: MockProblem[] = [
  {
    problemId: "hello-c",
    unitId: "intro-c",
    lessonId: "intro-c-basics",
    problemType: "LESSON",
    difficulty: "INTRO",
    title: "你好，C",
    statement: HELLO_STATEMENT,
    template: HELLO_TEMPLATE,
    solution: HELLO_SOLUTION,
    explanation: "`printf` 的第一个参数是格式串；以 `\\n` 结尾让输出与期望一致。",
    hints: ["格式串里的 `\\n` 会输出一个换行。", "期望输出的末尾也有换行，所以 `printf(\"Hello, C!\\n\")` 即可。"],
    cases: cases([
      ["", "Hello, C!\n"],
      ["", "Hello, C!\n"],
      ["", "Hello, C!\n"],
    ], 1),
  },
  {
    problemId: "sum-two-numbers",
    unitId: "intro-c",
    lessonId: "intro-c-basics",
    problemType: "LESSON",
    difficulty: "INTRO",
    title: "两数之和",
    statement: SUM_STATEMENT,
    template: SUM_TEMPLATE,
    solution: SUM_SOLUTION,
    explanation: "`scanf` 用 `%d` 读整数，变量前要加 `&`；`a + b` 直接相加。",
    hints: ["先声明两个 `int` 变量。", "`scanf(\"%d %d\", &a, &b);` 一次读入两个整数。"],
    cases: cases([
      ["1 2\n", "3\n"],
      ["10 20\n", "30\n"],
      ["0 0\n", "0\n"],
      ["-5 5\n", "0\n"],
      ["1000000 1000000\n", "2000000\n"],
    ], 2),
  },
  {
    problemId: "celsius-to-fahrenheit",
    unitId: "intro-c",
    lessonId: null,
    problemType: "UNIT_COMPREHENSIVE",
    difficulty: "BASIC",
    title: "摄氏转华氏",
    statement: CELSIUS_STATEMENT,
    template: CELSIUS_TEMPLATE,
    solution: CELSIUS_SOLUTION,
    explanation: "整数除法向零取整，题目要求先乘 9 再除 5，与 `c * 9 / 5` 的求值顺序一致。",
    hints: ["华氏 = 摄氏 × 9 ÷ 5 + 32。", "`int` 运算先乘后除，直接写 `c * 9 / 5 + 32`。"],
    cases: cases([
      ["0\n", "32\n"],
      ["100\n", "212\n"],
      ["-40\n", "-40\n"],
      ["37\n", "98\n"],
      ["25\n", "77\n"],
    ], 2),
  },
  {
    problemId: "max-of-two",
    unitId: "control-flow",
    lessonId: "if-else",
    problemType: "LESSON",
    difficulty: "INTRO",
    title: "较大的数",
    statement: "读入两个整数，输出较大的那个；相等时输出任意一个。\n\n```sample-input\n3 5\n```\n\n```sample-expected\n5\n```",
    template: MAX_TEMPLATE,
    solution: MAX_SOLUTION,
    explanation: "`a > b ? a : b` 是条件表达式，`if / else` 写法同样正确。",
    hints: ["比较两个数有三种情况：大于、小于、等于。"],
    cases: cases([
      ["3 5\n", "5\n"],
      ["7 2\n", "7\n"],
      ["-1 -2\n", "-1\n"],
      ["0 0\n", "0\n"],
      ["9 9\n", "9\n"],
    ], 2),
  },
  {
    problemId: "grade-letter",
    unitId: "control-flow",
    lessonId: null,
    problemType: "UNIT_COMPREHENSIVE",
    difficulty: "BASIC",
    title: "成绩等级",
    statement: "读入一个 0–100 的整数 `score`，输出等级：`>= 90` 为 `A`，`>= 80` 为 `B`，`>= 70` 为 `C`，`>= 60` 为 `D`，否则 `F`。\n\n```sample-input\n95\n```\n\n```sample-expected\nA\n```\n\n```sample-input\n60\n```\n\n```sample-expected\nD\n```",
    template: GRADE_TEMPLATE,
    solution: GRADE_SOLUTION,
    explanation: "`else if` 从上到下只执行第一个成立的分支，所以条件按从高到低写即可。",
    hints: ["从高到低逐个判断，`else if` 串起来。"],
    cases: cases([
      ["95\n", "A\n"],
      ["60\n", "D\n"],
      ["82\n", "B\n"],
      ["73\n", "C\n"],
      ["59\n", "F\n"],
    ], 2),
  },
];

export const TUTORIALS: MockTutorial[] = [
  {
    tutorialId: "intro-c-basics",
    lessonId: "intro-c-basics",
    unitId: "intro-c",
    title: "变量与输出",
    readingMinutes: 8,
    markdown: BASICS_MARKDOWN,
    headings: [
      { level: 2, text: "第一个程序", anchor: "first-program" },
      { level: 2, text: "变量与类型", anchor: "variables" },
      { level: 2, text: "用 printf 输出", anchor: "printf" },
      { level: 2, text: "注释与命名", anchor: "comments" },
      { level: 2, text: "常见错误", anchor: "common-mistakes" },
    ],
  },
  {
    tutorialId: "if-else",
    lessonId: "if-else",
    unitId: "control-flow",
    title: "if 与 else",
    readingMinutes: 6,
    markdown: IF_ELSE_MARKDOWN,
    headings: [
      { level: 2, text: "if 语句", anchor: "if-statement" },
      { level: 2, text: "else 与多分支", anchor: "else-branches" },
    ],
  },
];

// ------------------------------------------------------------------ 测验

export const QUIZZES: MockQuiz[] = [
  {
    quizId: "intro-c-quiz",
    unitId: "intro-c",
    title: "C 入门测验",
    instructions: "共 3 题，满分 100 分，60 分及格。多选题须全部选对才得分；提交后可看解析，可再测一次。",
    passingScore: 60,
    questions: [
      {
        questionId: "q1",
        kind: "SINGLE_CHOICE",
        text: "C 程序的执行从哪个函数开始？",
        options: [
          { id: "A", text: "`main`" },
          { id: "B", text: "`start`" },
          { id: "C", text: "`init`" },
        ],
        points: 40,
        correct: ["A"],
        explanation: "C 程序从 `main` 函数开始执行，`start` / `init` 都是普通函数名。",
      },
      {
        questionId: "q2",
        kind: "MULTIPLE_CHOICE",
        text: "下列哪些是合法的 C 变量名？",
        options: [
          { id: "A", text: "`count`" },
          { id: "B", text: "`2nd`" },
          { id: "C", text: "`_temp`" },
          { id: "D", text: "`for`" },
        ],
        points: 40,
        correct: ["A", "C"],
        explanation: "标识符不能以数字开头（`2nd`），`for` 是关键字；下划线开头合法。",
      },
      {
        questionId: "q3",
        kind: "TRUE_FALSE",
        text: "`printf` 的格式符 `%d` 用于输出整数。",
        options: [
          { id: "T", text: "正确" },
          { id: "F", text: "错误" },
        ],
        points: 20,
        correct: ["T"],
        explanation: "`%d` 输出 `int`；`double` 用 `%lf`。",
      },
    ],
  },
  {
    quizId: "control-flow-quiz",
    unitId: "control-flow",
    title: "分支与循环测验",
    instructions: "共 2 题，满分 100 分，60 分及格。",
    passingScore: 60,
    questions: [
      {
        questionId: "q1",
        kind: "SINGLE_CHOICE",
        text: "`else if` 的执行规则是？",
        options: [
          { id: "A", text: "从上到下执行第一个成立的分支" },
          { id: "B", text: "所有成立的分支都执行" },
        ],
        points: 60,
        correct: ["A"],
        explanation: "`else if` 链只执行第一个成立的分支。",
      },
      {
        questionId: "q2",
        kind: "TRUE_FALSE",
        text: "`if` 的条件表达式必须用圆括号括起来。",
        options: [
          { id: "T", text: "正确" },
          { id: "F", text: "错误" },
        ],
        points: 40,
        correct: ["T"],
        explanation: "`if (cond)` 的圆括号是语法要求。",
      },
    ],
  },
];

export const UNITS: MockUnit[] = [
  {
    unitId: "intro-c",
    title: "C 入门",
    summary: "第一个程序、变量与输出。",
    lessons: [{ lessonId: "intro-c-basics", title: "变量与输出", tutorialId: "intro-c-basics", problemIds: ["hello-c", "sum-two-numbers"] }],
    comprehensiveProblemIds: ["celsius-to-fahrenheit"],
    quizId: "intro-c-quiz",
  },
  {
    unitId: "control-flow",
    title: "分支与循环",
    summary: "用条件与循环控制程序流程。",
    lessons: [{ lessonId: "if-else", title: "if 与 else", tutorialId: "if-else", problemIds: ["max-of-two"] }],
    comprehensiveProblemIds: ["grade-letter"],
    quizId: "control-flow-quiz",
  },
];

export function findProblem(problemId: string): MockProblem | undefined {
  return PROBLEMS.find((problem) => problem.problemId === problemId);
}

export function findQuiz(quizId: string): MockQuiz | undefined {
  return QUIZZES.find((quiz) => quiz.quizId === quizId);
}

export function findTutorial(tutorialId: string): MockTutorial | undefined {
  return TUTORIALS.find((tutorial) => tutorial.tutorialId === tutorialId);
}

export function quizTotalScore(quiz: MockQuiz): number {
  return quiz.questions.reduce((sum, question) => sum + question.points, 0);
}

/** 许可全文样文（相当于工具链目录旁的 licenses.txt）：只用于 E2E 验证设置页能渲染 `<pre>`，不是真实的许可。 */
export const NOTICES_TEXT = [
  "MinGW-w64 UCRT 工具链 第三方许可（E2E 样文）",
  "",
  "gcc 15.x                         GPL-3.0-or-later WITH GCC-exception-3.1  https://gcc.gnu.org/",
  "binutils 2.xx                    GPL-3.0-or-later                       https://www.gnu.org/software/binutils/",
  "mingw-w64-crt                    ZPL-2.1 OR MIT                         https://mingw-w64.org/",
].join("\n");

function noticeEntry(name: string, version: string, license: string | null, source: string, extra: Partial<Pick<NoticeEntry, "licenseFile" | "repository">> = {}): NoticeEntry {
  return { name, version, license, source, licenseFile: null, repository: null, ...extra };
}

/**
 * 结构化许可清单样例（与 gen-notices 的条目同形，INS-006）：rust 组 53 条，超过页面的 50 条折叠阈值，
 * 用来测「显示全部」；npm 组含一条 `license = null`（页面显示「许可证未知」）；webview2 组一条（阶段 2b）。
 */
export const NOTICES_ENTRIES = {
  toolchain: [
    noticeEntry("mingw-w64-ucrt-x86_64-binutils", "2.47-5", "spdx:GPL-3.0-or-later AND GPL-2.0-or-later", "https://packages.msys2.org/package/mingw-w64-ucrt-x86_64-binutils"),
    noticeEntry("mingw-w64-ucrt-x86_64-gcc", "16.2.0-9", "spdx:GPL-3.0-or-later WITH GCC-exception-3.1", "https://packages.msys2.org/package/mingw-w64-ucrt-x86_64-gcc"),
  ],
  rust: [
    noticeEntry("serde", "1.0.219", "MIT OR Apache-2.0", "https://crates.io/crates/serde", { repository: "https://github.com/serde-rs/serde" }),
    noticeEntry("tokio", "1.48.0", "MIT", "https://crates.io/crates/tokio"),
    ...Array.from({ length: 51 }, (_, index) =>
      noticeEntry(`zz-dep-${String(index + 1).padStart(2, "0")}`, "0.1.0", "MIT OR Apache-2.0", "https://crates.io/crates/zz-dep"),
    ),
  ],
  npm: [
    noticeEntry("antd", "6.0.0", "MIT", "https://www.npmjs.com/package/antd/v/6.0.0"),
    noticeEntry("left-pad", "0.0.9", null, "https://www.npmjs.com/package/left-pad/v/0.0.9"),
    noticeEntry("react", "19.2.0", "MIT", "https://www.npmjs.com/package/react/v/19.2.0"),
  ],
  webview2: [
    noticeEntry("Microsoft Edge WebView2 Fixed Version Runtime", "159.0.4402.78", "Microsoft Edge WebView2 Runtime (Fixed Version) license terms", "https://developer.microsoft.com/en-us/microsoft-edge/webview2"),
  ],
};

/**
 * `get_license_text` 样例（阶段 2b / TBD-23，与 application::notices::LicenseText 同形）：按 `group/name@version` 取；
 * gcc 是多文件拼接（代表文件名 COPYING.RUNTIME）、tokio 没有收录全文（返回 null → 页面显示「未收录」）、
 * 其余条目共用一份 MIT 文本（同 textId，模拟按内容去重）。组名不认识也返回 null。
 */
export const LICENSE_TEXTS: Record<string, LicenseText> = {
  [`toolchain/${NOTICES_ENTRIES.toolchain[1]!.name}@${NOTICES_ENTRIES.toolchain[1]!.version}`]: {
    textId: "copying-runtime-51de840a",
    fileName: "COPYING.RUNTIME",
    text: [
      "===== COPYING.RUNTIME =====",
      "GCC RUNTIME LIBRARY EXCEPTION",
      "",
      "Version 3.1, 31 March 2009",
      "",
      "Copyright (C) 2009 Free Software Foundation, Inc. <https://fsf.org/>",
      "",
      "Everyone is permitted to copy and distribute verbatim copies of this license document, but changing it is not allowed.",
      "",
      "This GCC Runtime Library Exception applies to all software linked with GCC…",
      "",
      "===== COPYING3 =====",
      "GNU GENERAL PUBLIC LICENSE",
      "Version 3, 29 June 2007",
      "",
      "Copyright (C) 2007 Free Software Foundation, Inc. <https://fsf.org/>",
    ].join("\n"),
  },
  [`rust/${NOTICES_ENTRIES.rust[0]!.name}@${NOTICES_ENTRIES.rust[0]!.version}`]: {
    textId: "license-apache-d3c2c6e7",
    fileName: "LICENSE-APACHE",
    text: ["Apache License", "Version 2.0, January 2004", "http://www.apache.org/licenses/", "", "TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION"].join("\n"),
  },
  [`webview2/${NOTICES_ENTRIES.webview2[0]!.name}@${NOTICES_ENTRIES.webview2[0]!.version}`]: {
    textId: "webview2-license-txt-6f8faeb6",
    fileName: "webview2-license.txt",
    text: [
      "===== MICROSOFT EDGE WEBVIEW2 RUNTIME (FIXED VERSION) - LICENSE TERMS (en-US) =====",
      "",
      "MICROSOFT SOFTWARE LICENSE TERMS",
      "",
      "MICROSOFT EDGE WEBVIEW2 RUNTIME (FIXED VERSION)",
    ].join("\n"),
  },
};

export const LICENSE_TEXT_FALLBACK: LicenseText = {
  textId: "license-3c82654b",
  fileName: "LICENSE",
  text: ["MIT LICENSE", "", "Copyright (c) 2015-present Ant UED, https://xtech.antgroup.com/", "", "Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the \"Software\"), to deal in the Software without restriction"].join("\n"),
};

/** 模拟后端的按需取全文：组名不认识 / 没收录 → null。 */
export function licenseTextFor(group: string, name: string, version: string): LicenseText | null {
  const exact = LICENSE_TEXTS[`${group}/${name}@${version}`];
  if (exact !== undefined) return exact;
  const entry = (NOTICES_ENTRIES as Record<string, NoticeEntry[]>)[group]?.find((candidate) => candidate.name === name && candidate.version === version);
  if (entry === undefined || entry.name === "tokio") return null;
  return LICENSE_TEXT_FALLBACK;
}
