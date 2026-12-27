/* 夹具：多余提示语 —— 输出里混入了「请输入…」，与期望输出不一致（WA）。 */
#include <stdio.h>

int main(void) {
    int a, b;
    printf("请输入两个整数：\n");
    scanf("%d %d", &a, &b);
    printf("和为：%d\n", a + b);
    return 0;
}
