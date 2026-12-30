import { App as AntdApp, ConfigProvider } from "antd";
import zhCN from "antd/locale/zh_CN";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { gateways } from "./gateways";
import { Root } from "./Root";
import { useJudgeStore } from "./stores/judgeStore";
import { useLearningStore } from "./stores/learningStore";
import { useProblemStore } from "./stores/problemStore";
import { useQuizStore } from "./stores/quizStore";
import { useSaveStore } from "./stores/saveStore";
import { useSettingsStore } from "./stores/settingsStore";
import { useTutorialStore } from "./stores/tutorialStore";
import "./styles/global.css";

// 把真实网关接到 store（测试注入假实现，不走这里）。
useSaveStore.getState().configure({ save: gateways.code.save });
useJudgeStore.getState().configure({ start: gateways.judge.start, cancel: gateways.judge.cancel });
useProblemStore.getState().configure({
  list: gateways.problem.list,
  get: gateways.problem.get,
  solution: gateways.problem.solution,
  reset: gateways.code.reset,
});
useLearningStore.getState().configure({ getLearningPath: gateways.learning.getLearningPath });
useTutorialStore.getState().configure({
  getTutorial: gateways.tutorial.getTutorial,
  saveReadingPosition: gateways.tutorial.saveReadingPosition,
});
useQuizStore.getState().configure({
  getQuiz: gateways.quiz.getQuiz,
  getQuizHistory: gateways.quiz.getQuizHistory,
  submitQuiz: gateways.quiz.submitQuiz,
  getQuizResult: gateways.quiz.getQuizResult,
  saveQuizDraft: gateways.quiz.saveQuizDraft,
});
useSettingsStore.getState().configure({
  getSettings: gateways.progress.getSettings,
  updateSettings: gateways.progress.updateSettings,
});

// antd 只提供表单 / 对话框 / 反馈类组件；布局与卡片仍是手写 CSS。本地字体，不加载远程资源。
const theme = {
  token: {
    fontFamily: '"Segoe UI", "Microsoft YaHei", system-ui, sans-serif',
    colorPrimary: "#2563eb",
    borderRadius: 6,
    fontSize: 14,
  },
};

const container = document.getElementById("root");
if (container) {
  createRoot(container).render(
    <StrictMode>
      <ConfigProvider locale={zhCN} theme={theme}>
        {/* component={false}：antd App 默认会包一层 div.ant-app，没有高度，
            会让 `.app-shell { height: 100% }` 解析成 auto，整页随窗口滚动而不是面板内部滚动。 */}
        <AntdApp component={false}>
          <Root />
        </AntdApp>
      </ConfigProvider>
    </StrictMode>,
  );
}
