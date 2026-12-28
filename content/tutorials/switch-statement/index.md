当程序要根据一个整数或字符的固定取值选择路线时，`switch` 能把各个入口整齐地列出来。例如把 1 到 7 映射为星期，或把 `+`、`-`、`*` 映射为不同运算。这一讲学习它的结构、`break` 和 `default`。

## switch 的基本结构 {#syntax}

```c
switch (表达式) {
case 常量1:
    /* 表达式等于常量1时执行的语句 */
    break;
case 常量2:
    /* 表达式等于常量2时执行的语句 */
    break;
default:
    /* 没有 case 匹配时执行的语句 */
    break;
}
```

- 括号中的表达式应是整数类型，入门阶段常用 `int` 或 `char`；`double` 不能作为 `switch` 的控制表达式。
- `case` 后面必须是常量表达式，如 `2`、`'A'`，不能写变量或 `x > 60` 这样的条件。
- `case` 只是入口标号。找到相等项后，程序从那里开始执行。
- `default` 处理所有没有匹配到 `case` 的情况。它可以省略，但保留一个明确的兜底分支通常更稳妥。

范围判断不是 `switch` 的强项。例如“60 分以上及格”应使用 `if (score >= 60)`，不能写 `case >= 60:`。

## break 与贯穿 {#break}

`break` 会结束整个 `switch`。如果漏写，程序不会在 `case` 末尾自动停下，而会继续执行后面的语句，这叫作**贯穿**。

```c
int level = 1;
switch (level) {
case 1:
    printf("first\n");
case 2:
    printf("second\n");
    break;
default:
    printf("other\n");
    break;
}
```

这里从 `case 1` 进入，先输出 `first`，再贯穿到 `case 2` 输出 `second`，遇到 `break` 才结束。若本意是只输出一行，就必须在第一个分支末尾补上 `break`。

贯穿并非永远是错误。多个固定取值需要执行同一段代码时，可以把 `case` 连写：

```c
case 6:
case 7:
    printf("weekend\n");
    break;
```

输入 6 时，`case 6` 下没有语句，于是自然进入 `case 7`；输入 7 则直接从 `case 7` 进入，两种情况得到相同结果。

## 完整示例：判断星期类型 {#weekday-example}

```c runnable
#include <stdio.h>

int main(void) {
    int day = 0;

    scanf("%d", &day);
    switch (day) {
    case 1:
    case 2:
    case 3:
    case 4:
    case 5:
        printf("weekday\n");
        break;
    case 6:
    case 7:
        printf("weekend\n");
        break;
    default:
        printf("invalid\n");
        break;
    }
    return 0;
}
```

```input
7
```

```expected
weekend
```

输入 `3` 会从 `case 3` 一直走到工作日共有的输出语句；输入 `0` 或 `8` 没有对应 `case`，便进入 `default`。每一组输出后都有 `break`，不会继续执行其它组。

## 用字符选择运算 {#char-cases}

字符常量也可以作为 `case` 标号。假设运算符保存在 `char op` 中，可以这样分派：

```c
switch (op) {
case '+':
    printf("%d\n", a + b);
    break;
case '-':
    printf("%d\n", a - b);
    break;
default:
    printf("unknown operator\n");
    break;
}
```

`case '+':` 使用单引号，表示一个字符常量；`case "+":` 使用双引号，表示字符串，不能这样写。

读取运算符时常用 `scanf(" %c %d %d", &op, &a, &b);`。`%c` 前的空格会跳过运算符之前的空格和换行，避免把空白字符误读进 `op`。

在 `case` 内仍然可以使用已经学过的 `if`。例如除法分支要先检查 `b == 0`，为 `0` 时输出错误信息，否则才计算 `a / b`。`switch` 负责选择运算符，`if` 负责检查该运算的附加条件，两者可以自然配合。

## 动手练习 {#practice}

配套练习「迷你计算器」要求支持 `+`、`-`、`*`、`/`、`%` 五种字符运算，并处理两类错误：非法运算符，以及除法或取余时除数为 `0`。

建议先搭好 `switch (op)` 和五个 `case`，再补 `default`，最后只在 `/` 与 `%` 分支内部加入除零判断。用 `+ 3 4`、`/ -7 2`、`% 5 0`、`? 1 2` 分别检查正常运算、负数规则、除零与兜底分支，同时检查每个分支是否按时 `break`。

## 常见错误 {#mistakes}

**1. 漏写 `break`。** 结果常常是多输出几行。逐组检查分支末尾；只有为了让多个取值共享代码时，才故意省略中间空 `case` 的 `break`。

**2. 在 `case` 后写变量或范围。** `case n:` 和 `case x > 60:` 都不符合固定常量的要求。变量比较或区间判断应改用 `if`。

**3. 对 `double` 使用 `switch`。** `switch (price)` 中若 `price` 是 `double`，无法通过编译。固定菜单编号可用 `int`，单个运算符可用 `char`。

**4. 字符常量用了双引号。** 应写 `case '*':`，不是 `case "*":`。同时注意 `* 6 7` 中的 `*` 是输入字符，不是乘法表达式本身。

**5. 以为 `default` 能替代所有检查。** `default` 只处理没有匹配的运算符；若 `op` 是 `/`，它已经进入对应 `case`，除零检查仍要在该分支内完成。

**6. 重复写相同标号。** 同一个 `switch` 中两个相同的 `case` 会造成编译错误。多个取值需要相同处理时，应分别写不同的 `case`，再共享一段语句。
