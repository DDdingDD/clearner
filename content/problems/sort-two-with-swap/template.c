#include <stdio.h>

void swap(int *first, int *second);
void sort_two(int *first, int *second);

int main(void)
{
    int a = 0;
    int b = 0;

    scanf("%d %d", &a, &b);
    sort_two(&a, &b);
    printf("%d %d\n", a, b);
    return 0;
}

void swap(int *first, int *second)
{
    int temporary = *first;

    *first = *second;
    *second = temporary;
}

void sort_two(int *first, int *second)
{
    /* TODO: 仅在第一个整数较大时调用 swap(first, second) */
    (void)first;
    (void)second;
}
