#include <stdio.h>

int main(void)
{
    int first = 0;
    int second = 0;
    int third = 0;
    int total = 0;
    double average = 0.0;

    scanf("%d%d%d", &first, &second, &third);
    total = first + second + third;

    /* TODO: 检查这里的除法是否保留了小数部分 */
    average = total / 3;

    /* TODO: 对照题面检查标签、分隔符、精度和换行 */
    printf("Average: %.1f\n", average);

    return 0;
}
