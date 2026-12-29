# Clearner 首版内容目录

本文档是 SRS TBD-06b 的最终清单，对应 SRS §8.1–8.6。目标内容版本为 `2026.12.1`：12 个大单元、24 个小单元、24 篇教程、36 道编程练习（24 道 LESSON + 12 道 UNIT_COMPREHENSIVE）和 12 份测验。

清单确定不等于人工内容验收完成；首版内容由 Claude 起草并复核、用户本人终审，2026-12-29 人工验收通过（TBD-06a 已关闭，记录见 `phase-1-report.md` §4）。

## 学习路径

每课按 `lesson / tutorial / LESSON 练习` 表示。manifest 中的大单元顺序、unit 中的小课顺序以及综合练习引用顺序共同构成学习路径。

| 大单元 | 小课 1 | 小课 2 | 综合练习 / 测验 |
|---|---|---|---|
| 1. 第一个 C 程序 `intro-c` | `first-program` / `first-c-program` / `hello-clearner` | `compile-and-run` / `compile-run-and-errors` / `two-line-message` | `first-program-summary` / `intro-c-quiz` |
| 2. 变量与常量 `variables-constants` | `variables-output` / `printf-and-variables` / `hello-again` | `constants-and-assignment` / `const-and-assignment` / `ticket-price` | `student-profile` / `variables-constants-quiz` |
| 3. 格式化输入输出 `formatted-io` | `formatted-output` / `printf-formatting` / `format-three-values` | `input-arithmetic` / `scanf-and-arithmetic` / `sum-two-numbers` | `rectangle-report` / `formatted-io-quiz` |
| 4. 运算符与表达式 `operators-expressions` | `arithmetic-operators` / `arithmetic-and-remainder` / `box-packing` | `precedence-and-conversion` / `precedence-and-type-conversion` / `average-score` | `arithmetic-expression` / `operators-expressions-quiz` |
| 5. 分支 `branch-control` | `branching` / `branches` / `pass-or-fail` | `switch-branch` / `switch-statement` / `mini-calculator` | `bmi-report` / `branch-control-quiz` |
| 6. 循环 `loops` | `while-loops` / `while-loop-basics` / `sum-until-zero` | `for-loops` / `for-loop-and-control` / `sum-even-to-n` | `number-digit-stats` / `loops-quiz` |
| 7. 一维数组 `one-dimensional-arrays` | `array-basics` / `array-index-and-traversal` / `array-sum` | `array-statistics` / `array-min-max-and-bounds` / `array-min-max` | `array-score-summary` / `arrays-quiz` |
| 8. 函数 `functions` | `function-definition` / `function-parameters-return` / `max-of-three-function` | `function-scope` / `function-declaration-and-scope` / `rectangle-functions` | `prime-count-with-function` / `functions-quiz` |
| 9. 字符数组与字符串 `c-strings` | `char-array-basics` / `char-array-and-null-terminator` / `string-length-manual` | `string-library-input` / `string-input-and-library` / `string-compare` | `string-palindrome` / `c-strings-quiz` |
| 10. 指针入门 `pointers-intro` | `pointer-basics` / `address-and-dereference` / `pointer-read-write` | `pointer-parameters` / `pointer-parameters-swap` / `swap-two-numbers` | `sort-two-with-swap` / `pointers-intro-quiz` |
| 11. 结构体入门 `structures-intro` | `struct-definition` / `struct-members` / `student-struct-output` | `struct-arrays` / `struct-array-basics` / `struct-array-total` | `struct-top-student` / `structures-intro-quiz` |
| 12. 排错与调试入门 `debugging-intro` | `compiler-diagnostics` / `read-compiler-errors` / `debug-format-and-output` | `runtime-and-logic-debugging` / `debug-wa-and-boundaries` / `debug-loop-and-array` | `debug-score-statistics` / `debugging-intro-quiz` |

36 题的学习顺序由上表逐行展开：每单元先小课 1 练习、再小课 2 练习、最后综合练习。

## 题目考查点与边界设计

以下为制作下限，不代替各题完整的输入输出契约。每题须有 1–2 个公开用例、5–8 个隐藏用例；除无输入题外，隐藏用例应覆盖下列不同情形，不能只重复公开样例。

### 1. 第一个 C 程序

- `hello-clearner`：完整的 `main`、`printf`、换行与 `return 0`；固定输出 `Hello, Clearner!`。
- `two-line-message`：两条语句与顺序执行；固定输出两行短消息，检查行顺序、空格和末尾换行。
- `first-program-summary`：组合注释、多条输出语句和程序骨架；固定输出三行学习总结。

本单元三题均无输入，隐藏用例只能按现行规则重复同一空输入；这是已登记的内容审核项，不靠提前引入 `scanf` 规避。

### 2. 变量与常量

- `hello-again`：保留现有固定自我介绍；检查 `int`、`double`、明年年龄计算和两位小数。
- `ticket-price`：常量单价、变量数量和应付总价；固定无输入数据，要求总价由表达式计算而非直接写结果。
- `student-profile`：组合 `const`、字符、整数和实数；固定无输入档案，检查初始化和格式化输出。

本单元新增两题同样属于无输入固定输出题，重复隐藏用例已随第一单元一起通过人工审核（2026-12-29）。

### 3. 格式化输入输出

- `format-three-values`：一次读入整数、实数和字符，按指定分隔符、顺序及两位小数输出；覆盖零、负整数、实数精度和不同可见 ASCII 字符。
- `sum-two-numbers`：保留现有两数之和；覆盖正数、负数、零、边界值与两个公开样例。
- `rectangle-report`：读入长和宽，分别输出周长与面积，均保留两位小数；覆盖整数形式输入、小数、长短边相等和数据范围内较大值。

### 4. 运算符与表达式

- `box-packing`：读入物品总数和每箱容量，输出装满的箱数与剩余个数；覆盖不足一箱、恰好装满、余数、总数为零和较大值。
- `average-score`：读入三个百分制整数成绩，输出两位小数平均分；覆盖全零、满分、需要四舍五入以及不能整除的组合。
- `arithmetic-expression`：保留现有四行表达式结果；覆盖负数除法与取余、乘法优先级、括号和数据范围内较大绝对值。

### 5. 分支

- `pass-or-fail`：保留现有及格判断；必须包含 0、59、60、100。
- `mini-calculator`：保留五种运算及错误处理，改为 switch 小课练习；覆盖全部运算符、负数、除零、取余除零和非法运算符。
- `bmi-report`：保留两位小数与未舍入分类；覆盖四个分类、18.5/25.0/30.0 附近以及显示为 30.00 但仍属偏胖的输入。

### 6. 循环

- `sum-until-zero`：读入以 0 结尾的整数序列并求和，0 不列入结果；覆盖首项即 0、单多项、正负混合和和为零但序列非空。
- `sum-even-to-n`：用 `for` 累加不超过 n 的正偶数；覆盖 n=1、n=2、奇数上界、偶数上界和保证不溢出的较大 n。
- `number-digit-stats`：输出整数的十进制位数和数字和；覆盖 0、一位数、10 的幂、负数及范围内较大绝对值，负数只统计其绝对值数字。

### 7. 一维数组

- `array-sum`：读入 n 个整数到一维数组并求和；覆盖 n=1、全零、全负、正负混合和最大允许 n。
- `array-min-max`：输出数组最小值与最大值；覆盖单元素、全部相同、重复极值、全负和升降序。
- `array-score-summary`：输出平均成绩、最高分和及格人数；覆盖全不及格、全部及格、60 分边界、重复最高分和平均分保留两位小数。

### 8. 函数

- `max-of-three-function`：编写并调用三整数最大值函数；覆盖全负、全部相等、重复最大值及最大值分别位于三个参数位置。
- `rectangle-functions`：分别用函数计算矩形周长和面积；覆盖正方形、小数和数据范围内较大值，输出两位小数。
- `prime-count-with-function`：用 `is_prime` 统计闭区间素数个数；覆盖 0/1/2、区间无素数、单点区间、2 为唯一素数及平方数边界。

### 9. 字符数组与字符串

- `string-length-manual`：不用 `strlen`，遍历到 `\0` 求单个 ASCII 单词长度；覆盖长度 1、最大允许长度和含数字的组合。
- `string-compare`：用 `strcmp` 比较两个 ASCII 单词，规范输出 `-1`、`0` 或 `1`；覆盖相等、前缀、大小写不同和首个不同字符位于末尾。
- `string-palindrome`：判断单个 lowercase ASCII 单词是否回文；覆盖单字符、奇偶长度、真回文、首尾不同和仅中间不同。

### 10. 指针入门

- `pointer-read-write`：通过指向 int 的指针读取并修改值，再输出结果；覆盖零、负数和范围内边界，不引入动态内存。
- `swap-two-numbers`：用指针参数交换两个 int；覆盖相等、正负混合和顺序相反。
- `sort-two-with-swap`：复用交换函数将两个整数按升序输出；覆盖已排序、逆序、相等和负数，检查仅在需要时交换。

### 11. 结构体入门

- `student-struct-output`：定义含姓名字符数组和成绩的 Student，读入后按指定格式输出；覆盖姓名最大长度、0 分和 100 分，输入 `%s` 必须限制宽度。
- `struct-array-total`：读入 Student 数组并计算总成绩；覆盖 n=1、最大允许 n、全零、满分和重复姓名。
- `struct-top-student`：输出最高分学生姓名与成绩，同分时保留最先出现者；覆盖 n=1、中间最高分、末尾最高分、并列最高和全部同分。

### 12. 排错与调试入门

- `debug-format-and-output`：修复可编译但输出精度/格式错误的平均成绩程序；覆盖能整除、不能整除和四舍五入，模板不得用错误格式占位符触发未定义行为。
- `debug-loop-and-array`：修复少处理数组末元素的 `i < n - 1` 循环边界；覆盖 n=1、n=2 和最大允许 n，不用越界读写制造不稳定故障。
- `debug-score-statistics`：综合修复可编译的统计逻辑错误，包括 60 分判断、最大值初始化和平均成绩计算；覆盖全零、全同、全不及格及边界组合。

故意产生 CE 的代码只放在调试教程的普通 `c` 围栏；所有学生模板仍须通过 content-lint 的编译检查。

## 教程与测验要求

- 每课一篇 5–10 分钟中文短教程，只依赖本单元及此前已经讲解的知识。
- 每篇至少一个符合 C17 的 `c runnable` 示例，带输入时提供 `input`，可确定输出时提供 `expected`；每篇至少一个常见错误。
- 标题使用显式稳定锚点；错误示例使用普通围栏，不让 lint 把故意错误代码当作可运行示例。
- 每份测验恰好 10 题、每题 10 分、总分 100、60 分及格，覆盖本单元两课，不使用超出本单元或依赖实现细节的知识点。
- 练习难度只使用现有 `INTRO` / `BASIC`；新增题目不得要求修改判题核心、Schema 或存储结构。

## 现有资源与版本兼容

- 保留 `intro-c`、`variables-output`、`input-arithmetic`、`branching` 及现有三个 tutorialId。
- 保留 `hello-again`、`sum-two-numbers`、`pass-or-fail`、`arithmetic-expression`、`bmi-report`、`mini-calculator` 六个 problemId。
- `mini-calculator` 从 UNIT_COMPREHENSIVE 改为 `switch-branch` 的 LESSON；`bmi-report` 成为 `branch-control` 综合练习；`arithmetic-expression` 成为 `operators-expressions` 综合练习。
- `intro-c-quiz` 保留 quizId，但内容全部收敛到第一单元。
- 内容版本从 `2026.12` 升级为 `2026.12.1` 后，旧完成记录只显示 `contentUpdated`，不撤销完成；不做数据库迁移。

## 首版范围外

多维数组、静态变量、动态内存、复杂指针运算、递归、链表、二叉树、联合体、函数指针、位掩码、复杂预处理器和文件操作不在本次独立扩题范围内。learn-c.org 的对应章节只用于识别后续候选主题，不因参考网站而自动扩大 SRS 首版范围。
