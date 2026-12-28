#include <stdio.h>

int main(void) {
    const int STUDENT_ID = 2026001;
    char initial = 'L';
    int age = 18;
    double height = 1.68;

    printf("ID: %d\n", STUDENT_ID);
    printf("Initial: %c\n", initial);
    printf("Age: %d\n", age);
    printf("Height: %.2f m\n", height);
    return 0;
}
