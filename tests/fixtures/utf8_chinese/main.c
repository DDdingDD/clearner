/* 夹具：中文注释与 UTF-8 中文输出（源码为不带 BOM 的 UTF-8，TBD-12/17）。
   字节原样经过管道，判题端不做代码页转换；只有 CRLF→LF 规范化。 */
#include <stdio.h>

int main(void) {
    /* 输出中文：GCC 默认按 UTF-8 读源码，执行字符集也是 UTF-8 */
    printf("你好，世界！\n");
    printf("变量 = %d\n", 42);
    printf("字符串常量「测试」含结尾 NUL 共 %zu 字节\n", sizeof("测试"));
    return 0;
}
