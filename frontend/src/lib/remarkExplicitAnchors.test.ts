/// <reference types="node" />
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import type { Heading, Root } from "mdast";
import { createElement } from "react";
import ReactMarkdown from "react-markdown";
import { renderToStaticMarkup } from "react-dom/server";
import remarkGfm from "remark-gfm";
import { describe, expect, it } from "vitest";

import remarkExplicitAnchors, { isValidId, splitAnchor } from "./remarkExplicitAnchors";

// 双解析器夹具（tests/fixtures/README.md）：Rust `parse_headings` 与本插件必须得到同一组标题。
const repoRoot = fileURLToPath(new URL("../../../", import.meta.url));
const fixtureDir = join(repoRoot, "tests", "fixtures", "markdown-headings");

interface ExpectedHeading {
  level: number;
  text: string;
  anchor: string | null;
}

/** 把一份 Markdown 过一遍 remark（含本插件），返回标题三元组与渲染出的 HTML。 */
function parse(markdown: string): { headings: ExpectedHeading[]; html: string } {
  // 用容器对象承接闭包里的赋值：TS 的控制流分析看不见 let 在回调中被赋值。
  const captured: { tree: Root | null } = { tree: null };
  const capture = () => (current: Root) => {
    captured.tree = current;
  };
  const html = renderToStaticMarkup(
    createElement(ReactMarkdown, {
      remarkPlugins: [remarkExplicitAnchors, capture, remarkGfm],
      children: markdown,
    }),
  );
  const tree = captured.tree;
  if (!tree) {
    throw new Error("remark 没有产出 mdast");
  }
  const headings = tree.children
    .filter((node): node is Heading => node.type === "heading")
    .map((node) => {
      const raw = markdown
        .slice(node.position?.start.offset ?? 0, node.position?.end.offset ?? 0)
        .slice(node.depth)
        .trim();
      const id = (node.data?.hProperties as { id?: string } | undefined)?.id ?? null;
      // text 的比对不依赖插件：只在锚点已知时把行尾记号剥掉，剥不掉就原样暴露差异。
      const text = id === null ? raw : raw.replace(new RegExp(`\\s*\\{#${id}\\}$`), "");
      return { level: node.depth, text, anchor: id };
    });
  return { headings, html };
}

function tagsOf(html: string): Array<{ level: number; id: string | null }> {
  return [...html.matchAll(/<h([1-6])(?:\s+id="([^"]*)")?/g)].map((match) => ({
    level: Number(match[1]),
    id: match[2] ?? null,
  }));
}

describe("splitAnchor / isValidId", () => {
  it("只认行尾最后一个 {#合法 id}；ID 不合法或不在行尾时文字原样", () => {
    expect(splitAnchor("变量 {#variables}")).toEqual({ text: "变量", anchor: "variables" });
    expect(splitAnchor("标题{#attached}")).toEqual({ text: "标题", anchor: "attached" });
    expect(splitAnchor("标题 {#first} {#second}")).toEqual({ text: "标题 {#first}", anchor: "second" });
    expect(splitAnchor("大写 {#Bad_Id}")).toEqual({ text: "大写 {#Bad_Id}", anchor: null });
    expect(splitAnchor("非行尾 {#mid} 文字")).toEqual({ text: "非行尾 {#mid} 文字", anchor: null });
    expect(splitAnchor("无锚点")).toEqual({ text: "无锚点", anchor: null });
    expect(splitAnchor("保留名 {#aux}")).toEqual({ text: "保留名 {#aux}", anchor: null });
    expect(isValidId("a".repeat(64))).toBe(true);
    expect(isValidId("a".repeat(65))).toBe(false);
  });
});

describe("remarkExplicitAnchors 与 Rust parse_headings 的双向夹具", () => {
  it("anchors.md：标题三元组等于 expected.json，渲染出 <hN id> 且合法锚点记号已剥掉", () => {
    const markdown = readFileSync(join(fixtureDir, "anchors.md"), "utf8");
    const expected = JSON.parse(readFileSync(join(fixtureDir, "expected.json"), "utf8")) as ExpectedHeading[];
    const { headings, html } = parse(markdown);

    expect(headings).toEqual(expected);
    expect(tagsOf(html)).toEqual(expected.map((h) => ({ level: h.level, id: h.anchor })));
    for (const { anchor } of expected) {
      if (anchor !== null) {
        expect(html).not.toContain(`{#${anchor}}`);
      }
    }
    // 不合法 / 非行尾的记号是普通文字，必须原样留在渲染结果里。
    expect(html).toContain("{#Bad_Id}");
    expect(html).toContain("{#mid}");
  });

  it("24 篇真实教程：锚点顺序等于 repo-anchors.json，正文标题都带 id 且不含 {#", () => {
    const tutorialsDir = join(repoRoot, "content", "tutorials");
    const snapshot = JSON.parse(
      readFileSync(join(fixtureDir, "repo-anchors.json"), "utf8"),
    ) as Record<string, string[]>;
    const tutorialIds = readdirSync(tutorialsDir).sort();
    expect(tutorialIds).toEqual(Object.keys(snapshot).sort());
    expect(tutorialIds).toHaveLength(24);

    for (const tutorialId of tutorialIds) {
      const { headings, html } = parse(readFileSync(join(tutorialsDir, tutorialId, "index.md"), "utf8"));
      expect(headings.map((h) => h.anchor), tutorialId).toEqual(snapshot[tutorialId]);
      expect(html, tutorialId).not.toContain("{#");
      for (const { level, anchor } of headings) {
        expect(html, tutorialId).toContain(`<h${level} id="${anchor}">`);
      }
    }
  });
});
