// Reads a GGUF file, which holds the tables of a model, its sizes and the texts of its tokens.
#pragma once
#include "blocks.h"
#include <stdio.h>

typedef struct {
    const unsigned char *bytes, *tables; // `tables` is where the numbers of the tables begin.
    uint64_t size, count_keys, count_tables, first_key, first_table;
    char path[1024];
} gguf;

// Stops the software with a message when the file cannot be read.
gguf gguf_open(const char *path);
// The number k of this key, or `otherwise` when the file does not have it.
double gguf_number(const gguf *, const char *key, uint64_t k, double otherwise);
// The number k of this key, when it is a whole number that a double can round.
uint64_t gguf_whole(const gguf *, const char *key, uint64_t k);
// The text k of this key. It does not end with a zero.
const char *gguf_text(const gguf *, const char *key, uint64_t k, uint64_t *length);
// Where the numbers of this key begin, and how many there are.
const void *gguf_numbers(const gguf *, const char *key, uint64_t *count);
// All the texts of this key, and how many there are. The caller frees them.
typedef struct { const char *from; uint64_t length; } gguf_string;
gguf_string *gguf_texts(const gguf *, const char *key, uint64_t *count);
// The table with this name. The file has the numbers of a row side by side.
weights_of_file gguf_table(const gguf *, const char *name);
// Reads the tables that gguf_table gave, in their order, so that Trognon finds them in memory. Several readings at the
// same time go faster on most disks. It goes on while trognon_end works, and `gguf_read_end` waits for it.
void gguf_read_ahead(void), gguf_read_end(void);
// Where the table with this name begins in the file, and the bytes of one of its rows.
uint64_t gguf_place(const gguf *, const char *name, uint64_t *row);
