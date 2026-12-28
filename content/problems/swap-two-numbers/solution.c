#include <stdio.h>

void swap(int *first, int *second);

int main(void)
{
    int a = 0;
    int b = 0;

    scanf("%d %d", &a, &b);
    swap(&a, &b);
    printf("%d %d\n", a, b);
    return 0;
}

void swap(int *first, int *second)
{
    int temporary = *first;

    *first = *second;
    *second = temporary;
}
