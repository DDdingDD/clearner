夹具教程：覆盖标题锚点、带 expected 的示例、带 input 的示例与不带 expected 的示例。

## 变量与输出 {#variables}

```c runnable
#include <stdio.h>

int main(void) {
    int age = 18;
    printf("%d\n", age);
    return 0;
}
```

```expected
18
```

## 读入两个数 {#read-two}

```c runnable
#include <stdio.h>

int main(void) {
    int a = 0;
    int b = 0;
    scanf("%d %d", &a, &b);
    printf("%d\n", a + b);
    return 0;
}
```

```input
1 2
```

```expected
3
```

## 不带 expected 的示例只要求能编译 {#no-expected}

```c runnable
#include <stdio.h>

int main(void) {
    int score = 0;
    scanf("%d", &score);
    if (score >= 60) {
        printf("及格\n");
    } else {
        printf("不及格\n");
    }
    return 0;
}
```

## 普通代码块不参与回归 {#plain}

```c
/* 这段不是 runnable，不能被当作示例 */
int not_runnable;
```
