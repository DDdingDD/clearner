前面的程序都是从上到下一路执行到底。但现实问题经常要“看情况”：分数够了才算通过，年份满足条件才是闰年。分支语句让程序根据条件的真假，选择执行哪一段代码。

## 程序怎样做选择 {#why}

条件本质上是一个表达式，C 里对“真假”的规定非常简单：值非 0 就是真，值是 0 就是假。关系运算和逻辑运算的结果只有两种：`1` 表示真，`0` 表示假。

所以 `if (1)` 永远成立，`if (0)` 永远不成立，而 `if (x)` 等价于 `if (x != 0)`。入门阶段建议把条件写成完整的关系表达式，读起来最清楚。

## if 语句 {#if}

```c
if (条件) {
    条件为真时执行的语句;
}
```

- 条件两边的圆括号不能省。
- 条件为真时执行花括号里的内容，为假时整段跳过，程序继续往下走。
- 即使花括号里只有一条语句，也建议把花括号写上，原因见常见错误。

下面这个程序读入一个分数，只在及格时打印 `pass`；最后的 `done` 无论及不及格都会打印：

```c runnable
#include <stdio.h>

int main(void) {
    int score = 0;

    scanf("%d", &score);
    if (score >= 60) {
        printf("pass\n");
    }
    printf("done\n");
    return 0;
}
```

```input
75
```

```expected
pass
done
```

如果把输入换成 `40`，第一行就不会出现，输出只有 `done`。

## else 与 else if {#else-if}

`else` 紧跟在 `if` 后面：条件为假时执行 `else` 里的内容，两者必定走其一，这是最简单的两选一。

要区分的情况多于两种时，用 `else if` 串起来，从上到下逐个判断，命中一个就跳过其余所有分支：

```c
if (score >= 90) {
    printf("A\n");
} else if (score >= 80) {
    printf("B\n");
} else {
    printf("C\n");
}
```

关键点：条件是**从上往下**依次检查的。能走到 `score >= 80` 这一行，说明 `score >= 90` 已经不成立，所以不必再写 `score < 90 && score >= 80`。

```c runnable
#include <stdio.h>

int main(void) {
    int score = 0;

    scanf("%d", &score);
    if (score >= 90) {
        printf("A\n");
    } else if (score >= 80) {
        printf("B\n");
    } else if (score >= 60) {
        printf("C\n");
    } else {
        printf("D\n");
    }
    return 0;
}
```

```input
85
```

```expected
B
```

输入 `85` 时，第一个条件不成立，第二个条件成立，于是只打印 `B`，后面两个分支都不再判断。

## 关系运算符 {#relational}

| 运算符 | 含义 | 例子（a = 3，b = 5） | 结果 |
|---|---|---|---|
| `==` | 等于 | `a == b` | `0` |
| `!=` | 不等于 | `a != b` | `1` |
| `<` | 小于 | `a < b` | `1` |
| `<=` | 小于或等于 | `a <= 3` | `1` |
| `>` | 大于 | `a > b` | `0` |
| `>=` | 大于或等于 | `b >= 5` | `1` |

`==` 和 `=` 完全是两回事：`=` 是赋值，`==` 是判断相等。`if (a = 5)` 是合法的 C 代码，它把 5 赋给 `a`，整个表达式的值是 5（非 0），条件永远为真。这是一个能通过编译的逻辑错误，编译器通常会给出警告，看到 assignment used as truth value 就要检查是不是把 `==` 写成了 `=`。

## 逻辑运算符 {#logical}

| 运算符 | 含义 | 真假规则 |
|---|---|---|
| `&&` | 与 | 两边都为真才是真 |
| `||` | 或 | 有一边为真就是真 |
| `!` | 非 | 真变假，假变真 |

- `&&` 和 `||` 会短路：左边已经能确定结果时，右边不再计算。入门阶段记住“右边可能不执行”就够了。
- 判断范围要写 `x >= 1 && x <= 100`，不能写 `1 <= x <= 100`。后者先算 `1 <= x` 得到 0 或 1，再拿它和 100 比较，结果永远是真。

闰年的判断是逻辑运算的经典例子：能被 400 整除，或者能被 4 整除但不能被 100 整除。

```c runnable
#include <stdio.h>

int main(void) {
    int year = 0;

    scanf("%d", &year);
    if (year % 400 == 0 || (year % 4 == 0 && year % 100 != 0)) {
        printf("%d is a leap year\n", year);
    } else {
        printf("%d is not a leap year\n", year);
    }
    return 0;
}
```

```input
2024
```

```expected
2024 is a leap year
```

输入 `1900` 时输出 `1900 is not a leap year`：它能被 4 和 100 整除，但不满足前半个条件，也不满足后半个条件里“不能被 100 整除”的要求。

## 嵌套分支 {#nested}

分支里面还可以再放分支。判断“成年人且持票”这类两层条件时，嵌套往往比一个很长的条件更容易读：

```c runnable
#include <stdio.h>

int main(void) {
    int age = 0;
    int has_ticket = 0;

    scanf("%d %d", &age, &has_ticket);
    if (age >= 18) {
        if (has_ticket == 1) {
            printf("enter\n");
        } else {
            printf("buy ticket\n");
        }
    } else {
        printf("too young\n");
    }
    return 0;
}
```

```input
18 0
```

```expected
buy ticket
```

嵌套时最容易出错的是 `else` 的归属。规则只有一条：`else` 与它上面最近的、还没有配对的 `if` 配对，和缩进完全没有关系。缩进是写给人看的，编译器只认括号结构，所以每一层都写花括号，就不会有歧义。

## switch 语句 {#switch}

当变量只和若干个常量比较时，`switch` 比一长串 `else if` 清楚。它的结构是：括号里写表达式，花括号里列出若干个 `case 常量:` 分支，每个分支用 `break` 结束，最后可以用一个 `default` 兜底。

- `switch` 括号里必须是整数类型的表达式（`int`、`char`），`double` 不能用于 `switch`。
- `case` 后面必须是常量表达式，比如 `1` 或 `'A'`，不能写变量，也不能写范围。
- `break` 会结束整个 `switch`。漏写 `break` 时，程序会继续执行下一个分支里的语句，这种行为叫做贯穿。
- 多个 `case` 连写（`case 6:` 紧跟 `case 7:`）是贯穿的合理用法，表示这两种情况做同一件事。
- `default` 处理所有没被列出的情况，可以省略，但建议总是写上。

贯穿在非故意的情况下就是错误。下面这段代码故意不写 `break`，用来观察现象：

```c
int level = 1;
switch (level) {
    case 1:
        printf("first\n");
    case 2:
        printf("second\n");
    default:
        printf("end\n");
}
```

`level` 为 1 时，从 `case 1` 开始一路执行到 `switch` 结束，输出 `first`、`second`、`end` 三行；`level` 为 2 时输出 `second`、`end` 两行。如果本意是只输出一行，就必须给每个分支补上 `break`。

```c runnable
#include <stdio.h>

int main(void) {
    int day = 0;

    scanf("%d", &day);
    switch (day) {
        case 6:
        case 7:
            printf("weekend\n");
            break;
        case 1:
            printf("monday\n");
            break;
        default:
            printf("weekday\n");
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

输入 `3` 时两个 `case` 都不匹配，走 `default`，输出 `weekday`。

## 动手练习 {#practice}

练习任务：读入一个 0 到 100 的整数分数，按下面的规则输出等级，分数超出 0 到 100 时输出 `invalid`。

| 分数 | 输出 |
|---|---|
| 90 及以上 | `A` |
| 80 到 89 | `B` |
| 60 到 79 | `C` |
| 60 以下 | `D` |

先用 `if`、`else if`、`else` 实现，注意范围检查要放在最前面。写完再想一想：这道题为什么不适合用 `switch`？提示是 `case` 后面只能列常量，不能写范围。独立完成并自查后，再进入本讲配套练习「及格了吗」巩固基础分支。

## 常见错误 {#mistakes}

**1. 把 `==` 写成 `=`。** `if (score = 60)` 是赋值，条件永远为真，而且会把 `score` 改成 60。判断相等必须写两个等号。

**2. 漏写花括号。** `if` 只管紧随其后的一条语句，缩进不会改变这个事实：

```c
if (score >= 60)
    printf("pass\n");
    printf("done\n");   /* 缩进骗人：这一行不受 if 控制，总会执行 */
```

**3. `if` 后面多写一个分号。** 分号本身是一条空语句，它成了 `if` 的全部内容：

```c
if (score >= 60);       /* 条件为真时执行空语句，什么也不做 */
{
    printf("pass\n");   /* 这个花括号块无条件执行 */
}
```

编译器通常会提示 empty body，看到这个警告就去检查 `if` 后面是不是多了分号。

**4. 靠缩进判断 `else` 的归属。** `else` 永远和上面最近的、未配对的 `if` 配对。嵌套时每层都写花括号。

**5. 用数学写法表达范围。** `if (1 <= x <= 100)` 能编译，但结果永远是真，因为 `1 <= x` 的值只能是 0 或 1，都小于 100。要写成 `x >= 1 && x <= 100`。

**6. 忘记 `break`。** `switch` 的某个分支漏写 `break`，会继续执行下一个分支，多输出内容。每写一个 `case` 都检查结尾，除非你确实需要贯穿。

**7. `case` 里写变量或范围。** `case n:`、`case n > 90:` 都无法编译，`case` 后面只能是常量。需要判断范围时用 `if`。

**8. `else` 单独出现。** `else` 必须紧跟在一个 `if` 或 `else if` 之后，中间不能插入其它语句，否则编译报错。
