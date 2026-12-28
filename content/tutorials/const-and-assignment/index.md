上一讲的变量在初始化后一直保持原值。实际程序还经常需要更新变量，同时把某些固定规则保护起来，避免被误改。本讲区分初始化和赋值，学习用旧值计算新值，并用 `const` 声明不可再次赋值的量。

## 初始化与赋值 {#initialize-assign}

声明变量时给出初值叫初始化；变量已经存在后，再写入一个值叫赋值。两者都使用 `=`，但写法与含义略有不同：

```c
int count = 1;   /* 声明并初始化 */
count = 4;       /* 给已有变量赋值，旧值 1 被覆盖 */
```

赋值语句先计算右边的值，再把结果放进左边的变量。它不是数学里的等号，也不是在比较两边是否相等。

赋值后，旧值被新值替代。变量名不变，类型也不变，改变的是其中保存的值。

## 用旧值计算新值 {#update}

赋值右边可以使用变量自己当前的值：

```c
int score = 60;
score = score + 5;
```

第二行先读出 `score` 当前的 `60`，计算 `60 + 5`，再把 `65` 写回 `score`。这并不表示一个数等于它自己加五，而是一次明确的更新动作。

同样，`total = price * quantity;` 表示先计算单价乘数量，再把结果保存到 `total`。用表达式得到结果，比把口算答案直接写进程序更可靠：只要输入数据或初始值改变，结果就会跟着重新计算。

## const 防止误改 {#const}

如果某个值在程序中不应改变，可以在类型前加 `const`：

```c
const double TICKET_PRICE = 12.50;
const int FULL_SCORE = 100;
```

`const` 变量必须在声明时初始化，之后不能再给它赋值。常量名常使用全大写字母与下划线，便于和普通变量区分；这是一种命名习惯，真正禁止修改的是 `const`。

```c
const int FULL_SCORE = 100;
FULL_SCORE = 90;   /* 编译错误：不能修改 const 变量 */
```

常量适合保存单价、满分或固定数量规则。需要调整规则时，只改初始化处，相关表达式不必逐处修改。

## 组合常量、变量与表达式 {#example}

下面程序用常量保存票价，用变量保存数量，再把计算结果存入另一个变量：

```c runnable
#include <stdio.h>

int main(void) {
    const double TICKET_PRICE = 12.50;
    int quantity = 3;
    double total = 0.0;

    total = TICKET_PRICE * quantity;
    quantity = 4;

    printf("first total = %.2f\n", total);
    printf("quantity now = %d\n", quantity);
    printf("new total = %.2f\n", TICKET_PRICE * quantity);
    return 0;
}
```

```input
```

```expected
first total = 37.50
quantity now = 4
new total = 50.00
```

`total` 在数量为 `3` 时完成计算，因此第一条输出是 `37.50`。随后 `quantity` 被改成 `4`，这不会自动重新计算先前保存的 `total`。第三条输出使用新的 `quantity` 重新计算，所以得到 `50.00`。

这个例子说明：赋值只在语句执行时发生一次，普通变量不会建立“以后永远同步”的联系。若希望 `total` 也更新，需要在数量改变后再写一次 `total = TICKET_PRICE * quantity;`。

## 选择常量还是变量 {#choose}

判断方法很简单：这个值在程序运行期间是否允许被更新？

- 固定单价不应被修改，声明为 `const double`。
- 购买数量可能变化，声明为普通 `int`。
- 总价需要由当前数据计算并保存，声明为普通 `double`。

使用 `const` 不会自动让输出更精确，也不会替程序完成计算。它只增加一条约束：初始化之后不能再次赋值。

## 常见错误 {#mistakes}

**1. 把总价直接写成答案。** `double total = 37.50;` 在这组数据下碰巧正确，却没有练习表达式计算。应写 `double total = TICKET_PRICE * quantity;` 或先初始化再赋值。

**2. 试图修改常量。** 常量一旦初始化，就不能写 `TICKET_PRICE = 10.0;`。若确实需要变化，它就不应声明为 `const`。

**3. 以为变量会自动联动。** 修改 `quantity` 不会自动修改以前算出的 `total`。需要新总价时，要再次执行计算与赋值。

**4. 赋值两边写反。** `quantity = 3;` 把 `3` 存入变量；`3 = quantity;` 不合法，因为字面量不能被赋值。

**5. 用不匹配的占位符。** 常量也有自己的类型：`const int` 用 `%d`，`const double` 用 `%f` 或 `%.2f` 输出，规则与普通变量相同。

## 练习衔接 {#practice}

配套练习「电影票总价」给出固定单价 `12.50` 和数量 `3`。先把单价声明为 `const double`，再声明数量与总价，使用 `total = TICKET_PRICE * quantity;` 计算。三条输出分别显示单价、数量与总价，金额都保留两位小数。

单元综合练习「学生档案」会把 `const`、字符、整数与实数放在同一份固定档案里。定义每个数据前先选对类型，输出时再逐个检查占位符顺序。
