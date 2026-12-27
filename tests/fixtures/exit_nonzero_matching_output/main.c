/* 夹具：输出正确但 main 返回非 0 —— 仍是 RE，不是 WA 更不是 AC。 */
#include <stdio.h>

int main(void) {
    int a, b;
    if (scanf("%d %d", &a, &b) != 2) {
        return 1;
    }
    printf("%d\n", a + b);
    return 1;
}
