#include <stdio.h>
#include <string.h>

int main(void)
{
    char first[51];
    char second[51];
    int comparison = 0;
    int result = 0;

    scanf("%50s %50s", first, second);
    comparison = strcmp(first, second);

    if (comparison < 0) {
        result = -1;
    } else if (comparison > 0) {
        result = 1;
    }

    printf("%d\n", result);

    return 0;
}
