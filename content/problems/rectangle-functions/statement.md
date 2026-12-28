## 题目描述

分别用两个函数计算矩形的周长与面积。函数原型为：

```c
double rectangle_perimeter(double length, double width);
double rectangle_area(double length, double width);
```

`rectangle_perimeter` 返回周长 `2 * (length + width)`，`rectangle_area` 返回面积 `length * width`。两个函数都只接收参数并返回结果，不在函数内读入或输出数据。

模板已经给出函数声明和 `main` 测试骨架，请在 `main` 后补齐两个函数定义，保持声明与定义一致。

## 输入格式

一行，两个实数 `length` 与 `width`，中间用一个空格分隔，行末有换行符。输入可以写成整数形式，也可以带小数。两个 `double` 都使用 `%lf` 读入。

## 输出格式

共 2 行：

1. 第一行是 `Perimeter: ` 后接保留两位小数的周长；
2. 第二行是 `Area: ` 后接保留两位小数的面积。

每行末尾都有换行符。标签首字母大写，英文冒号后恰有一个半角空格，不要输出单位、公式或额外空行。

## 公开样例

### 样例 1

输入：

```sample-input
3 4
```

输出：

```sample-expected
Perimeter: 14.00
Area: 12.00
```

解释：周长为 `2 * (3 + 4) = 14`，面积为 `3 * 4 = 12`。

### 样例 2

输入：

```sample-input
2.5 1.2
```

输出：

```sample-expected
Perimeter: 7.40
Area: 3.00
```

解释：即使计算结果是整数形式，也要保留两位小数。

## 数据范围

- `0.01 <= length <= 1000`
- `0.01 <= width <= 1000`
- 输入最多有两位小数。

使用 `double` 计算即可，周长最大为 `4000`，面积最大为 `1000000`，均在其表示范围内。

## 提示

- 两个函数各自使用 `double` 参数和 `double` 返回值，不要写成 `int`。
- 周长公式中的加法要先计算，面积函数不要误调用成周长公式。
- `main` 已按周长、面积的顺序调用函数，并用 `%.2f` 输出返回值。
