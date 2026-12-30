/**
 * 路由表（架构 §7.2、§11.4）。用 hash 路由：Tauri 从自定义协议加载单页，
 * 不依赖服务器对任意路径回退到 index.html。
 *
 * 阶段 1 实装 `/profile`、`/`（学习路径）、`/tutorials/:tutorialId`、`/problems/*`、
 * `/quizzes/:quizId`（1c）、`/settings`。未知路径回学习路径。
 *
 * 页面按路由懒加载（TBD-20）：首屏（学习路径页）不引 react-markdown / CodeMirror，
 * Markdown 渲染只在教程、测验与工作区分包里（react-markdown 由三者共享）。
 */

import { lazy, Suspense, type ReactNode } from "react";
import { createHashRouter, Navigate } from "react-router";

import { AppLayout } from "../components/layout/AppLayout";
import { ProfilePage } from "../pages/ProfilePage";

const LearningPathPage = lazy(() =>
  import("../pages/LearningPathPage").then((module) => ({ default: module.LearningPathPage })),
);
const TutorialPage = lazy(() =>
  import("../pages/TutorialPage").then((module) => ({ default: module.TutorialPage })),
);
const QuizPage = lazy(() => import("../pages/QuizPage").then((module) => ({ default: module.QuizPage })));
const SettingsPage = lazy(() =>
  import("../pages/SettingsPage").then((module) => ({ default: module.SettingsPage })),
);
const ProblemListPage = lazy(() =>
  import("../pages/ProblemListPage").then((module) => ({ default: module.ProblemListPage })),
);
const WorkspacePage = lazy(() =>
  import("../pages/WorkspacePage").then((module) => ({ default: module.WorkspacePage })),
);

function LazyPage({ children }: { children: ReactNode }) {
  return <Suspense fallback={<div className="muted page-loading">正在载入…</div>}>{children}</Suspense>;
}

// 路径常量在 ./routes.ts（被路由表静态引用的模块不能 import 本文件，否则循环依赖）。

export const router = createHashRouter([
  {
    path: "/profile",
    element: <ProfilePage />,
  },
  {
    path: "/",
    element: <AppLayout />,
    children: [
      { index: true, element: <LazyPage><LearningPathPage /></LazyPage> },
      { path: "problems", element: <LazyPage><ProblemListPage /></LazyPage> },
      { path: "problems/:problemId", element: <LazyPage><WorkspacePage /></LazyPage> },
      { path: "tutorials/:tutorialId", element: <LazyPage><TutorialPage /></LazyPage> },
      { path: "quizzes/:quizId", element: <LazyPage><QuizPage /></LazyPage> },
      { path: "settings", element: <LazyPage><SettingsPage /></LazyPage> },
      { path: "*", element: <Navigate to="/" replace /> },
    ],
  },
]);
