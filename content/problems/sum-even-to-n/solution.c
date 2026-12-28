#include <stdio.h>

int main(void)
{
    int n = 0;
    int i = 0;
    int sum = 0;

    scanf("%d", &n);

    for (i = 2; i <= n; i += 2) {
        sum += i;
    }

    printf("%d\n", sum);

    return 0;
}
