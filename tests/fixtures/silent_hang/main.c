/* 夹具：读完输入后既不输出也不退出（TLE）。
   验证 stdin 的 EOF 能送达、且「没有任何输出」不会被误判为 RE/OLE。 */
#include <stdio.h>

int main(void) {
    int ch;
    while ((ch = getchar()) != EOF) {
        /* 什么都不做 */
    }
    for (;;) {
        /* 空转 */
    }
}
