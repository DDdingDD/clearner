/* 夹具（TBD-03 内存上限实验）：不断分配并触碰 1 MiB 内存块直到 malloc 失败，然后空转。
   - 执行器启用 Job 内存上限（夹具把 memoryLimitBytes 设为 64 MiB）：分配在 ~63 MiB 处失败，
     内核向 Job 的完成端口投递 JOB_OBJECT_MSG_PROCESS_MEMORY_LIMIT，执行器 50 ms 内收到 → MLE；
   - 不启用内存上限：malloc 在 2 s 内不会失败（64 位进程），程序空转 → TLE。 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(void) {
    size_t total = 0;
    for (;;) {
        unsigned char *p = malloc(1u << 20);
        if (!p) {
            printf("malloc failed after %zu MiB\n", total);
            fflush(stdout);
            break;
        }
        memset(p, 1, 1u << 20);
        total += 1;
        if ((total % 64) == 0) {
            printf("%zu\n", total);
            fflush(stdout);
        }
    }
    for (;;) {
        /* 空转，让执行器有机会在运行中观测到超限 */
    }
}
