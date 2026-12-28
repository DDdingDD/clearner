#include <stdio.h>

struct Student {
    char name[21];
    int score;
};

int main(void)
{
    struct Student students[100];
    int n = 0;
    int i = 0;
    int total = 0;

    scanf("%d", &n);
    for (i = 0; i < n; i++) {
        scanf("%20s %d", students[i].name, &students[i].score);
        total += students[i].score;
    }

    printf("%d\n", total);
    return 0;
}
