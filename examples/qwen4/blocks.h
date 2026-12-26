// Weights in the formats of GGUF files. The bytes of the file go to Trognon as they are, as natural numbers of 32 bits,
// and what they mean is written as maths.
#pragma once
#include "maths.h"

typedef enum { REAL_32 = 0, REAL_16 = 1, Q8_0 = 8, Q4_K = 12, Q5_K = 13, Q6_K = 14, IQ4_NL = 20, BFLOAT_16 = 30 } block_format;

// A table with rows of `width` numbers.
typedef struct {
    trognon_let numbers;
    block_format format;
    int width;
} weights_of_file;

// How many numbers a block holds, and its bytes.
int block_numbers(block_format), block_bytes(block_format);
// `data` holds `rows` rows, and stays there until trognon_end returns. It begins and ends at a multiple of 4 bytes.
weights_of_file weights_from(const void *data, block_format, uint64_t rows, int width);
// The number at a row and a place of this row.
trognon_let weight_at(weights_of_file, trognon_let row, trognon_let place);
