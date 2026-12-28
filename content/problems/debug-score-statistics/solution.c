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

    highest = scores[0];
    for (i = 0; i < n; i++) {
        total += scores[i];
        if (scores[i] > highest) {
            highest = scores[i];
        }
        if (scores[i] >= 60) {
            passed++;
        }
    }

    average = (double)total / n;

    printf("Average = %.2f\n", average);
    printf("Highest = %d\n", highest);
    printf("Passed = %d\n", passed);

    return 0;
}
