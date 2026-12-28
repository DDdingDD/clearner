# Schema 反向夹具（`tests/fixtures/schema-negative`）

`tools/content-lint` 的 ① 用 `schemas/*.json` 校验内容包；这里放的是**必须被拒绝**的文档，
证明 Schema 不是摆设（架构 §13.2 第 1 条的反向测试）。

## 目录约定

```text
schema-negative/<schema>/*.json            以 schemas/<schema>.json 的根模式校验，必须不通过
schema-negative/problem/<def>/*.json       以 schemas/problem.json 的 $defs.<def> 子模式校验，必须不通过
                                          （def 目前只有 hints、caseSet，对应 hints.json 与 tests/*.json）
```

文件名说明破坏了哪条规则；每个文件只破坏一条，便于从失败信息直接定位到 Schema 的某个约束。
反向用例由 `cargo test -p content-lint --test lint` 驱动：遍历本目录，逐个编译并断言 `is_valid() == false`；
同时断言 `tests/fixtures/content/valid-minimal` 里的每个 JSON 都通过对应 Schema（正向）。
