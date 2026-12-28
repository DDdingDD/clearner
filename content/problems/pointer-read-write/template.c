#include <stdio.h>

int main(void)
{
    int value = 0;
    int *pointer = &value;

    scanf("%d", &value);

    /* TODO: 通过 pointer 读取 value，将增加 10 后的结果写回 */
    (void)pointer;

    printf("%d\n", value);
    return 0;
}
