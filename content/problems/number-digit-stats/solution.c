#include <stdio.h>

int main(void)
{
    int number = 0;
    int digit_count = 0;
    int digit_sum = 0;

    scanf("%d", &number);

    if (number < 0) {
        number = -number;
    }

    do {
        digit_sum += number % 10;
        digit_count++;
        number /= 10;
    } while (number > 0);

    printf("%d\n", digit_count);
    printf("%d\n", digit_sum);

    return 0;
}
