/* SmolLM2 135M, a small language model. It reads one token at a time and gives the one that most
 * likely comes next. A token is a piece of text, written as a number. */
#include "trognon.h"

typedef struct {
    trognon_program *program;
    /* What changes at each run: the token, its place in the text, and how many tokens can be read. */
    trognon_places token, place, count;
    /* The token that comes next. */
    trognon_places next;
} smollm2;

/* Writes the program, and puts the weights on the graphics card, where they stay. */
smollm2 load_model(void);

/* Reads the token at this place of the text, and gives the most likely next one. */
uint32_t next_token(smollm2 model, uint32_t token, uint32_t place);

/* Stops when there is an error. */
void check(const trognon_error *error);
