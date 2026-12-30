/**
 * 路由路径常量（架构 §7.2）。与 `router.tsx` 分开：`AppLayout` / `ProblemLink` 等被路由表静态引用的模块
 * 只 import 这里，避免与 `router.tsx` 形成循环依赖（`ROUTES` 在模块顶层被用到）。
 */

export const ROUTES = {
  profile: "/profile",
  home: "/",
  problems: "/problems",
  problem: (problemId: string) => `/problems/${encodeURIComponent(problemId)}`,
  tutorial: (tutorialId: string) => `/tutorials/${encodeURIComponent(tutorialId)}`,
  quiz: (quizId: string) => `/quizzes/${encodeURIComponent(quizId)}`,
  settings: "/settings",
} as const;
