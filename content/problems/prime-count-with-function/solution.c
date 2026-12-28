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
    int divisor = 0;

    if (n < 2) {
        return 0;
    }

    for (divisor = 2; divisor <= n / divisor; divisor++) {
        if (n % divisor == 0) {
            return 0;
        }
    }

    return 1;
}
