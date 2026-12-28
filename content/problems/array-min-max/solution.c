#include <stdio.h>

int main(void)
{
    int values[100];
    int n = 0;
    int i = 0;
    int min = 0;
    int max = 0;

    scanf("%d", &n);
    for (i = 0; i < n; i++) {
        scanf("%d", &values[i]);
    }

    min = values[0];
    max = values[0];
    for (i = 1; i < n; i++) {
        if (values[i] < min) {
            min = values[i];
        }
        if (values[i] > max) {
            max = values[i];
        }
    }

    printf("%d\n", min);
    printf("%d\n", max);

    return 0;
}
