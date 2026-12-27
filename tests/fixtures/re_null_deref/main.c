/* 夹具：解引用空指针 —— 访问冲突 0xC0000005（RE）。
   同时验证 WER 抑制：崩溃不得弹出「已停止工作」对话框，判题必须在用例时限内给出结论。 */
#include <stdio.h>

int main(void) {
    int *p = NULL;
    printf("before\n");
    fflush(stdout);
    *p = 42;
    printf("after\n");
    return 0;
}
