/* 夹具：忘记更新循环变量 —— 永不结束（TLE）。 */
#include <stdio.h>

int main(void) {
    int i = 0, total = 0;
    while (i < 10) {
        total += i; /* 少了 i++ */
    }
    printf("%d\n", total);
    return 0;
}
