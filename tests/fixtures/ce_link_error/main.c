/* 夹具：声明了函数却没有实现 —— 编译通过、链接失败（CE）。
   链接器输出没有行列号，判题端应把它作为一条可见诊断保留原文。 */
int add(int a, int b);

int main(void) {
    return add(1, 2);
}
