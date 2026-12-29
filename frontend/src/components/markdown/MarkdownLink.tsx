/**
 * Markdown 里的链接（架构 §13.3）：教程不依赖外部网页才能理解，首版把链接渲染成
 * 「文字（地址）」——不产生 `<a target>`（CSP 不放行新窗口），也不在应用内导航。
 * 题面与教程共用。
 */

import type { ReactNode } from "react";

interface MarkdownLinkProps {
  href?: string | undefined;
  children?: ReactNode;
}

export function MarkdownLink({ href, children }: MarkdownLinkProps) {
  if (!href) {
    return <>{children}</>;
  }
  return (
    <span className="external-link">
      {children}
      <span className="muted external-address">（{href}）</span>
    </span>
  );
}
