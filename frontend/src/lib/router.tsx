/**
 * 路由表（架构 §7.2、§11.4）。用 hash 路由：Tauri 从自定义协议加载单页，
 * 不依赖服务器对任意路径回退到 index.html。
 *
 * 阶段 1a 实装 `/profile` 与 `/problems/*`；`/`（学习路径）、`/tutorials/*`、`/quizzes/*`、`/settings`
 * 分别在 1b / 1c 加入，这里先重定向到练习列表。
 *
 * 页面按路由懒加载（TBD-20）：CodeMirror 与 Markdown 渲染只在工作区分包里，不进首屏。
 */

import { lazy, Suspense, type ReactNode } from "react";
import { createHashRouter, Navigate } from "react-router";

import { AppLayout } from "../components/layout/AppLayout";
import { ProfilePage } from "../pages/ProfilePage";

const ProblemListPage = lazy(() =>
  import("../pages/ProblemListPage").then((module) => ({ default: module.ProblemListPage })),
);
const WorkspacePage = lazy(() =>
  import("../pages/WorkspacePage").then((module) => ({ default: module.WorkspacePage })),
);

function LazyPage({ children }: { children: ReactNode }) {
  return <Suspense fallback={<div className="muted page-loading">正在载入…</div>}>{children}</Suspense>;
}

export const ROUTES = {
  profile: "/profile",
  problems: "/problems",
  problem: (problemId: string) => `/problems/${encodeURIComponent(problemId)}`,
} as const;

export const router = createHashRouter([
  {
    path: "/profile",
    element: <ProfilePage />,
  },
  {
    path: "/",
    element: <AppLayout />,
    children: [
      { index: true, element: <Navigate to="/problems" replace /> },
      { path: "problems", element: <LazyPage><ProblemListPage /></LazyPage> },
      { path: "problems/:problemId", element: <LazyPage><WorkspacePage /></LazyPage> },
      { path: "*", element: <Navigate to="/problems" replace /> },
    ],
  },
]);
