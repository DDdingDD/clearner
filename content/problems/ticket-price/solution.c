#include <stdio.h>

int main(void) {
    const double TICKET_PRICE = 12.50;
    int quantity = 3;
    double total = 0.0;

    total = TICKET_PRICE * quantity;

    printf("Unit price: %.2f yuan\n", TICKET_PRICE);
    printf("Quantity: %d\n", quantity);
    printf("Total: %.2f yuan\n", total);
    return 0;
}
