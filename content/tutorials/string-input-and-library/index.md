手动遍历能看清字符串的每个字符，标准库则提供常用的字符串操作。本讲学习如何限制 `scanf` 的读入宽度，并使用 `string.h` 中的 `strlen`、`strcmp`、`strcpy` 和 `strcat`。所有操作都以字符串正确保存 `\0`、数组容量足够为前提。

## 用宽度限制读入单个单词 {#bounded-input}

不含空白的单词可以用 `%s` 读入字符数组。格式串中必须写出最大可见字符数，让输入长度与数组容量对应：

```c
char word[51];
scanf("%50s", word);
```

`%50s` 最多读入 `50` 个非空白字符，然后在后面写入 `\0`；`word[51]` 恰好能容纳这 `50` 个字符和结尾符。宽度数字应比数组容量小 `1`，不能随意写一个大于剩余空间的数。

字符数组用于 `%s` 时直接写数组名 `word`，不像读入单个 `int` 那样写 `&`。`scanf` 会把输入存入数组，并从开头构造以 `\0` 结尾的字符串。

`%s` 读入的是一个单词：空格、制表符和换行都会分隔输入。本单元题目保证输入是不含空白的 ASCII 单词，因此不需要处理整行文本。

两个单词可以一次读入：

```c
char first[51];
char second[51];
scanf("%50s %50s", first, second);
```

两个数组各自最多保存 `50` 个可见字符，并各自保留一个 `\0`。

## strlen 得到可见字符数 {#strlen}

包含头文件 `<string.h>` 后，`strlen(word)` 返回从开头到第一个 `\0` 之前的字符个数，结尾符本身不计入长度：

```c
#include <string.h>

int length = (int)strlen(word);
```

若 `word` 保存 `Clearner`，结果就是 `8`。本课程把单词最大长度限制为 `50`，所以结果可以安全转换为 `int` 保存。

`strlen` 不会返回数组容量，也不会寻找第二个 `\0`。调用前必须确保字符数组中存在有效的字符串结尾符。配套小课练习要求手动遍历时，不能用它替代自己的循环。

## strcmp 比较字典顺序 {#strcmp}

`strcmp(first, second)` 按 ASCII 字符顺序逐项比较两个字符串：

- 第一个字符串较小时，返回小于 `0` 的值；
- 两个字符串完全相同时，返回 `0`；
- 第一个字符串较大时，返回大于 `0` 的值。

比较从双方下标 `0` 开始。若某个位置字符不同，就由这一对字符决定结果；若一直相同且其中一方先结束，较短的字符串较小。例如 `abc` 小于 `abcd`，`test` 大于 `tess`。

ASCII 顺序中，大写字母与小写字母不是同一个字符，比较时不会自动忽略大小写。数字字符也按字符参与比较，并不是把整串数字转换成整数。

库函数只保证返回值的符号，不保证较小就固定返回 `-1`、较大就固定返回 `1`。若题目要求规范输出这三种整数，应先保存结果，再按符号分支：

```c
int comparison = strcmp(first, second);
int result = 0;

if (comparison < 0) {
    result = -1;
} else if (comparison > 0) {
    result = 1;
}
```

`comparison == 0` 时，`result` 保持初始值 `0`。

## strcpy 与 strcat 要核对目标容量 {#copy-and-concat}

`strcpy(destination, source)` 把 `source` 的字符串复制到 `destination`，包括末尾的 `\0`。目标数组必须有足够容量。例如源数组最多有 `50` 个可见字符时，目标也至少要有 `51` 个位置。

`strcat(destination, source)` 把 `source` 接到 `destination` 当前字符串的末尾，并重新写入结尾符。目标不仅要装得下原字符串，还要装得下追加内容和最后的 `\0`。

假设 `first` 与 `second` 都最多有 `50` 个可见字符，下面的目标容量足够保存二者直接拼接的结果：

```c
char combined[101];
strcpy(combined, first);
strcat(combined, second);
```

最多是 `50 + 50` 个可见字符，再加一个 `\0`，共 `101` 个位置。`strcat` 不会替你扩大数组；追加前必须由程序设计保证容量。

## 完整示例：长度与拼接 {#complete-example}

下面的程序读入两个各不超过 `50` 个字符的单词，依次输出两个长度和直接拼接后的字符串。

```c runnable
#include <stdio.h>
#include <string.h>

int main(void)
{
    char first[51];
    char second[51];
    char combined[101];
    int first_length = 0;
    int second_length = 0;

    scanf("%50s %50s", first, second);
    first_length = (int)strlen(first);
    second_length = (int)strlen(second);

    strcpy(combined, first);
    strcat(combined, second);

    printf("%d\n", first_length);
    printf("%d\n", second_length);
    printf("%s\n", combined);
    return 0;
}
```

```input
Clearner 2026
```

```expected
8
4
Clearner2026
```

`first` 的长度为 `8`，`second` 的长度为 `4`。`strcpy` 先把 `Clearner` 与结尾符复制到 `combined`，`strcat` 再从原结尾符所在位置接入 `2026`，最终形成长度 `12` 的 `Clearner2026`。目标容量 `101` 对本例和题目允许的最大输入都足够。

## 动手练习 {#practice}

配套练习「规范比较两个字符串」要求读入两个 ASCII 单词，用 `strcmp` 比较，并只输出 `-1`、`0` 或 `1`。

两个输入数组都可以声明为 `char[51]`，读入格式分别使用 `%50s`。调用 `strcmp` 后不要直接输出它的原始返回值，而是按“小于零、等于零、大于零”三种情况转换成题目要求的整数。

自查至少覆盖完全相同、一个单词是另一个的前缀、大小写不同，以及直到最后一个字符才出现差异。前缀情形要想到结尾符也参与确定先后：较短单词在共同字符全部相同时较小。

## 常见错误 {#mistakes}

**1. scanf 宽度与数组容量不配套。** 最多保存 `50` 个可见字符时，应使用 `char word[51]` 和 `%50s`。结尾符也必须占一个位置。

**2. 把字符数组输入写成单个数值变量的形式。** 使用 `%s` 读入数组时写数组名，不要在格式串和参数中混用不匹配的写法。

**3. 把 strlen 当成数组容量。** `strlen` 只数当前字符串中 `\0` 之前的字符。容量由声明决定，长度会随内容改变。

**4. 直接输出 strcmp 的原始值。** 原始值只保证符号。题目要求 `-1`、`0`、`1` 时，必须自行按符号规范化。

**5. 忽略前缀和大小写。** 共同部分相同但一方先结束时，较短字符串较小；大小写不同会直接产生差异，不会自动视为相等。

**6. strcpy 或 strcat 的目标太小。** 复制需要源字符串长度加一，拼接需要两个可见长度之和再加一。先由输入上限和数组声明证明容量足够，再调用。

单元综合练习会把字符串长度与双向遍历结合起来：同时比较首尾字符，并逐步向中间移动，判断小写 ASCII 单词是否为回文。
