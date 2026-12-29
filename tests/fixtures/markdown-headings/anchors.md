双解析器夹具：Rust `parse_headings`（crates/content/src/markdown.rs）与前端 `remarkExplicitAnchors`
必须从本文件得到同一组标题（expected.json）。本文件故意不符合内容包的标题约定（无锚点、一级标题、
大写 ID）：它只测解析器，不进 content/，也不被 content-lint 检查。

## 二级标题 {#level-two}

正文一段，行内代码里的 `## 不是标题 {#inline-code}` 也不是标题。

### 三级标题 {#level-three}

```c
#include <stdio.h>
## 围栏里的标题 {#in-fence}
```

  ## 两个空格缩进 {#indented}

## 行内 `code` 与 **粗体** {#inline}

## 参见 [链接](https://example.com) {#with-link}

## 大写 {#Bad_Id}

## 非行尾 {#mid} 文字

## 无锚点

## 标题{#attached}

## 标签页隔开	{#tab-separated}

## 行尾空格 {#trailing-space}   

## 标题 {#first} {#second}

##

#hashtag 不是标题
####### 七级也不是标题

## 最后一个 {#last}

```c
# 未闭合围栏延伸到文末：# 不是标题 {#unterminated}
