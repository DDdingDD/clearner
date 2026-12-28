#include <stdio.h>

int main(void)
{
    int age = 18;         /* 今年的年龄 */
    int nextAge = 0;      /* 明年的年龄，稍后计算 */
    double height = 1.75; /* 身高，单位：米 */

    nextAge = age + 1;

    printf("我叫小明，今年 %d 岁。\n", age);
    printf("我的身高是 %.2f 米。\n", height);
    printf("明年我就 %d 岁了。\n", nextAge);

    return 0;
}
