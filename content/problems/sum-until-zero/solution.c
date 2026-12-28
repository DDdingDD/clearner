#include <stdio.h>

int main(void)
{
    int value = 0;
    int sum = 0;

    scanf("%d", &value);
    while (value != 0) {
        sum += value;
        scanf("%d", &value);
    }

    printf("%d\n", sum);

    return 0;
}
