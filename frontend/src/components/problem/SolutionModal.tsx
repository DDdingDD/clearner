/**
 * 参考解答展示（RST-008）：解答是 C 源码（原样展示），解析是 Markdown。
 * 确认与请求在 `WorkspacePage`（`modal.confirm` → `problemStore.confirmSolution`）。
 */

import { Modal } from "antd";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";

import type { Solution } from "../../gateways/types";

interface SolutionModalProps {
  solution: Solution | null;
  open: boolean;
  onClose: () => void;
}

export function SolutionModal({ solution, open, onClose }: SolutionModalProps) {
  return (
    <Modal open={open && solution !== null} title="参考解答" width={720} onCancel={onClose} footer={null} destroyOnHidden>
      {solution ? (
        <>
          <h3>解答</h3>
          <pre className="solution-code">{solution.solution}</pre>
          <h3>思路</h3>
          <div className="markdown">
            <ReactMarkdown remarkPlugins={[remarkGfm]}>{solution.explanation}</ReactMarkdown>
          </div>
          <p className="muted">内容版本 {solution.contentVersion}</p>
        </>
      ) : null}
    </Modal>
  );
}
