/**
 * remark 插件：把教程标题行尾的 `{#anchor-id}` 变成 `<hN id="anchor-id">`（架构 §13.3）。
 *
 * 与 Rust `content::parse_headings`（`crates/content/src/markdown.rs`）是两套独立实现，
 * 靠 `tests/fixtures/markdown-headings/` 双向比对；改这里的规则必须同步改 Rust：
 * - 只认 ATX 标题（remark 已保证），`{#id}` 必须是行尾最后一个记号，有多个时取最后一个 `{#`；
 * - ID 必须符合内容 ID 语法（`^[a-z0-9][a-z0-9-]{0,63}$`，非 Windows 保留名），
 *   否则整个记号当普通文字留在标题里（由 content-lint 报告）；
 * - 锚点记号从标题最后一个文本节点剥掉，`data.hProperties.id` 经 remark-rehype 变成 `<hN id>`。
 *
 * 已知、被约定排除的差异（内容里不要写）：Setext 标题、闭合井号 `## x ##`、`~~~` 围栏、
 * ≥ 4 空格缩进的 `#` 行——remark 与 Rust 对它们的处理不同。
 */

import type { Heading, Root } from "mdast";

/** 内容 ID 语法（架构 §13.2），与 `crates/content/src/ids.rs` 一致。 */
const ID_PATTERN = /^[a-z0-9][a-z0-9-]{0,63}$/;
const WINDOWS_RESERVED = /^(?:con|prn|aux|nul|com[1-9]|lpt[1-9])$/;

export function isValidId(id: string): boolean {
  return ID_PATTERN.test(id) && !WINDOWS_RESERVED.test(id);
}

/**
 * 拆掉行尾的 `{#anchor-id}`（镜像 `markdown.rs::split_anchor`）：返回去掉记号的文字与锚点；
 * 没有记号或 ID 不合法时锚点为 null、文字原样。
 */
export function splitAnchor(raw: string): { text: string; anchor: string | null } {
  if (!raw.endsWith("}")) {
    return { text: raw, anchor: null };
  }
  const open = raw.lastIndexOf("{#");
  if (open < 0) {
    return { text: raw, anchor: null };
  }
  const id = raw.slice(open + 2, -1);
  if (!isValidId(id)) {
    return { text: raw, anchor: null };
  }
  return { text: raw.slice(0, open).replace(/\s+$/, ""), anchor: id };
}

/** 标题行的原始文字（去掉前导 `#` 与首尾空白），与 Rust `parse_headings` 的 `raw` 一致。 */
function rawHeadingText(markdown: string, node: Heading): string {
  const start = node.position?.start.offset;
  const end = node.position?.end.offset;
  if (start === undefined || end === undefined) {
    return "";
  }
  const line = markdown.slice(start, end);
  return line.slice(node.depth).trim();
}

/**
 * 处理一个标题：有合法锚点时剥掉记号并写 `hProperties.id`。
 * 记号没有落在最后一个文本节点里（理论上不会发生）时宁可不剥，也不乱删内容。
 */
export function anchorHeading(markdown: string, node: Heading): string | null {
  const { anchor } = splitAnchor(rawHeadingText(markdown, node));
  if (anchor === null) {
    return null;
  }
  const marker = `{#${anchor}}`;
  const last = node.children.at(-1);
  if (last?.type === "text") {
    const value = last.value.trimEnd();
    if (value.endsWith(marker)) {
      last.value = value.slice(0, value.length - marker.length).replace(/\s+$/, "");
    }
  }
  node.children = node.children.filter((child) => child.type !== "text" || child.value !== "");
  node.data = { hProperties: { id: anchor } };
  return anchor;
}

export default function remarkExplicitAnchors() {
  return (tree: Root, file: { value: unknown }): void => {
    const markdown = String(file.value);
    for (const node of tree.children) {
      if (node.type === "heading") {
        anchorHeading(markdown, node);
      }
    }
  };
}
