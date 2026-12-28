#include <stdio.h>

int main(void) {
    const double TICKET_PRICE = 12.50;
    int quantity = 3;
    double total = 0.0;

    /* TODO: 用单价乘数量的表达式计算 total，不要直接写 37.50 */

    printf("Unit price: %.2f yuan\n", TICKET_PRICE);
    printf("Quantity: %d\n", quantity);
    printf("Total: %.2f yuan\n", total);
    return 0;
}
