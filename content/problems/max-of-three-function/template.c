#include <stdio.h>

int max_of_three(int a, int b, int c);

int main(void)
{
    int a = 0;
    int b = 0;
    int c = 0;
    int result = 0;

    scanf("%d %d %d", &a, &b, &c);
    result = max_of_three(a, b, c);
    printf("%d\n", result);

    return 0;
}

int max_of_three(int a, int b, int c)
{
    /* TODO: 比较三个参数并返回最大值；下面的返回只是可编译占位 */
    (void)b;
    (void)c;
    return a;
}
