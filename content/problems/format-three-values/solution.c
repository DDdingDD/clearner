#include <stdio.h>

int main(void) {
    int number = 0;
    double real = 0.0;
    char symbol = '?';

    scanf("%d %lf %c", &number, &real, &symbol);
    printf("%c|%d|%.2f\n", symbol, number, real);
    return 0;
}
