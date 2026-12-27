/* 夹具：无限递归 —— 栈溢出 0xC00000FD（RE）。
   GCC 16 在编译期就会给出 -Winfinite-recursion 警告：警告不影响判定，程序仍会运行并崩溃。 */
#include <stdio.h>

int f(int n) {
    char buf[1024];
    buf[0] = (char)n;
    return f(n + 1) + buf[0];
}

int main(void) {
    printf("%d\n", f(0));
    return 0;
}
