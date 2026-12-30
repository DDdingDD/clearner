/**
 * MockGateway 装配点（架构 §18.1）：`vite --mode e2e` 用 alias 把所有 `".../gateways"` 导入
 * 重定向到这里，对外导出与 `src/gateways/index.ts` 完全相同的名字与类型。
 *
 * 复用的是真货：`createGateways(call)`（前端拼装 IPC 参数的代码）与
 * `createEventListeners(listen)`（事件订阅）；替换的只是传输层——`call` 变成内存命令分发
 * （invoke.ts），`listen` 变成页面内 EventBus。`src/gateways/ipc.ts` 留在包里不参与别名。
 *
 * 只在 e2e 模式下可达：`src/` 之外，`npm run build` 的产物不含本文件（`check:offline` 扫哨兵复核）。
 */

export type { EventListeners, Handler, Listen } from "../../src/gateways/events";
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
} from "../../src/gateways/local-gateway";
export { IpcError, isOperationError, toIpcError, type Invoke } from "../../src/gateways/ipc";

import { createEventListeners } from "../../src/gateways/events";
import { createGateways } from "../../src/gateways/local-gateway";
import { EventBus } from "./bus";
import type { MockApi } from "./api";
import { createMockInvoke } from "./invoke";
import { createMockState, currentUser, nextId, resetState, TOOLCHAIN_CORRUPT, type MockScenario } from "./state";

/** 离线检查扫描的哨兵（`npm run check:offline`）。 */
export const MOCK_GATEWAY_SENTINEL = "__clearner_mock_gateway__";

const state = createMockState();
const bus = new EventBus();
const invoke = createMockInvoke(state, bus);

export const gateways = createGateways(invoke);
export const eventListeners = createEventListeners(bus.listen);

const mock: MockApi = {
  sentinel: MOCK_GATEWAY_SENTINEL,
  state,
  scenario: (name: MockScenario) => {
    state.scenario = name;
    if (name === "toolchain-corrupt") {
      // 等价于启动期 (b) 级校验刚判损坏：状态与事件同时到位，页面不必重载。
      state.toolchain = TOOLCHAIN_CORRUPT;
      bus.emit("toolchain-status", TOOLCHAIN_CORRUPT);
    }
  },
  context: () => {
    const user = currentUser(state);
    return user ? { userId: user.user.userId, sessionId: state.sessionId } : null;
  },
  invoke,
  requestClose: () => {
    const attemptId = nextId(state, "close");
    bus.emit("close-requested", { attemptId });
    return attemptId;
  },
  emitToolchain: (status) => {
    bus.emit("toolchain-status", status);
  },
  reset: () => {
    resetState(state);
  },
};

window.__clearnerMock = mock;
