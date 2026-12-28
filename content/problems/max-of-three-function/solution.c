#include <stdio.h>

int max_of_three(int a, int b, int c);

int main(void)
{
    int a = 0;
    int b = 0;
    int c = 0;
    int result = 0;

    scanf("%d %d %d", &a, &b, &c);
    result = max_of_three(a, b, c);
    printf("%d\n", result);

    return 0;
}

int max_of_three(int a, int b, int c)
{
    int largest = a;

    if (b > largest) {
        largest = b;
    }
    if (c > largest) {
        largest = c;
    }

    return largest;
}
