/* 夹具：除数为 0 —— 0xC0000094（RE）。除数来自 stdin，避免编译期常量折叠。 */
#include <stdio.h>

int main(void) {
    int a, b;
    if (scanf("%d %d", &a, &b) != 2) {
        return 1;
    }
    printf("%d\n", a / b);
    return 0;
}
