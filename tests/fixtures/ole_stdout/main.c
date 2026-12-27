/* 夹具：stdout 超过 1 MiB 上限（OLE，通道 stdout）。 */
#include <stdio.h>

int main(void) {
    char chunk[4096];
    for (int i = 0; i < 4096; ++i) {
        chunk[i] = 'x';
    }
    /* 2 MiB：远超上限，判题端应在越过上限的瞬间终止进程树 */
    for (int i = 0; i < 512; ++i) {
        fwrite(chunk, 1, sizeof chunk, stdout);
    }
    putchar('\n');
    return 0;
}
