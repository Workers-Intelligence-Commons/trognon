/* The program of SmolLM2, and what it is given before it reads a text. */
#include <stddef.h>

/* How many values the program is given and how many results it has. NEXT is the next token. */
enum { GIVEN = 340, RESULTS = 61, NEXT = 60 };

/* Reads the file of the program into `text`, which has room for `size` letters. */
void read_program(const char *path, char *text, size_t size);

/* Fills `given` with the first values of the program, in the order of its text. */
void load_weights(const void *given[GIVEN]);
