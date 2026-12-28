一名学生的姓名和成绩属于同一条记录，但类型并不相同。结构体可以把多个相关成员组合成一个整体。本讲定义带姓名与成绩的 `Student`，学习声明结构体变量、限制字符串输入宽度以及用点运算符访问成员。

## 把相关数据定义成结构体 {#definition}

下面的定义描述了学生记录的结构：

```c
struct Student {
    char name[21];
    int score;
};
```

`struct Student` 是类型名。花括号中列出了两个成员：`name` 是字符数组，保存不含空白的 ASCII 姓名；`score` 是整数成绩。定义末尾的分号不能省略。

姓名单独是一个字符数组，最长保存 `20` 个可见字符。数组容量写成 `21`，多出的一个位置用于保存字符串结尾符 `\0`。本讲沿用字符数组单元的规则，姓名不包含空格。

结构体定义只说明这种记录包含哪些成员，还没有声明一名具体学生。可以把它理解为对数据形状的约定，随后再用这个类型创建变量。

## 声明变量并访问成员 {#member-access}

声明并初始化一名学生：

```c
struct Student student = {"Amy", 0};
```

`student` 是一个结构体变量，内部同时具有 `name` 和 `score`。使用点运算符 `.` 访问它的成员：

```c
student.score = 88;
printf("%s\n", student.name);
printf("%d\n", student.score);
```

`student.score` 可以像普通 `int` 一样赋值、读取和参与比较；`student.name` 则按照字符数组的方式使用。点号左边是结构体变量，右边是定义中写过的成员名，顺序不能颠倒。

声明时的初始化列表按成员定义顺序给出初始值。例如把成绩初始值改为 `90`：

```c
struct Student student = {"Amy", 90};
```

这会把 `name` 初始化为 `Amy`，把 `score` 初始化为 `90`。运行时读入的题目则通常先声明，再用 `scanf` 填充成员。

## 安全读入姓名与成绩 {#input}

读入 `int` 成员时需要它的地址，因此写 `&student.score`。姓名字符数组用于 `%s` 时直接写 `student.name`，并必须限制最大宽度：

```c
scanf("%20s %d", student.name, &student.score);
```

`%20s` 最多读入 `20` 个非空白字符，然后写入 `\0`，正好与 `name[21]` 配套。不能写 `%21s`，也不能省略宽度；输入契约即使保证姓名通常很短，读入代码仍应按数组容量设限。

格式串中的空格把姓名和成绩分开，实际输入可以写成 `Amy 90`。`student.name` 对应第一个转换，`&student.score` 对应第二个转换，顺序与题面一致。

读入完成后，两个值都保存在同一个 `student` 中。输出时分别写 `student.name` 和 `student.score`，不需要额外复制到两个独立变量。

## 完整示例：读入并输出一名学生 {#complete-example}

```c runnable
#include <stdio.h>

struct Student {
    char name[21];
    int score;
};

int main(void)
{
    struct Student student;

    scanf("%20s %d", student.name, &student.score);
    printf("%s %d\n", student.name, student.score);
    return 0;
}
```

```input
Amy 90
```

```expected
Amy 90
```

输入时，`Amy` 和结尾符保存在 `student.name` 中，整数 `90` 保存在 `student.score` 中。输出语句用一次 `printf` 依次访问两个成员，格式串 `%s %d\n` 决定姓名、空格、成绩和换行的最终形态。

如果把成绩改为 `0`，成员访问方式完全不变。结构体负责组合数据，具体输入范围与输出格式仍由题目契约规定。

## 动手练习 {#practice}

配套练习「输出学生结构体」要求保留给定的 `struct Student` 定义，读入一名学生的姓名与百分制成绩，再按“姓名、空格、成绩、换行”输出。

先核对 `name[21]` 对应的 `%20s`，再核对整数成员前的 `&`。输出可以直接使用 `printf("%s %d\n", student.name, student.score);` 所体现的成员顺序，但不要添加标签、冒号或额外提示。

自查至少包括单字符姓名、恰好 `20` 个字符的姓名、`0` 分和 `100` 分。最长姓名用于检查容量与宽度，分数边界用于确认程序没有擅自修改成绩。

## 常见错误 {#mistakes}

**1. 结构体定义末尾漏掉分号。** 右花括号后还需要 `;`，否则后续声明无法按预期解析。

**2. 把类型名当成变量名。** `Student.score` 不是本讲的成员访问方式。应先声明 `struct Student student;`，再写 `student.score`。

**3. 读入整数成员时漏掉 &。** `score` 是 `int`，所以使用 `&student.score`。只有字符数组 `name` 在 `%s` 中直接写数组名。

**4. scanf 的 %s 不写宽度。** `name` 容量为 `21`，配套格式是 `%20s`，最后一个位置留给 `\0`。

**5. 输出时交换成员顺序。** 格式串和后续参数必须一一对应。姓名对应 `%s`，成绩对应 `%d`，并遵循题目要求的空格与换行。

下一讲会把多个 `struct Student` 放进数组，通过下标选择一名学生，再用点运算符访问该元素的成员。
