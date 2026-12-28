#include <stdio.h>

int main(void)
{
    char op = 0;
    int a = 0;
    int b = 0;

    scanf(" %c %d %d", &op, &a, &b);

    switch (op) {
    case '+':
        printf("%d\n", a + b);
        break;
    case '-':
        printf("%d\n", a - b);
        break;
    case '*':
        printf("%d\n", a * b);
        break;
    case '/':
        /* 除数为 0 不能计算 */
        if (b == 0) {
            printf("错误\n");
        } else {
            printf("%d\n", a / b);
        }
        break;
    case '%':
        /* 取余同样要求除数不为 0 */
        if (b == 0) {
            printf("错误\n");
        } else {
            printf("%d\n", a % b);
        }
        break;
    default:
        /* 不是五种运算符之一 */
        printf("错误\n");
        break;
    }

    return 0;
}
