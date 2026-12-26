// Qwen4 for one text, written only with the header of Trognon.
#pragma once
#include "blocks.h"

typedef struct {
    int width, streams, small, words, layers, every; // One layer out of `every` has attention on chosen tokens.
    int taps, key_heads, value_heads, key, value;
    int heads, kept_heads, head, turning, search_heads, search_head, block, blocks; // `blocks` is how many are chosen.
    int experts, chosen, hidden;
    int ngram_layer, far_taps, apart; // No layer has n-grams when `ngram_layer` is less than 0.
    double turns, floor;
} qwen4_sizes;

// The table with this name in the file. `%d` is the layer.
typedef weights_of_file (*qwen4_find)(void *from, const char *name, int layer);

// The score of each word that can follow each token. `features` are the rows of the tables of n-grams.
trognon_let qwen4_model(const qwen4_sizes *, qwen4_find, void *from, trognon_let tokens, trognon_let words, trognon_let features);
