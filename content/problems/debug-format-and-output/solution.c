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
    average = (double)total / 3;

    printf("Average = %.2f\n", average);

    return 0;
}
