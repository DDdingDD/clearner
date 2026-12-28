#include <stdio.h>

int main(void)
{
    int total = 0;
    int capacity = 0;

    scanf("%d %d", &total, &capacity);

    /* 整数商是装满的箱数，余数是剩余物品个数 */
    printf("%d\n", total / capacity);
    printf("%d\n", total % capacity);

    return 0;
}
