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
    /* TODO: 按公式返回矩形周长；下面的返回只是可编译占位 */
    (void)length;
    (void)width;
    return 0.0;
}

double rectangle_area(double length, double width)
{
    /* TODO: 按公式返回矩形面积；下面的返回只是可编译占位 */
    (void)length;
    (void)width;
    return 0.0;
}
