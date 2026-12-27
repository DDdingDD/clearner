/* 夹具：先输出正好 64 KiB（填满一个管道缓冲），再等 stdin 读到 EOF 才结束。
   判题端必须**边读输出边写输入**：若先等进程退出再写 stdin，这里会死锁 → TLE。 */
#include <stdio.h>

int main(void) {
    char chunk[4096];
    for (int i = 0; i < 4096; ++i) {
        chunk[i] = 'x';
    }
    for (int i = 0; i < 16; ++i) {
        fwrite(chunk, 1, sizeof chunk, stdout); /* 65536 字节 */
    }
    fflush(stdout);
    while (getchar() != EOF) {
        /* 把 stdin 读完 */
    }
    printf("done\n");
    return 0;
}
