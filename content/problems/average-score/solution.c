#include <stdio.h>

int main(void)
{
    int first = 0;
    int second = 0;
    int third = 0;
    double average = 0.0;

    scanf("%d %d %d", &first, &second, &third);

    /* 3.0 使除法按 double 进行，避免先丢掉小数部分 */
    average = (first + second + third) / 3.0;
    printf("%.2f\n", average);

    return 0;
}
