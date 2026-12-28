import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import App from "./App";
import { gateways } from "./gateways/local-gateway";
import { useJudgeStore } from "./stores/judgeStore";
import { useSaveStore } from "./stores/saveStore";
import "./styles/global.css";

// 把真实网关接到 store（测试注入假实现，不走这里）。
useSaveStore.getState().configure({ save: gateways.code.save });
useJudgeStore.getState().configure({ start: gateways.judge.start, cancel: gateways.judge.cancel });

const container = document.getElementById("root");
if (container) {
  createRoot(container).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}
