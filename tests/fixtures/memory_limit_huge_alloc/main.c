/* 夹具（TBD-03）：一次性申请 100 MiB（超过 64 MiB 上限），程序「优雅地」处理失败并以 0 退出。
   - 启用内存上限：分配立即失败，进程峰值只有 ~1 MiB —— 按峰值比较判不出 MLE，
     靠 Job 完成端口的 JOB_OBJECT_MSG_PROCESS_MEMORY_LIMIT 判为 MLE；
   - 不启用内存上限：分配成功，触碰后正常结束 → AC（输出 ok）。 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(void) {
    size_t size = (size_t)100 << 20;
    unsigned char *p = malloc(size);
    if (!p) {
        puts("fail");
        return 0;
    }
    memset(p, 1, size);
    puts("ok");
    return 0;
}
