/**
 * `window.__clearnerMock`：Playwright 用例通过 `page.evaluate` 操作 MockGateway 的入口。
 *
 * - `state`：直接暴露内存状态（`calls` / `judgeEvents` / `closes` 供断言，不经过任何命令）；
 * - `scenario(name)`：切换故障 / 竞争场景；
 * - `context()`：当前用户的 `UserContext`（构造「旧会话」等后端契约断言用）；
 * - `invoke(cmd, args)`：绕过前端网关直接发命令（断言后端行为，如旧 sessionId → `SESSION_EXPIRED`）；
 * - `requestClose()` / `emitToolchain()`：模拟 Rust 侧主动事件。
 */

import type { ToolchainStatus, UserContext } from "../../src/gateways/types";
import type { MockScenario, MockState } from "./state";

export interface MockApi {
  /** 离线检查扫描的哨兵（`check:offline`）：发布产物里出现它即失败。 */
  readonly sentinel: string;
  readonly state: MockState;
  scenario(name: MockScenario): void;
  /** 当前 `{userId, sessionId}`；没有当前用户时为 null。 */
  context(): UserContext | null;
  /** 直接调用命令层；错误以 `IpcError` 抛出（与 `gateways` 走同一包装）。 */
  invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T>;
  /** 模拟 `window.rs` 的关闭请求：发 `close-requested`，返回 `attemptId`。 */
  requestClose(): string;
  /** 模拟 `toolchain-status` 事件（如自检发现工具链缺失）。 */
  emitToolchain(status: ToolchainStatus): void;
  /** 清空落库状态与场景（等价于删除数据目录后重启）。 */
  reset(): void;
}

declare global {
  interface Window {
    __clearnerMock: MockApi;
  }
}
