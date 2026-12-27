/* 夹具：函数名拼错（print 而不是 printf）→ CE：'print' undeclared。 */
#include <stdio.h>

int main(void) {
    int a = 1, b = 2;
    print("%d\n", a + b);
    return 0;
}
