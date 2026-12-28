一个 `struct Student` 保存一名学生，结构体数组则能按顺序保存多名学生。本讲把已经学过的数组下标、循环和成员访问组合起来，读入学生记录并计算总成绩。

## 声明固定容量的结构体数组 {#declaration}

沿用上一讲的结构体定义：

```c
struct Student {
    char name[21];
    int score;
};
```

可以声明最多保存 `100` 名学生的数组：

```c
struct Student students[100];
```

`students` 是数组名，`100` 是容量。每个元素都是完整的 `struct Student`，所以 `students[0]` 自带一个 `name` 成员和一个 `score` 成员，`students[1]` 也是如此。

实际输入 `n` 名学生时，只使用下标 `0` 到 `n - 1`。题目保证 `1 <= n <= 100`，因此数组容量足够；未使用的位置不参与统计。

## 下标与点运算符组合 {#element-members}

访问第 `i + 1` 名学生的成员时，先写数组元素，再写点号和成员名：

```c
students[i].score
students[i].name
```

`students[i]` 确定一个结构体元素，`.score` 或 `.name` 再确定其中的成员。这里不需要另外声明一个保存所有姓名的数组，也不需要把成绩拆到另一个数组中。

例如，把第一名学生的成绩设为 `80` 可以写 `students[0].score = 80;`。输出第二名学生则可以写 `printf("%s %d\n", students[1].name, students[1].score);`，前提是这两个元素已经读入。

下标仍从 `0` 开始。姓名、成绩总是来自同一个下标，避免把一名学生的姓名与另一名学生的成绩组合输出。

## 循环读入学生记录 {#input}

下面的循环逐项读入 `n` 名学生：

```c
for (i = 0; i < n; i++) {
    scanf("%20s %d", students[i].name, &students[i].score);
}
```

`students[i].name` 是当前元素的字符数组，配合 `%20s` 最多保存 `20` 个可见字符和 `\0`。`students[i].score` 是当前元素的整数成员，所以前面需要 `&`。

`&students[i].score` 表示取当前元素的 `score` 成员的地址。下标和成员访问共同确定了要读入的位置，不能写成只对数组名取地址。

每轮结束后 `i` 增加 `1`，下一次读入下一个结构体元素。当 `i == n` 时循环停止，不会访问没有输入的 `students[n]`。

## 遍历并累加成绩 {#total}

计算总成绩时，先把 `total` 初始化为 `0`，再遍历同样的前 `n` 个元素：

```c
for (i = 0; i < n; i++) {
    total += students[i].score;
}
```

这里累加的是成员值，不是下标 `i`。百分制成绩最多 `100` 分，学生最多 `100` 人，总成绩最多 `10000`，因此 `int total` 足够。

读入与累加可以写成两个循环，让数据保存和统计各自清楚；熟悉后也可以在同一个循环内先读入当前元素，再立刻累加当前成绩。两种写法都不能漏项或重复。

## 完整示例：学生成绩汇总 {#complete-example}

```c runnable
#include <stdio.h>

struct Student {
    char name[21];
    int score;
};

int main(void)
{
    struct Student students[100];
    int n = 0;
    int i = 0;
    int total = 0;

    scanf("%d", &n);
    for (i = 0; i < n; i++) {
        scanf("%20s %d", students[i].name, &students[i].score);
        total += students[i].score;
    }

    printf("%d\n", total);
    return 0;
}
```

```input
3
Amy 80
Bob 95
Carol 70
```

```expected
245
```

第一轮读入 `Amy` 和 `80`，`total` 从 `0` 变为 `80`；第二轮加上 `95` 得到 `175`；第三轮加上 `70` 得到 `245`。姓名是每条记录不可缺少的成员，虽然本题不输出姓名，仍必须按格式读入对应数组。

输入顺序由数组下标保留下来。若后续要寻找最高分，只需在遍历中比较各元素的 `score`，并记录对应元素的位置。

## 动手练习 {#practice}

配套练习「结构体数组成绩总和」给出了 `Student` 定义、容量为 `100` 的数组以及 `n` 的读入。请用循环读入每条姓名与成绩，并累加所有 `score`，最后只输出总成绩。

可以先分别写读入循环和求和循环，也可以参照完整示例合并。自查时逐项核对：循环条件是不是 `i < n`，姓名格式是不是 `%20s`，整数成员是否写了 `&students[i].score`，`total` 是否在循环前清零。

至少测试 `n = 1`、全零、全部满分、重复姓名与 `n = 100`。重复姓名不代表重复记录，每次输入仍是一个独立数组元素；最大人数用于检查容量和最后下标。

## 常见错误 {#mistakes}

**1. 把下标写在成员后面。** 应写 `students[i].score`，不是 `students.score[i]`。先选择结构体元素，再选择成员。

**2. 读入成绩时漏掉 &。** 当前成绩是 `int` 成员，写 `&students[i].score`；姓名数组则直接写 `students[i].name`。

**3. %s 宽度与数组容量不配套。** 每个 `name[21]` 都使用 `%20s`，不能因为数组成员很多就省略宽度。

**4. 按数组容量而不是 n 遍历。** 数组容量是 `100`，实际记录只有 `n` 条。读入和统计都使用 `i < n`。

**5. 求和变量未初始化或每轮清零。** `total = 0` 应在累加循环前执行一次，循环体内只做 `total += students[i].score`。

单元综合练习会保留同样的读入方式，再记录最高分元素的下标；同分时通过严格大于比较保留最先出现的学生。
