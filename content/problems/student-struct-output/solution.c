#include <stdio.h>

struct Student {
    char name[21];
    int score;
};

int main(void)
{
    struct Student student;

    scanf("%20s %d", student.name, &student.score);
    printf("%s %d\n", student.name, student.score);
    return 0;
}
