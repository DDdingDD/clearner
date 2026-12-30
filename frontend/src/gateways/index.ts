/**
 * 网关唯一装配点（架构 §7.4、§8.5）：store、页面与 `main.tsx` 一律从这里导入
 * `gateways` / `eventListeners`，不直接 import `local-gateway` / `events`。
 * 1c 的 Playwright 用 Vite alias（`vite --mode e2e`）把对本文件的导入替换成 `e2e/mock/index.ts`，发布产物不含 mock。
 */

export type { EventListeners, Handler, Listen } from "./events";
export type {
  BootGateway,
  CloseGateway,
  CodeGateway,
  Gateways,
  JudgeGateway,
  LearningGateway,
  ProblemGateway,
  ProgressGateway,
  QuizGateway,
  TutorialGateway,
  UserGateway,
} from "./local-gateway";
export { createEventListeners } from "./events";
export { createGateways } from "./local-gateway";
export { IpcError, isOperationError, toIpcError, type Invoke } from "./ipc";

import { createEventListeners } from "./events";
import { createGateways } from "./local-gateway";

export const gateways = createGateways();
export const eventListeners = createEventListeners();
