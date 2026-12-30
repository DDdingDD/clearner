/**
 * 展示用格式化与中文文案（SRS 7.6 状态表、7.7 展示上限说明）。
 * 文案与 `judge-core::protocol` 的 `name_zh` 保持一致。
 */

import type { CaseStatus, TaskStatus } from "../gateways/types";

const TASK_STATUS_NAMES: Record<TaskStatus, string> = {
  AC: "已通过",
  PUBLIC_PASSED: "公开用例通过",
  WA: "答案错误",
  TLE: "时间超限",
  RE: "运行错误",
  OLE: "输出超限",
  MLE: "内存超限",
  CE: "编译错误",
  COMPILE_TIMEOUT: "编译超时",
  CANCELLED: "已取消",
  SYSTEM_ERROR: "判题系统错误",
};

const CASE_STATUS_NAMES: Record<CaseStatus, string> = {
  PASSED: "该用例通过",
  WA: "答案错误",
  TLE: "时间超限",
  RE: "运行错误",
  OLE: "输出超限",
  MLE: "内存超限",
  SKIPPED: "未执行",
};

export function taskStatusName(status: TaskStatus): string {
  return TASK_STATUS_NAMES[status] ?? status;
}

export function caseStatusName(status: CaseStatus): string {
  return CASE_STATUS_NAMES[status] ?? status;
}

/** 毫秒 → 展示字符串：小于 1 s 显示整数毫秒，否则一位小数秒。 */
export function formatDuration(ms: number): string {
  return ms < 1000 ? `${Math.round(ms)} ms` : `${(ms / 1000).toFixed(1)} s`;
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/**
 * RFC 3339 时间戳（后端 `now_rfc3339`，UTC）→ 本地「YYYY-MM-DD HH:mm」。
 * 解析失败时原样返回，不抛出：成绩历史的时间只是辅助信息。
 */
export function formatDateTime(iso: string): string {
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) {
    return iso;
  }
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${parsed.getFullYear()}-${pad(parsed.getMonth() + 1)}-${pad(parsed.getDate())} ${pad(parsed.getHours())}:${pad(parsed.getMinutes())}`;
}

/** 字符数按 UTF-16 码元计；仅用于提示，后端按 UTF-8 字节判上限。 */
export function sourceSizeHint(source: string): string {
  return `${new TextEncoder().encode(source).length} 字节`;
}
