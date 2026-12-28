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

    /* TODO: 循环读入 n 个学生的姓名与成绩，并累加 score */
    (void)i;
    (void)students;

    printf("%d\n", total);
    return 0;
}
