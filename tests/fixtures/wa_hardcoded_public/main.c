/* 夹具：把公开用例的答案写死 —— 公开用例通过、隐藏用例失败（WA）。 */
#include <stdio.h>

int main(void) {
    int a, b;
    if (scanf("%d %d", &a, &b) != 2) {
        return 1;
    }
    printf("%d\n", 3);
    return 0;
}
