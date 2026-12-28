#include <stdio.h>
#include <string.h>

int main(void)
{
    char word[51];
    int length = 0;
    int left = 0;
    int right = 0;
    int is_palindrome = 1;

    scanf("%50s", word);
    length = (int)strlen(word);
    right = length - 1;

    while (left < right) {
        if (word[left] != word[right]) {
            is_palindrome = 0;
            break;
        }
        left++;
        right--;
    }

    if (is_palindrome == 1) {
        printf("YES\n");
    } else {
        printf("NO\n");
    }

    return 0;
}
