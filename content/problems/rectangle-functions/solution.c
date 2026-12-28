#include <stdio.h>

double rectangle_perimeter(double length, double width);
double rectangle_area(double length, double width);

int main(void)
{
    double length = 0.0;
    double width = 0.0;
    double perimeter = 0.0;
    double area = 0.0;

    scanf("%lf %lf", &length, &width);
    perimeter = rectangle_perimeter(length, width);
    area = rectangle_area(length, width);
    printf("Perimeter: %.2f\n", perimeter);
    printf("Area: %.2f\n", area);

    return 0;
}

double rectangle_perimeter(double length, double width)
{
    double result = 2.0 * (length + width);

    return result;
}

double rectangle_area(double length, double width)
{
    double result = length * width;

    return result;
}
