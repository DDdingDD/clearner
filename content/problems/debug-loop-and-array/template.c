#include <stdio.h>

int main(void)
{
    int values[100];
    int n = 0;
    int i = 0;
    int total = 0;

    scanf("%d", &n);
    for (i = 0; i < n; i++) {
        scanf("%d", &values[i]);
    }

    /* TODO: 检查这个范围是否包含最后一个已输入元素 */
    for (i = 0; i < n - 1; i++) {
        total += values[i];
    }

    printf("Total = %d\n", total);

    return 0;
}
