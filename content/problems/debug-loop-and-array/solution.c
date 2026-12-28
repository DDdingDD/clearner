#include <stdio.h>

int main(void)
{
    int values[100];
    int n = 0;
    int i = 0;
    int total = 0;

    scanf("%d", &n);
    for (i = 0; i < n; i++) {
        scanf("%d", &values[i]);
    }

    for (i = 0; i < n; i++) {
        total += values[i];
    }

    printf("Total = %d\n", total);

    return 0;
}
