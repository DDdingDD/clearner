#include <stdio.h>

int main(void)
{
    char word[51];
    int length = 0;

    scanf("%50s", word);

    while (word[length] != '\0') {
        length++;
    }

    printf("%d\n", length);

    return 0;
}
