#include <stdio.h>

int is_prime(int n);

int main(void)
{
    int left = 0;
    int right = 0;
    int n = 0;
    int count = 0;

    scanf("%d %d", &left, &right);
    for (n = left; n <= right; n++) {
        if (is_prime(n) == 1) {
            count++;
        }
    }
    printf("%d\n", count);

    return 0;
}

int is_prime(int n)
{
    /* TODO: 用试除法判断 n 是否为素数；下面的返回只是可编译占位 */
    (void)n;
    return 0;
}
