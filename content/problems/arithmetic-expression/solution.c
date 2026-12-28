#include <stdio.h>

int main(void)
{
    int a = 0;
    int b = 0;
    int c = 0;

    scanf("%d %d %d", &a, &b, &c);

    /* 括号里的加法先算 */
    printf("%d\n", (a + b) * c);
    /* 乘法先于加法，不需要括号 */
    printf("%d\n", a + b * c);
    /* 整数除法：向零取整 */
    printf("%d\n", a / b);
    /* 取余：符号与被除数 a 相同 */
    printf("%d\n", a % b);

    return 0;
}
