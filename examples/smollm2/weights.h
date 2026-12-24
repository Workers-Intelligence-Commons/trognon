/* Reads the weights of a model from a file of the format safetensors. */
#include "trognon.h"

void open_weights(const char *path);

/* Gives the weights that have this name in the file to the program that is being written. */
trognon_numbers weights(const char *name, uint32_t row, uint32_t rows);

/* Copies the numbers of all these weights, once the program has ended. */
void set_weights(void);
