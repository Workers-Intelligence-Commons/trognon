/* SmolLM2 reads and writes tokens, which are numbers that stand for pieces of text. */
#include <stdint.h>

/* The token that ends an answer, and the longest text in tokens. */
enum { END = 2, LONGEST = 1024 };

struct text {
    uint32_t tokens[LONGEST];
    uint32_t length;
};

/* Cuts a question into tokens. Several spaces in a row can be cut in another way than by the
 * official code. */
void tokenize_question(const char *question, struct text *text);

void print_token(uint32_t token);
