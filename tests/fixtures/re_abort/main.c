/* 夹具：abort() —— 运行库主动终止进程（RE）。 */
#include <stdio.h>
#include <stdlib.h>

int main(void) {
    printf("start\n");
    abort();
    return 0;
}
