//! Markdown 结构扫描：只认本仓库内容约定需要的那一部分——ATX 标题与反引号围栏代码块。
//!
//! 不引入完整 Markdown 解析器：教程正文由前端 `react-markdown` 渲染，这里只需要在加载期
//! 拿到标题锚点（阅读位置、目录）与可运行示例（content-lint 回归）。C 教程里 `#include`
//! 行以 `#` 开头，因此**必须**先识别围栏，再在围栏之外找标题。
//!
//! 约定（与前端 `remarkExplicitAnchors` 插件一致，改一处要同步另一处）：
//! - 标题：`## 标题文字 {#anchor-id}`，`{#id}` 必须是行尾最后一个记号；
//! - 可运行示例：info string 为 ```` ```c runnable ````，其后可紧跟 ```` ```input ```` 与
//!   ```` ```expected ```` 围栏（中间只允许空行）。

use crate::ids::is_valid_id;

/// 一个围栏代码块；`line` 为开栏行的 1 起行号。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fence {
    /// 开栏行 ```` ``` ```` 之后的全部文字（已去首尾空白）。
    pub info: String,
    /// `info` 的第一个记号，即语言。
    pub lang: String,
    /// 围栏内的正文（行以 `\n` 连接，不含末尾换行）。
    pub body: String,
    pub line: usize,
}

/// 一个 ATX 标题；`anchor` 为 `{#id}` 解析结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// 1–6。
    pub level: u8,
    /// 去掉 `{#id}` 之后的标题文字。
    pub text: String,
    pub anchor: Option<String>,
    /// 1 起行号。
    pub line: usize,
}

/// 教程里标记为可运行的示例。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunnableExample {
    /// `c runnable` 围栏的 1 起行号。
    pub line: usize,
    pub code: String,
    pub input: Option<String>,
    pub expected: Option<String>,
}

/// 扫描全部围栏代码块；未闭合的围栏按 `CommonMark` 规则延伸到文末。
pub fn scan_fences(markdown: &str) -> Vec<Fence> {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut fences = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let Some(info) = fence_open(lines[index]) else {
            index += 1;
            continue;
        };
        let open_line = index + 1;
        let mut body = Vec::new();
        index += 1;
        while index < lines.len() && !is_fence_close(lines[index]) {
            body.push(lines[index]);
            index += 1;
        }
        // 跳过闭栏行（若有）。
        index += 1;
        let info = info.trim();
        fences.push(Fence {
            info: info.to_string(),
            lang: info
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_string(),
            body: body.join("\n"),
            line: open_line,
        });
    }
    fences
}

/// 解析围栏之外的 ATX 标题；Setext（下划线）标题不在约定内，不识别。
pub fn parse_headings(markdown: &str) -> Vec<Heading> {
    let in_fence = fenced_lines(markdown);
    let mut headings = Vec::new();
    for (index, line) in markdown.lines().enumerate() {
        if in_fence[index] {
            continue;
        }
        let trimmed = line.trim_start();
        let level = trimmed.chars().take_while(|c| *c == '#').count();
        if level == 0 || level > 6 {
            continue;
        }
        let rest = &trimmed[level..];
        if !(rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t')) {
            continue;
        }
        let raw = rest.trim();
        let (text, anchor) = split_anchor(raw);
        headings.push(Heading {
            level: u8::try_from(level).unwrap_or(6),
            text: text.to_string(),
            anchor: anchor.map(ToOwned::to_owned),
            line: index + 1,
        });
    }
    headings
}

/// 提取教程里的可运行示例。
pub fn runnable_examples(markdown: &str) -> Vec<RunnableExample> {
    let fences = scan_fences(markdown);
    let mut examples = Vec::new();
    let mut index = 0;
    while index < fences.len() {
        let fence = &fences[index];
        let runnable = fence.lang == "c" && fence.info.split_whitespace().any(|t| t == "runnable");
        if !runnable {
            index += 1;
            continue;
        }
        let mut example = RunnableExample {
            line: fence.line,
            code: fence.body.clone(),
            input: None,
            expected: None,
        };
        let mut next = index + 1;
        while next < fences.len() && next <= index + 2 {
            let follower = &fences[next];
            match follower.lang.as_str() {
                "input" => example.input = Some(follower.body.clone()),
                "expected" | "output" => example.expected = Some(follower.body.clone()),
                _ => break,
            }
            next += 1;
        }
        examples.push(example);
        index = next;
    }
    examples
}

/// 行是否为开栏（允许最多 3 个空格缩进）；返回 info string。
fn fence_open(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    if line.len() - trimmed.len() > 3 || !trimmed.starts_with("```") {
        return None;
    }
    Some(&trimmed[3..])
}

fn is_fence_close(line: &str) -> bool {
    let trimmed = line.trim_start();
    line.len() - trimmed.len() <= 3
        && trimmed.starts_with("```")
        && trimmed[3..].trim_start_matches('`').trim().is_empty()
}

/// 标记每一行是否处于围栏内（含开栏 / 闭栏行）。
fn fenced_lines(markdown: &str) -> Vec<bool> {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut flags = vec![false; lines.len()];
    let mut index = 0;
    while index < lines.len() {
        if fence_open(lines[index]).is_some() {
            flags[index] = true;
            index += 1;
            while index < lines.len() {
                flags[index] = true;
                if is_fence_close(lines[index]) {
                    break;
                }
                index += 1;
            }
        }
        index += 1;
    }
    flags
}

/// 拆掉行尾的 `{#anchor-id}`；ID 不合法时视为普通文字（由校验阶段报告）。
fn split_anchor(raw: &str) -> (&str, Option<&str>) {
    if !raw.ends_with('}') {
        return (raw, None);
    }
    let Some(open) = raw.rfind("{#") else {
        return (raw, None);
    };
    let id = &raw[open + 2..raw.len() - 1];
    if !is_valid_id(id) {
        return (raw, None);
    }
    (raw[..open].trim_end(), Some(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_inside_fences_are_not_headings() {
        let markdown =
            "#include 不是标题\n\n```c\n#include <stdio.h>\n```\n\n## 变量 {#variables}\n";
        let headings = parse_headings(markdown);
        assert_eq!(headings.len(), 1);
        assert_eq!(headings[0].anchor.as_deref(), Some("variables"));
        assert_eq!(headings[0].text, "变量");
        assert_eq!(headings[0].line, 7);
    }

    #[test]
    fn anchor_must_be_a_valid_id_at_line_end() {
        let headings =
            parse_headings("## 无锚点\n## 大写 {#Bad}\n## 非行尾 {#a} 文字\n### 嵌套 {#a-b}\n");
        let anchors: Vec<Option<&str>> = headings.iter().map(|h| h.anchor.as_deref()).collect();
        assert_eq!(anchors, vec![None, None, None, Some("a-b")]);
        assert_eq!(headings[1].text, "大写 {#Bad}");
    }

    #[test]
    fn hash_without_space_is_not_a_heading_and_indent_is_allowed() {
        assert_eq!(parse_headings("#hashtag\n####### 七级\n"), [] as [_; 0]);
        assert_eq!(
            parse_headings("   ## 缩进标题 {#ind}\n")[0]
                .anchor
                .as_deref(),
            Some("ind")
        );
    }

    #[test]
    fn scans_fences_and_extracts_runnable_examples() {
        let markdown = "\
前文
```c runnable
int main(void) { return 0; }
```

```input
1 2
```

```expected
3
```
```c
int not_runnable;
```
```python runnable
print(1)
```
";
        let fences = scan_fences(markdown);
        assert_eq!(fences.len(), 5);
        assert_eq!(fences[0].lang, "c");
        assert_eq!(fences[0].info, "c runnable");
        assert_eq!(fences[0].line, 2);
        assert_eq!(fences[0].body, "int main(void) { return 0; }");

        let examples = runnable_examples(markdown);
        assert_eq!(examples.len(), 1);
        assert_eq!(examples[0].input.as_deref(), Some("1 2"));
        assert_eq!(examples[0].expected.as_deref(), Some("3"));
    }

    #[test]
    fn unterminated_fence_runs_to_end_of_file() {
        let fences = scan_fences("```c\nint x;\n");
        assert_eq!(fences.len(), 1);
        assert_eq!(fences[0].body, "int x;");
        assert_eq!(parse_headings("```c\n# not heading\n"), [] as [_; 0]);
    }
}
