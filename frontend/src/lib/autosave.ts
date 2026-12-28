/**
 * 自动保存去抖（SRS 7.3、SAV-001；架构 §7.3 第 11 条）：纯逻辑、无 DOM，
 * Vitest 在 node 环境用假定时器即可覆盖 IME 守卫。
 *
 * - 停手 `delayMs`（默认 800）后把最新文本交给 `onSave`；
 * - IME 组合态期间不入队，`compositionEnd` 后重新计时（TBD-21 的丢字防护之一）；
 * - `flush()` 立即保存待保存内容（Ctrl+S / 失焦 / 运行前 / 关闭握手）。
 */

export type TimerHandle = ReturnType<typeof setTimeout>;

export interface AutosaveOptions {
  /** 去抖毫秒，默认 800（SAV-001）。 */
  readonly delayMs?: number;
  readonly onSave: (source: string) => void;
}

export const AUTOSAVE_DELAY_MS = 800;

export class AutosaveController {
  private readonly delayMs: number;
  private readonly onSave: (source: string) => void;
  /** 编辑器当前文本（可能是组合态中的半成品）。 */
  private latest: string | null = null;
  /** 最近一次交给 `onSave` 的文本；与 `latest` 相同时没有待保存内容。 */
  private sent: string | null = null;
  private timer: TimerHandle | null = null;
  private composing = false;

  constructor(options: AutosaveOptions) {
    this.delayMs = options.delayMs ?? AUTOSAVE_DELAY_MS;
    this.onSave = options.onSave;
  }

  /** 有未保存的修改。 */
  get pending(): boolean {
    return this.latest !== null && this.latest !== this.sent;
  }

  get isComposing(): boolean {
    return this.composing;
  }

  /** 编辑器文档变化（`updateListener` 的 `docChanged`）。 */
  onChange(source: string): void {
    this.latest = source;
    if (this.composing) {
      return;
    }
    this.schedule();
  }

  compositionStart(): void {
    this.composing = true;
    this.cancelTimer();
  }

  /** 组合结束：重新开始去抖计时。 */
  compositionEnd(): void {
    this.composing = false;
    this.schedule();
  }

  /** 立即保存待保存内容；组合态中也保存（关闭握手不能等 IME）。 */
  flush(): void {
    this.cancelTimer();
    if (this.pending && this.latest !== null) {
      this.deliver(this.latest);
    }
  }

  /** 外部已知某文本已落盘（载入题目、判题前保存返回），避免重复保存。 */
  markSaved(source: string): void {
    this.sent = source;
    if (this.latest === null) {
      this.latest = source;
    }
  }

  dispose(): void {
    this.cancelTimer();
  }

  private schedule(): void {
    this.cancelTimer();
    if (!this.pending || this.latest === null) {
      return;
    }
    this.timer = setTimeout(() => {
      this.timer = null;
      if (this.latest !== null) {
        this.deliver(this.latest);
      }
    }, this.delayMs);
  }

  private deliver(source: string): void {
    this.sent = source;
    this.onSave(source);
  }

  private cancelTimer(): void {
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
  }
}
