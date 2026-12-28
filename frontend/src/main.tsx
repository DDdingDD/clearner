import { App as AntdApp, ConfigProvider } from "antd";
import zhCN from "antd/locale/zh_CN";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { gateways } from "./gateways";
import { Root } from "./Root";
import { useJudgeStore } from "./stores/judgeStore";
import { useProblemStore } from "./stores/problemStore";
import { useSaveStore } from "./stores/saveStore";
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
        <AntdApp>
          <Root />
        </AntdApp>
      </ConfigProvider>
    </StrictMode>,
  );
}
