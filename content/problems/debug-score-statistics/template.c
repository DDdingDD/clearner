#include <stdio.h>

int main(void)
{
    int scores[100];
    int n = 0;
    int i = 0;
    int total = 0;
    int highest = 0;
    int passed = 0;
    double average = 0.0;

    scanf("%d", &n);
    for (i = 0; i < n; i++) {
        scanf("%d", &scores[i]);
    }

    for (i = 0; i < n; i++) {
        total += scores[i];

        /* TODO: 检查最高成绩的初始记录是否一定来自输入 */
        if (scores[i] > highest) {
            highest = scores[i];
        }

        /* TODO: 检查恰好 60 分是否计入及格人数 */
        if (scores[i] > 60) {
            passed++;
        }
    }

    /* TODO: 检查类型转换之前是否已经发生整数除法 */
    average = (double)(total / n);

    printf("Average = %.2f\n", average);
    printf("Highest = %d\n", highest);
    printf("Passed = %d\n", passed);

    return 0;
}
