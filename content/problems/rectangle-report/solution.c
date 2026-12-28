#include <stdio.h>

int main(void) {
    double length = 0.0;
    double width = 0.0;
    double perimeter = 0.0;
    double area = 0.0;

    scanf("%lf %lf", &length, &width);
    perimeter = 2.0 * (length + width);
    area = length * width;

    printf("Perimeter: %.2f\n", perimeter);
    printf("Area: %.2f\n", area);
    return 0;
}
