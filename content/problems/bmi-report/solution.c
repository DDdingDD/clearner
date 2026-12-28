#include <stdio.h>

int main(void)
{
    double weight = 0.0; /* 体重，单位：千克 */
    double height = 0.0; /* 身高，单位：米 */
    double bmi = 0.0;

    scanf("%lf %lf", &weight, &height);

    bmi = weight / (height * height);

    printf("%.2f\n", bmi);

    /* 分类用没有舍入的 bmi 判断，阈值从小到大依次比较 */
    if (bmi < 18.5) {
        printf("偏瘦\n");
    } else if (bmi < 25.0) {
        printf("正常\n");
    } else if (bmi < 30.0) {
        printf("偏胖\n");
    } else {
        printf("肥胖\n");
    }

    return 0;
}
