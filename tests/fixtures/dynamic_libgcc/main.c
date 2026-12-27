/* 夹具：128 位整数除法需要 libgcc（__udivti3）。
   用 -shared-libgcc 编译时 exe 依赖 libgcc_s_seh-1.dll；学生进程环境没有 PATH、
   机器上也没有该 DLL → 启动即失败 0xC0000135（RE）。默认冻结参数 -static 不会出现此问题（TBD-11）。 */
#include <stdio.h>

int main(void) {
    unsigned long long hi, lo, b;
    if (scanf("%llu %llu %llu", &hi, &lo, &b) != 3) {
        return 1;
    }
    unsigned __int128 a = ((unsigned __int128)hi << 64) | lo;
    unsigned __int128 q = a / (unsigned __int128)b;
    printf("%llu\n", (unsigned long long)(q & 0xFFFFFFFFFFFFFFFFULL));
    return 0;
}
