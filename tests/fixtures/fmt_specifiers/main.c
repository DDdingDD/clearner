/* 夹具：C99 格式符矩阵（TBD-02）—— %lld %zu %llu %hd %hhd %Lf 等必须输出正确。
   冻结参数含 -D__USE_MINGW_ANSI_STDIO=1；若去掉它，ucrt64 默认 printf 的 %Lf 会输出 0.000000。 */
#include <stdio.h>
#include <stddef.h>

int main(void) {
    long long ll = -1234567890123LL;
    size_t zu = 123456789u;
    unsigned long long llu = 18446744073709551615ULL;
    short hd = -12345;
    signed char hhd = -5;
    long double Lf = 1.5L;
    printf("%lld|%zu|%llu|%hd|%hhd|%.2Lf|%Lf\n", ll, zu, llu, hd, hhd, Lf, Lf);
    printf("%e|%g|%5.1f|%-6s|%c|%%\n", 12345.6789, 0.0001, 3.14159, "ab", 'Z');
    return 0;
}
