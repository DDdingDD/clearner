/* 夹具：stdout 与 stderr 合计超过 1 MiB（OLE，触发通道 stderr）。
   上限按两路**合计**计算：先写 600 KiB 到 stdout，再写 600 KiB 到 stderr，越线的是 stderr。 */
#include <stdio.h>

int main(void) {
    char chunk[4096];
    for (int i = 0; i < 4096; ++i) {
        chunk[i] = 'y';
    }
    for (int i = 0; i < 150; ++i) {
        fwrite(chunk, 1, sizeof chunk, stdout); /* 600 KiB */
    }
    for (int i = 0; i < 150; ++i) {
        fwrite(chunk, 1, sizeof chunk, stderr); /* 再 600 KiB：合计越过 1 MiB */
    }
    return 0;
}
