/**
 * 启动打点（NFR-PERF-002）：`performance.now()` 自页面 `timeOrigin` 起，
 * 经 `report_startup` 写入后端日志；冷启动终点是「工作区首屏可交互」。
 * 打点失败只影响度量，不影响功能。
 */

import { gateways } from "../gateways/local-gateway";
import type { StartupMetrics } from "../gateways/types";

export function markStartup(phase: string, detail?: string): void {
  const metrics: StartupMetrics =
    detail === undefined
      ? { phase, elapsedMs: Math.round(performance.now()) }
      : { phase, elapsedMs: Math.round(performance.now()), detail };
  void gateways.boot.reportStartup(metrics).catch(() => undefined);
}
