/* 夹具：编译耗时超过上限（COMPILE_TIMEOUT）。
   GNU 范围指定符展开 600 万元素，GCC 16 -O0 在本机约需 7 s；夹具把 compileTimeoutMs 设为 3000。
   cc1.exe 与 ld.exe 都在 Job 里，超时后整棵树被终止。 */
int arr[] = { [0 ... 5999999] = 1 };

int main(void) {
    return arr[1000] - 1;
}
