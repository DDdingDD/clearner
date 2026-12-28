普通 `int` 参数按值传递，函数修改自己的参数不会改变调用者的变量。若函数需要修改调用者的整数，可以传入这个整数的地址，让形参成为指向它的指针。本讲用这种指针参数完成两数交换。

## 为什么普通参数不能直接交换 {#pass-by-value}

考虑下面的函数：

```c
void swap_values(int first, int second)
{
    int temporary = first;
    first = second;
    second = temporary;
}
```

调用 `swap_values(a, b)` 时，`first` 和 `second` 分别得到 `a`、`b` 当时的数值。函数内部交换的是这两个形参，调用者的 `a`、`b` 并没有被传给函数作为可修改的变量，所以调用结束后仍保持原值。

`void` 表示函数不需要返回计算结果。要完成交换，关键不是增加返回值，而是让函数知道调用者的两个整数分别在哪里。

## 指针参数接收变量地址 {#pointer-parameters}

把形参声明为 `int *`，调用时传入 `&a` 和 `&b`：

```c
void swap(int *first, int *second)
```

这里 `first` 与 `second` 都是指针参数。若 `main` 调用 `swap(&a, &b)`，本次调用中 `first` 指向 `main` 的 `a`，`second` 指向 `main` 的 `b`。

两个参数的类型不能省略成只写一个 `int *`。声明 `int *first, int *second` 才清楚表示两个参数都是指向 `int` 的指针。

函数名、参数名可以按题意选择，但函数定义与调用的参数个数、类型和顺序必须一致。传入的是地址，所以调用处两个实际参数都写取地址表达式。

## 用临时变量完成交换 {#three-steps}

函数内部通过 `*first` 和 `*second` 读写调用者的整数。交换需要三步：

```c
int temporary = *first;
*first = *second;
*second = temporary;
```

第一步先保存第一个整数，否则第二步覆盖它以后，就无法再得到原值。第二步把第二个整数写入第一个位置，第三步再把保存的原第一个整数写入第二个位置。

`temporary` 的类型是 `int`，因为它保存的是整数值，不是地址。赋值号两边的 `*` 不能省略：`*first` 和 `*second` 才表示指向的变量。

交换相等整数时，这三步依然安全，结果仍相等，不需要额外分支。

## 完整示例：交换调用者的两个整数 {#complete-example}

```c runnable
#include <stdio.h>

void swap(int *first, int *second)
{
    int temporary = *first;

    *first = *second;
    *second = temporary;
}

int main(void)
{
    int a = 0;
    int b = 0;

    scanf("%d %d", &a, &b);
    swap(&a, &b);
    printf("%d %d\n", a, b);
    return 0;
}
```

```input
12 30
```

```expected
30 12
```

调用前，`a` 为 `12`，`b` 为 `30`。调用时 `first` 指向 `a`，`second` 指向 `b`；`temporary` 先保存 `12`。随后 `*first = *second` 把 `a` 改为 `30`，最后 `*second = temporary` 把 `b` 改为 `12`。

函数返回后，指针形参本次调用已经结束，但它们对 `a`、`b` 所做的修改保留下来。`main` 因而能直接输出交换后的两个变量。

## 动手练习 {#practice}

配套练习「用指针交换两个整数」给出了 `swap` 的函数头以及 `main` 中的读入、调用和输出。你只需在函数体中声明一个 `int` 临时变量，按“保存第一个、写入第二个、写回保存值”的顺序补全三步。

检查调用处是否仍是 `swap(&a, &b)`，函数体是否使用 `*first` 和 `*second`。不要在 `swap` 中再次读入数据，也不要只输出交换后的形参而不修改调用者变量。

自查至少覆盖正数、负数、顺序相反和两数相等。相等样例不能检验交换是否真正发生，所以还必须用两个不同值确认输出顺序确实颠倒。

## 常见错误 {#mistakes}

**1. 调用时漏掉取地址。** `swap(a, b)` 传入的是两个整数，与 `int *` 形参不匹配。应写 `swap(&a, &b)`。

**2. 只交换形参。** 若函数头仍是 `void swap(int first, int second)`，函数内三步再正确也只修改局部形参。这里需要两个指针参数。

**3. 没有临时变量。** 连续写 `*first = *second; *second = *first;` 时，第二步读到的已经是被覆盖后的值，最后两个整数会相同。

**4. 把临时变量声明成指针。** `temporary` 保存的是 `*first` 的整数值，应声明为 `int temporary`。

**5. 在函数内修改指针本身。** 交换任务要修改 `*first` 与 `*second` 指向的整数，不需要改变 `first`、`second` 保存的地址。

单元综合练习会复用这个 `swap`：只有两个整数逆序时才调用它，从而把任意两个整数整理成升序。
