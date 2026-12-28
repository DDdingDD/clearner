/**
 * 逐级提示（PRB-005）：一次只展开一条，由 `problemStore.revealedHints` 计数；
 * 切换题目后归零（`loadDetail` / `clearDetail`）。
 */

import { useProblemStore } from "../../stores/problemStore";

export function HintsPanel() {
  const detail = useProblemStore((state) => state.detail);
  const revealed = useProblemStore((state) => state.revealedHints);
  const revealHint = useProblemStore((state) => state.revealHint);

  const hints = detail?.hints ?? [];
  if (hints.length === 0) {
    return null;
  }
  return (
    <section className="panel hints-panel" aria-label="提示">
      <header className="panel-header">
        <h3>提示</h3>
        {revealed < hints.length ? (
          <button type="button" className="link" onClick={revealHint}>
            显示下一条提示（{revealed}/{hints.length}）
          </button>
        ) : (
          <span className="muted">已展开全部提示（{hints.length}）</span>
        )}
      </header>
      <ol className="hints">
        {hints.slice(0, revealed).map((hint, index) => (
          <li key={index} className="hint">
            {hint}
          </li>
        ))}
      </ol>
    </section>
  );
}
