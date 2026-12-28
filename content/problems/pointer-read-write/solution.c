#include <stdio.h>

int main(void)
{
    int value = 0;
    int *pointer = &value;

    scanf("%d", &value);

    *pointer = *pointer + 10;

    printf("%d\n", value);
    return 0;
}
