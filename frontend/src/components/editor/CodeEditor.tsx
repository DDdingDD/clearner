/**
 * CodeMirror 6 编辑器（EDT-001~004）。
 *
 * - 不用 `basicSetup`：手工组合扩展，便于在组合态出现问题时单独关掉 `closeBrackets`（TBD-21 人工验证通过，当前保持开启）；
 * - IME：`contentDOM` 上的 compositionstart/end 转报给父组件，组合态中文本只更新不调度保存（§7.3 第 11 条）；
 * - `Ctrl+S` 与失焦请求立即保存；
 * - 字号（EDT-003）由父组件经 `fontSize` 注入、`Ctrl+=` / `Ctrl+-` 经 `onFontSizeChange` 请求改动，
 *   持久化在 `settingsStore`；字号变化只重配置主题（Compartment），不重建编辑器、不丢光标。
 */

import { useEffect, useImperativeHandle, useMemo, useRef, type Ref } from "react";
import {
  autocompletion,
  closeBrackets,
  closeBracketsKeymap,
  completionKeymap,
} from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { cpp } from "@codemirror/lang-cpp";
import {
  bracketMatching,
  defaultHighlightStyle,
  foldGutter,
  foldKeymap,
  indentOnInput,
  syntaxHighlighting,
} from "@codemirror/language";
import { highlightSelectionMatches, searchKeymap } from "@codemirror/search";
import { Compartment, EditorState } from "@codemirror/state";
import {
  crosshairCursor,
  drawSelection,
  dropCursor,
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  highlightSpecialChars,
  keymap,
  lineNumbers,
  rectangularSelection,
} from "@codemirror/view";

import { clampFontSize } from "../../stores/settingsStore";

export interface CodeEditorHandle {
  getValue(): string;
  /** 诊断点击跳转（RST-006）。 */
  jumpTo(line: number, column: number): void;
}

interface CodeEditorProps {
  initialSource: string;
  /** 编辑器字号（px）；范围由 `settingsStore` 负责。 */
  fontSize: number;
  /** 用户请求改字号（`Ctrl+=` / `Ctrl+-`）；由父组件接到 `settingsStore.setFontSize`。 */
  onFontSizeChange: (size: number) => void;
  /** 文档变化；`composing` 为 true 表示处于 IME 组合态。 */
  onChange: (source: string, composing: boolean) => void;
  onComposition: (composing: boolean) => void;
  /** Ctrl+S / 失焦：请求立即保存。 */
  onFlushRequest: () => void;
  /** 编辑器已挂载并可交互（冷启动终点打点用）。 */
  onReady: () => void;
  ref?: Ref<CodeEditorHandle>;
}

/** 2026-12-29 人工验证（WebView2 + 微软拼音连续 200 字）无丢字，保持 true；若其它输入法 / 运行时版本出现组合态丢字，改为 false（`closeBrackets` 会在组合期间插入括号）。 */
const IME_SAFE_CLOSE_BRACKETS = true;

const fontTheme = (fontSize: number) => EditorView.theme({ "&": { fontSize: `${fontSize}px` } });

export function CodeEditor({
  ref,
  initialSource,
  fontSize,
  onFontSizeChange,
  onChange,
  onComposition,
  onFlushRequest,
  onReady,
}: CodeEditorProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const fontCompartment = useMemo(() => new Compartment(), []);

  // 最新 props：事件处理器与 keymap 都在挂载时绑定一次，之后从这里读，避免重建编辑器。
  const latest = useRef({ fontSize, onFontSizeChange, onChange, onComposition, onFlushRequest, onReady });
  useEffect(() => {
    latest.current = { fontSize, onFontSizeChange, onChange, onComposition, onFlushRequest, onReady };
  }, [fontSize, onFontSizeChange, onChange, onComposition, onFlushRequest, onReady]);

  useImperativeHandle(ref, () => ({
    getValue: () => viewRef.current?.state.doc.toString() ?? "",
    jumpTo: (line, column) => {
      const view = viewRef.current;
      if (!view) {
        return;
      }
      const target = view.state.doc.line(Math.max(1, Math.min(line, view.state.doc.lines)));
      const pos = Math.min(target.from + Math.max(0, column - 1), target.to);
      view.dispatch({
        selection: { anchor: pos },
        effects: EditorView.scrollIntoView(pos, { y: "center" }),
      });
      view.focus();
    },
  }), []);

  useEffect(() => {
    const parent = containerRef.current;
    if (!parent) {
      return;
    }
    const zoom = (delta: number) => {
      latest.current.onFontSizeChange(clampFontSize(latest.current.fontSize + delta));
      return true;
    };

    const state = EditorState.create({
      doc: initialSource,
      extensions: [
        lineNumbers(),
        highlightActiveLineGutter(),
        highlightSpecialChars(),
        history(),
        foldGutter(),
        drawSelection(),
        dropCursor(),
        EditorState.allowMultipleSelections.of(true),
        indentOnInput(),
        syntaxHighlighting(defaultHighlightStyle, { fallback: true }),
        bracketMatching(),
        IME_SAFE_CLOSE_BRACKETS ? closeBrackets() : [],
        autocompletion(),
        rectangularSelection(),
        crosshairCursor(),
        highlightActiveLine(),
        highlightSelectionMatches(),
        cpp(),
        EditorView.lineWrapping,
        fontCompartment.of(fontTheme(latest.current.fontSize)),
        keymap.of([
          { key: "Mod-s", run: () => { latest.current.onFlushRequest(); return true; } },
          { key: "Mod-=", run: () => zoom(1) },
          { key: "Mod--", run: () => zoom(-1) },
          indentWithTab,
          ...closeBracketsKeymap,
          ...defaultKeymap,
          ...searchKeymap,
          ...historyKeymap,
          ...foldKeymap,
          ...completionKeymap,
        ]),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) {
            latest.current.onChange(update.state.doc.toString(), view.composing);
          }
        }),
        EditorView.contentAttributes.of({ "aria-label": "C 源代码编辑器", spellcheck: "false" }),
      ],
    });
    const view = new EditorView({ state, parent });
    viewRef.current = view;

    const composition = (composing: boolean) => () => latest.current.onComposition(composing);
    const onStart = composition(true);
    const onEnd = composition(false);
    const onBlur = () => latest.current.onFlushRequest();
    view.contentDOM.addEventListener("compositionstart", onStart);
    view.contentDOM.addEventListener("compositionend", onEnd);
    view.contentDOM.addEventListener("blur", onBlur);
    latest.current.onReady();

    return () => {
      view.contentDOM.removeEventListener("compositionstart", onStart);
      view.contentDOM.removeEventListener("compositionend", onEnd);
      view.contentDOM.removeEventListener("blur", onBlur);
      view.destroy();
      viewRef.current = null;
    };
  }, [initialSource, fontCompartment]);

  // 字号变化（设置页 / 快捷键 / 异步加载到达）：只重配置主题，不动文档与选区。
  useEffect(() => {
    viewRef.current?.dispatch({ effects: fontCompartment.reconfigure(fontTheme(fontSize)) });
  }, [fontSize, fontCompartment]);

  return <div className="editor" ref={containerRef} />;
}
