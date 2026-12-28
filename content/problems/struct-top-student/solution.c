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
    int best_index = 0;

    scanf("%d", &n);
    for (i = 0; i < n; i++) {
        scanf("%20s %d", students[i].name, &students[i].score);
    }

    for (i = 1; i < n; i++) {
        if (students[i].score > students[best_index].score) {
            best_index = i;
        }
    }

    printf("%s %d\n", students[best_index].name, students[best_index].score);
    return 0;
}
