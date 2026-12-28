#include <stdio.h>

int main(void)
{
    int score = 0;

    scanf("%d", &score);

    if (score >= 60) {
        printf("及格\n");
    } else {
        printf("不及格\n");
    }

    return 0;
}
